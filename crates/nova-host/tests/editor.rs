//! An editor and a person's window speak to the same throwaway host.
#![allow(clippy::unwrap_used)]

mod lifetime;
pub(crate) mod stdio;

use crate::house::{self, House, LONG_ENOUGH, Seat};
use nova_link::{Local, Out, Road, Stream};
use nova_model::*;
use serde_json::{Value, json};
use tokio::time::timeout;

async fn request(house: &House, call: Value) -> Result<Value, String> {
    let road = Local::of(house.folder.path()).unwrap();
    call_on(road.dial().await.unwrap(), call).await
}

async fn call_on(stream: Box<dyn Stream>, call: Value) -> Result<Value, String> {
    let (mut ear, line, send) = nova_link::open(stream);
    line.send(Out::words(&json!({"editor": call})).unwrap());
    tokio::select! {
        _ = send => panic!("the editor line ended without a reply"),
        reply = timeout(LONG_ENOUGH, ear.next()) => reply.unwrap().expect("the host answers a local editor"),
    }
}

#[tokio::test]
async fn an_editor_is_not_a_window_and_cannot_read_while_nobody_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let (_door, _host) = house::start(folder.path());
    let road = Local::of(folder.path()).unwrap();
    let stream = timeout(LONG_ENOUGH, async {
        loop {
            if let Ok(stream) = road.dial().await {
                return stream;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let answer = call_on(stream, json!({"sessions": {}})).await.unwrap_err();
    assert!(answer.contains("window"), "{answer}");
    assert!(!answer.contains("sessions"));

    // A greeting alone does not mean this window can answer a question.
    let (ear, line, send) = nova_link::open(road.dial().await.unwrap());
    tokio::spawn(send);
    let mut owner = Seat { ear, line, heard: vec![] };
    owner.up(&Up::Hello { protocol: PROTOCOL, window: "seat".into() });
    assert!(matches!(owner.hear().await.unwrap(), Down::Welcome { .. }));
    let closed = call_on(road.dial().await.unwrap(), json!({"sessions": {}})).await.unwrap_err();
    assert!(closed.contains("window") && !closed.contains("sessions"), "{closed}");

    owner.up(&Up::Watch { since: None });
    let main = watch_questions(&mut owner).await;
    assert!(
        owner.heard.iter().any(|d| matches!(d, Down::Items { thing, .. } if *thing == main)),
        "wait for the window to open before starting a request on the editor pipe"
    );
    let list = call_on(road.dial().await.unwrap(), json!({"sessions": {}}));
    let (answer, ()) = tokio::join!(list, allow(&mut owner, "sessions"));
    assert_eq!(answer.unwrap()["sessions"], json!([]));
}

async fn watch_questions(owner: &mut Seat) -> ThingId {
    let Down::Welcome { nova, .. } = owner.heard[0] else { panic!("welcome") };
    owner.open(nova);
    // Welcome precedes Watch. A request on the other pipe can otherwise find no watching window.
    while !matches!(owner.hear().await.unwrap(), Down::Items { thing, .. } if thing == nova) {}
    nova
}

async fn question(owner: &mut Seat) -> Ask {
    loop {
        if let Down::Items { items, .. } = owner.hear().await.unwrap() {
            for item in items {
                if let Body::Ask(ask) = item.body
                    && ask.state == AskState::Open
                {
                    assert_eq!(ask.wants, Wants::Leave);
                    assert!(matches!(ask.kind, AskKind::Choice { free: false, many: false, .. }));
                    return ask;
                }
            }
        }
    }
}

#[tokio::test]
async fn only_a_press_in_nova_releases_this_one_list() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    for yes in [false, true] {
        let list = request(&house, json!({"sessions": {}}));
        let press = async {
            let ask = question(&mut owner).await;
            assert!(ask.text.contains("editor") && ask.text.contains("sessions"), "{}", ask.text);
            let fake = Act::Answer { ask: ask.id, answer: Answer::Words("Yes".into()) };
            assert!(matches!(owner.act(fake).await, Outcome::No(_)));
            let press = Act::Answer { ask: ask.id, answer: Answer::Picked(vec![u32::from(!yes)]) };
            owner.does(press.clone()).await;
            assert!(matches!(owner.act(press).await, Outcome::No(_)));
        };
        let (reply, ()) = tokio::join!(list, press);
        if yes {
            let reply = reply.unwrap();
            assert_eq!(reply["sessions"][0]["sessionId"], house.thread.to_string());
            assert_eq!(reply["sessions"][0]["cwd"], house.work.path().to_string_lossy().as_ref());
        } else {
            assert!(!reply.unwrap_err().contains("Secret project"));
        }
    }
    assert!(house.log().is_empty());
}

async fn allow(owner: &mut Seat, about: &str) {
    let ask = question(owner).await;
    assert!(format!("{} {}", ask.text, ask.why).contains(about), "{ask:?}");
    owner.does(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
}

#[tokio::test]
async fn a_read_has_to_go_to_the_window_with_that_page_at_that_address() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let id = ThingId::new();
    let url = "https://page.example.test/work";
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    owner.does(Act::Make { id, workspace: house.space, kind, name: None }).await;
    owner.up(&Up::Pages(vec![id]));
    let ask = || request(&house, json!({"read_page": {"pageId": id}}));
    let show = async {
        allow(&mut owner, url).await;
        loop {
            if let Down::Page(it) = owner.hear().await.unwrap() {
                assert_eq!(it.page, id);
                assert_eq!(it.given, vec![place_of(url)]);
                assert!(!it.person);
                assert_eq!(it.want, PageWant::Look);
                let answer =
                    PageAnswer { ok: true, text: format!("\"Recipes\" {url}\nOat bread"), ..Default::default() };
                owner.up(&Up::Paged { id: it.id, answer });
                break;
            }
        }
    };
    let (answer, ()) = tokio::join!(ask(), show);
    assert!(answer.unwrap()["text"].as_str().unwrap().contains("Oat bread"));

    let change = async {
        let ask = question(&mut owner).await;
        owner.does(Act::Went { id, url: "https://page.example.test/other".into(), title: "New".into() }).await;
        owner.does(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
    };
    let (answer, ()) = tokio::join!(ask(), change);
    assert!(answer.is_err(), "a yes for the first page must not follow a redirect");
    assert_eq!(owner.heard.iter().filter(|d| matches!(d, Down::Page(_))).count(), 1);
}

#[tokio::test]
async fn an_editor_that_leaves_cannot_leave_a_live_question_behind() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let road = Local::of(house.folder.path()).unwrap();
    let (ear, line, send) = nova_link::open(road.dial().await.unwrap());
    let send = tokio::spawn(send);
    line.send(Out::words(&json!({"editor": {"prompt": {"sessionId": house.thread, "text": "say nobody"}}})).unwrap());
    let ask = question(&mut owner).await;
    line.end(None);
    drop(ear);
    send.await.unwrap().unwrap();
    loop {
        if let Down::Items { items, .. } = owner.hear().await.unwrap()
            && items.iter().any(|it| matches!(&it.body, Body::Ask(a) if a.id == ask.id && a.state == AskState::Over))
        {
            break;
        }
    }
    let late = Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) };
    assert!(matches!(owner.act(late).await, Outcome::No(_)));
    assert!(!house.log().contains("nobody"));
}

// Seed before the host starts indexing. Its writer can otherwise race Brain::put's transaction.
fn inbox() -> (tempfile::TempDir, nova_brain::Brain) {
    let folder = tempfile::tempdir().unwrap();
    let brain = nova_brain::Brain::open(&folder.path().join("brain.db")).unwrap();
    (folder, brain)
}

#[tokio::test]
async fn approving_an_inbox_search_does_not_grant_access_to_a_feed() {
    let (folder, mut brain) = inbox();
    brain.feed("notes", brain::Kind::Meeting, "Notes", "").unwrap();
    let note = nova_brain::Came {
        ext: "e1".into(),
        talk: "t1".into(),
        title: "Recipes".into(),
        text: "Oat bread costs three".into(),
        at: nova_store::now(),
        ..Default::default()
    };
    brain.put("notes", &[note], None, nova_store::now()).unwrap();
    let (_door, _host) = house::start(folder.path());
    let mut owner = house::here(folder.path()).await;
    watch_questions(&mut owner).await;
    let road = Local::of(folder.path()).unwrap();
    for may in [false, true, false] {
        brain.lets_agents("notes", may).unwrap();
        let ask = call_on(road.dial().await.unwrap(), json!({"inbox": {"words":"bread"}}));
        let (answer, ()) = tokio::join!(ask, allow(&mut owner, "bread"));
        let answer = answer.unwrap();
        assert_eq!(answer["text"].as_str().unwrap().contains("Oat bread costs three"), may, "{answer}");
    }
}

#[tokio::test]
async fn another_computer_does_not_get_the_editor_protocol() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let (near, far) = tokio::io::duplex(4096);
    let request = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("remote".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(request).await.is_ok());
    let (mut ear, line, send) = nova_link::open(Box::new(near));
    line.send(Out::words(&json!({"editor":{"sessions":{}}})).unwrap());
    tokio::select! {
        _ = send => panic!("the remote could not send"),
        reply = timeout(LONG_ENOUGH, ear.frame()) => assert!(reply.unwrap().is_err()),
    }
}

#[tokio::test]
async fn searching_the_inbox_does_not_grant_a_session_history() {
    let (folder, mut brain) = inbox();
    for (key, kind, text) in [
        ("session-only", brain::Kind::Agent, "Rye bread in a private session"),
        ("meeting", brain::Kind::Meeting, "Rye bread in a meeting"),
    ] {
        brain.feed(key, kind, key, "").unwrap();
        brain.lets_agents(key, true).unwrap();
        let note = nova_brain::Came {
            ext: "one".into(),
            talk: "lunch".into(),
            title: "Menu".into(),
            text: text.into(),
            at: nova_store::now(),
            ..Default::default()
        };
        brain.put(key, &[note], None, nova_store::now()).unwrap();
    }
    let (_door, _host) = house::start(folder.path());
    let mut owner = house::here(folder.path()).await;
    watch_questions(&mut owner).await;
    let both = brain.ask("", "Rye", None).unwrap().text;
    assert!(both.contains("in a private session") && both.contains("in a meeting"), "{both}");
    let road = Local::of(folder.path()).unwrap();
    let ask = call_on(road.dial().await.unwrap(), json!({"inbox":{"words":"Rye"}}));
    let (answer, ()) = tokio::join!(ask, allow(&mut owner, "Rye"));
    let answer = answer.unwrap();
    let text = answer["text"].as_str().unwrap();
    assert!(text.contains("in a meeting"), "{text}");
    assert!(!text.contains("in a private session"), "{text}");
}

#[tokio::test]
async fn silence_in_nova_is_a_refusal_and_a_late_click_cannot_run_it() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let ask = request(&house, json!({"prompt":{"sessionId":house.thread,"text":"say too-late"}}));
    let (answer, question) = tokio::join!(ask, question(&mut owner));
    assert!(answer.is_err());
    let late = Act::Answer { ask: question.id, answer: Answer::Picked(vec![0]) };
    assert!(matches!(owner.act(late).await, Outcome::No(_)));
    assert!(!house.log().contains("too-late"));
}

#[tokio::test]
async fn only_personal_web_pages_open_here_are_listed_and_queries_stay_in_nova() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let page = ThingId::new();
    let elsewhere = ThingId::new();
    let url = "https://page.example.test/work";
    for (id, address) in [(page, format!("{url}?search=today#work")), (elsewhere, format!("{url}/closed"))] {
        let kind = Kind::Page { url: address, profile: Profile::Mine };
        owner.does(Act::Make { id, workspace: house.space, kind, name: None }).await;
    }
    owner.up(&Up::Pages(vec![page]));
    let show = request(&house, json!({"pages":{}}));
    let (answer, ()) = tokio::join!(show, allow(&mut owner, "web pages"));
    assert_eq!(answer.unwrap(), json!({"pages":[{"pageId":page,"url":url}]}));
}

#[tokio::test]
async fn the_reply_to_a_person_who_joins_a_turn_stays_in_nova() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let prompt = json!({"prompt":{"sessionId":house.thread,"text":"say started\nhold\nsay done"}});
    let steer = async {
        allow(&mut owner, "started").await;
        owner.until_said("started").await;
        owner.does(house::say(house.thread, "additional-private-words", How::Now)).await;
        owner.until_said("And: additional-private-words").await;
        std::fs::write(house.folder.path().join("go"), []).unwrap();
        owner.until_said("done").await;
    };
    let (answer, ()) = tokio::join!(request(&house, prompt), steer);
    assert!(answer.is_err(), "sharing a different conversation requires a new press: {answer:?}");
}

#[tokio::test]
async fn a_long_turn_includes_its_first_answer_and_keeps_private_steps_out() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    // Pretend's "notes" publishes a thought as words. Distinct "note" events keep the thoughts private and separate.
    let middle = (0..105).map(|n| format!("note step-{n}\nthink hidden\n")).collect::<String>();
    let text = format!("say first\n{middle}say last");
    let prompt = request(&house, json!({"prompt":{"sessionId":house.thread,"text":text}}));
    let (answer, ()) = tokio::join!(prompt, allow(&mut owner, "first"));
    owner.until_over().await;
    assert!(owner.items().iter().filter(|it| matches!(it.body, Body::Thought { .. })).count() > 100);
    assert_eq!(answer.unwrap()["text"], "first\nlast");
}

#[tokio::test]
async fn a_page_that_asks_for_sign_in_shares_no_text() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let id = ThingId::new();
    let url = "https://page.example.test/work";
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    owner.does(Act::Make { id, workspace: house.space, kind, name: None }).await;
    owner.up(&Up::Pages(vec![id]));
    let show = async {
        allow(&mut owner, url).await;
        loop {
            if let Down::Page(it) = owner.hear().await.unwrap() {
                let answer = PageAnswer {
                    ok: true,
                    signed: Some("page.example.test".into()),
                    text: "private result".into(),
                    ..Default::default()
                };
                owner.up(&Up::Paged { id: it.id, answer });
                break;
            }
        }
    };
    let (answer, ()) = tokio::join!(request(&house, json!({"read_page":{"pageId":id}})), show);
    assert!(!answer.unwrap_err().contains("private result"));
}

#[tokio::test]
async fn the_main_conversation_and_shared_rooms_are_not_editor_sessions() {
    let (house, mut owner) = House::new().await;
    let main = watch_questions(&mut owner).await;
    house.invite(&mut owner, rooms::May::Read, rooms::See::All).await;
    let list = request(&house, json!({"sessions":{}}));
    let (answer, ()) = tokio::join!(list, allow(&mut owner, "sessions"));
    assert_eq!(answer.unwrap()["sessions"], json!([]));
    for session in [main, house.thread] {
        let answer = request(&house, json!({"read_session":{"sessionId":session}})).await;
        assert!(answer.unwrap_err().contains("private session"));
    }
}

#[tokio::test]
async fn a_large_answer_is_not_silently_reported_as_complete() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    for (count, fits) in [(131, true), (132, false)] {
        let text = format!("flood {count}");
        let prompt = request(&house, json!({"prompt":{"sessionId":house.thread,"text":text}}));
        let (answer, ()) = tokio::join!(prompt, allow(&mut owner, "flood"));
        if fits {
            let answer = answer.unwrap();
            let full = format!("Flood:{}", "0123456789".repeat(count * 100));
            assert!(answer["text"] == full, "all the words fit");
        } else {
            assert!(answer.is_err(), "the person can read the full reply in Nova");
        }
    }
}

async fn read_session(house: &House, owner: &mut Seat) -> Result<Value, String> {
    let request = request(house, json!({"read_session":{"sessionId":house.thread}}));
    tokio::join!(request, allow(owner, "read recent")).0
}

#[tokio::test]
async fn recent_messages_are_counted_after_skipping_private_steps() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let steps = (0..105).map(|n| format!("note step-{n}\nthink hidden\n")).collect::<String>();
    let text = format!("say only-answer\n{steps}");
    assert_eq!(owner.says(house.thread, &text).await, Outcome::Ok);
    owner.until_over().await;
    assert!(owner.items().iter().filter(|it| matches!(it.body, Body::Thought { .. })).count() > 100);
    let history = read_session(&house, &mut owner).await.unwrap();
    assert_eq!(history["messages"], json!([{"role":"user","text":text},{"role":"agent","text":"only-answer"}]));
}

#[tokio::test]
async fn a_session_read_cannot_pass_off_a_cut_message_as_a_complete_one() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    for (count, fits) in [(131, true), (132, false)] {
        let text = format!("flood {count}");
        let prompt = request(&house, json!({"prompt":{"sessionId":house.thread,"text":text}}));
        let (answer, ()) = tokio::join!(prompt, allow(&mut owner, "flood"));
        assert_eq!(answer.is_ok(), fits);
        let history = read_session(&house, &mut owner).await;
        if fits {
            let history = history.unwrap();
            let full = format!("Flood:{}", "0123456789".repeat(count * 100));
            assert!(history["messages"][1]["text"] == full);
        } else {
            assert!(history.is_err(), "a 132006-byte answer cannot fit in 128 KiB");
        }
    }
}

async fn make_sessions(house: &House, owner: &mut Seat, count: usize) {
    for _ in 1..count {
        let kind = Kind::Thread { pick: None };
        owner.does(Act::Make { id: ThingId::new(), workspace: house.space, kind, name: None }).await;
    }
}

async fn list(house: &House, owner: &mut Seat, args: Value) -> Result<Value, String> {
    let request = request(house, json!({"sessions":args}));
    tokio::join!(request, allow(owner, "sessions")).0
}

#[tokio::test]
async fn a_full_last_page_does_not_request_an_extra_press() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    make_sessions(&house, &mut owner, 100).await;
    let page = list(&house, &mut owner, json!({})).await.unwrap();
    assert_eq!(page["sessions"].as_array().unwrap().len(), 100);
    assert!(page.get("nextCursor").is_none());
}

#[tokio::test]
async fn losing_the_cursor_does_not_hide_the_rest_of_the_list() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    make_sessions(&house, &mut owner, 101).await;
    let first = list(&house, &mut owner, json!({})).await.unwrap();
    let id: ThingId = serde_json::from_value(first["nextCursor"].clone()).unwrap();
    let next = json!({"cursor":id});
    let second = list(&house, &mut owner, next.clone()).await.unwrap();
    assert_eq!(second["sessions"].as_array().unwrap().len(), 1);
    assert!(second.get("nextCursor").is_none());
    owner.does(Act::Delete { id }).await;
    assert!(list(&house, &mut owner, next).await.is_err(), "the cursor expired");
}

// PageWant::Look includes the title and full address from the browser, before Act::Went reaches the host.
async fn reading(location: Option<&str>) -> Result<Value, String> {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let id = ThingId::new();
    let url = "https://page.example.test/work?search=today#notes";
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    owner.does(Act::Make { id, workspace: house.space, kind, name: None }).await;
    owner.up(&Up::Pages(vec![id]));
    let show = async {
        let ask = question(&mut owner).await;
        assert!(ask.text.contains("https://page.example.test/work"));
        assert!(!ask.text.contains("search") && !ask.text.contains("notes"));
        owner.does(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
        loop {
            if let Down::Page(it) = owner.hear().await.unwrap() {
                assert_eq!(it.want, PageWant::Look);
                let header = location.map(|at| format!("\"Work \"in progress\"\" {at}\n")).unwrap_or_default();
                let answer = PageAnswer { ok: true, text: format!("{header}Only visible words"), ..Default::default() };
                owner.up(&Up::Paged { id: it.id, answer });
                break;
            }
        }
    };
    tokio::join!(request(&house, json!({"read_page":{"pageId":id}})), show).0
}

#[tokio::test]
async fn a_page_read_does_not_export_the_browser_header() {
    let answer = reading(Some("https://page.example.test/work?search=today#notes")).await.unwrap();
    let text = answer["text"].as_str().unwrap();
    assert!(text.contains("Only visible words"));
    assert!(!text.contains("search") && !text.contains("notes") && !text.contains("in progress"), "{text}");
}

#[tokio::test]
async fn a_page_read_checks_the_address_seen_by_the_browser_before_navigation_is_reported() {
    for at in [
        Some("https://page.example.test/other"),
        Some("https://page.example.test/work?search=tomorrow#notes"),
        Some("https://page.example.test/work?search=today#elsewhere"),
        None,
    ] {
        let error = reading(at).await.unwrap_err();
        assert!(error.contains("changed") && !error.contains("Only visible words"));
    }
}

async fn tell_nova(owner: &mut Seat, main: ThingId, text: &str) {
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    let item = ItemId::new();
    owner.does(Act::Say { thing: main, item, text: text.into(), files: vec![], pick, how: How::Next }).await;
}

#[tokio::test]
async fn closing_an_editor_question_restores_the_waiting_agent_question() {
    let (house, mut owner) = House::new().await;
    let main = watch_questions(&mut owner).await;
    tell_nova(&mut owner, main, "ask first-command\nsay still-here").await;
    let agent = loop {
        if let Down::Items { items, .. } = owner.hear().await.unwrap()
            && let Some(ask) = items.iter().find_map(|it| match &it.body {
                Body::Ask(a) if a.state == AskState::Open && it.run.is_some() => Some(a.clone()),
                _ => None,
            })
        {
            break ask;
        }
    };
    let decline = async {
        let ask = question(&mut owner).await;
        owner.does(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![1]) }).await;
    };
    let (reply, ()) = tokio::join!(request(&house, json!({"sessions":{}})), decline);
    assert!(reply.is_err());
    owner.does(Act::Later { thing: main, until: Some(i64::MAX) }).await;
    let latest = owner
        .heard
        .iter()
        .rev()
        .find_map(|down| match down {
            Down::Rows { rows, .. } => rows.iter().rev().find_map(|row| match row {
                Row::Thing(t) if t.id == main => Some(t),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    assert_eq!(latest.line, agent.text);
    owner.does(Act::Answer { ask: agent.id, answer: Answer::Allow }).await;
    owner.until_said("still-here").await;
}

#[tokio::test]
async fn an_editor_search_is_never_a_step_by_the_main_agent() {
    let (mut house, mut owner) = House::new().await;
    let main = watch_questions(&mut owner).await;
    tell_nova(&mut owner, main, "say at-work\nhold\nsay complete").await;
    owner.until_said("at-work").await;
    let search = request(&house, json!({"inbox":{"words":"apples"}}));
    let (reply, ()) = tokio::join!(search, allow(&mut owner, "apples"));
    assert!(reply.is_ok(), "{reply:?}");
    std::fs::write(house.folder.path().join("go"), []).unwrap();
    owner.until_said("complete").await;
    owner.until_over().await;
    assert!(!owner.items().iter().any(|i| matches!(&i.body, Body::Did(did) if did.what == tools::What::Found)));
    house.host.end();
    let mut store = nova_store::Store::open(&house.folder.path().join("nova.db")).unwrap();
    let (outside, _) = store.write(nova_store::Keep::Soon, |w| w.kept::<String>("outside", main.0)).unwrap();
    assert_eq!(outside, None);
}

#[tokio::test]
async fn losing_the_last_window_withdraws_a_live_editor_turn() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let prompt = json!({"prompt":{"sessionId":house.thread,"text":"say started\nhold\nsay should-not-finish"}});
    let close = async {
        allow(&mut owner, "started").await;
        owner.until_said("started").await;
        owner.line.end(None);
        drop(owner);
    };
    let (reply, ()) = tokio::join!(request(&house, prompt), close);
    assert!(reply.is_err());
    let mut back = house::here(house.folder.path()).await;
    back.open(house.thread);
    std::fs::write(house.folder.path().join("go"), []).unwrap();
    back.until_over().await;
    assert!(back.items().iter().any(|i| matches!(&i.body, Body::Ended(end) if end.why == Why::Stopped)));
    assert!(!back.talk().iter().any(|(_, text)| text == "should-not-finish"));
}

#[tokio::test]
async fn a_reply_stays_in_nova_if_the_session_moves_after_delivery() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let workspace = WorkspaceId::new();
    owner.does(Act::MakeWorkspace { id: workspace, name: "Elsewhere".into(), folder: None }).await;
    let prompt = json!({"prompt":{"sessionId":house.thread,"text":"say started\nhold\nsay new-project"}});
    let change = async {
        allow(&mut owner, "started").await;
        owner.until_said("started").await;
        owner.does(Act::Move { id: house.thread, workspace }).await;
        std::fs::write(house.folder.path().join("go"), []).unwrap();
    };
    let (answer, ()) = tokio::join!(request(&house, prompt), change);
    assert!(!answer.unwrap_err().contains("new-project"));
}

#[tokio::test]
async fn a_team_board_and_its_members_are_not_private_editor_sessions() {
    let (mut house, owner) = House::new().await;
    drop(owner);
    house.host.end();
    let (root, member) = (ThingId::new(), ThingId::new());
    // A finished board keeps its Thread row. Its private project also has one ordinary session.
    {
        let mut store = nova_store::Store::open(&house.folder.path().join("nova.db")).unwrap();
        store
            .write(nova_store::Keep::Disk, |w| {
                let mut board = Thing::new(root, house.space, Kind::Thread { pick: None }, "Team".into(), w.now);
                board.swarm = Some(Box::new(swarm::Swarm {
                    words: "Team project".into(),
                    target: None,
                    patience: 2,
                    stale: 0,
                    reason: Some(swarm::Reason::Finished),
                    members: vec![member],
                    until: w.now,
                    lower: false,
                    attempts: 2,
                    tried: 1,
                    pending: None,
                    share: 1,
                    best: None,
                    final_requested: false,
                    final_score: None,
                    state: swarm::State::Done,
                }));
                w.put_thing(board)?;
                let mut person = Thing::new(member, house.space, Kind::Thread { pick: None }, "Member".into(), w.now);
                person.from = Some(root);
                person.lane = Some(Box::default());
                w.put_thing(person)
            })
            .unwrap();
    }
    (house.door, house.host) = house::start(house.folder.path());
    let mut owner = house::here(house.folder.path()).await;
    watch_questions(&mut owner).await;
    let page = list(&house, &mut owner, json!({})).await.unwrap();
    assert_eq!(page["sessions"].as_array().unwrap().len(), 1, "{page}");
    assert_eq!(page["sessions"][0]["sessionId"], house.thread.to_string());
    for id in [root, member] {
        let error = request(&house, json!({"read_session":{"sessionId":id}})).await.unwrap_err();
        assert!(error.contains("private session"), "{error}");
    }
}

#[tokio::test]
async fn stopping_an_idle_editor_question_refuses_it_and_rejects_a_late_press() {
    let (house, mut owner) = House::new().await;
    let main = watch_questions(&mut owner).await;
    let stop = async {
        let ask = question(&mut owner).await;
        owner.does(Act::Stop { thing: main }).await;
        let late = Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) };
        assert!(matches!(owner.act(late).await, Outcome::No(_)));
    };
    let (reply, ()) = tokio::join!(request(&house, json!({"sessions":{}})), stop);
    assert!(reply.is_err());
    assert!(list(&house, &mut owner, json!({})).await.is_ok());
}

#[tokio::test]
async fn a_session_that_becomes_active_cannot_skip_past_the_list_cursor() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    make_sessions(&house, &mut owner, 101).await;
    let first = list(&house, &mut owner, json!({})).await.unwrap();
    let next = json!({"cursor":first["nextCursor"]});
    let tail = list(&house, &mut owner, next.clone()).await.unwrap();
    assert_eq!(tail["sessions"].as_array().unwrap().len(), 1);
    let id: ThingId = serde_json::from_value(tail["sessions"][0]["sessionId"].clone()).unwrap();
    owner.open(id);
    tell_nova(&mut owner, id, "say active").await;
    owner.until_said("active").await;
    owner.until_over().await;
    let still = list(&house, &mut owner, next).await.unwrap();
    assert_eq!(still["sessions"].as_array().unwrap().len(), 1, "{still}");
    assert_eq!(still["sessions"][0]["sessionId"], id.to_string());
    assert!(still.get("nextCursor").is_none());
}

#[tokio::test]
async fn matching_private_sessions_cannot_crowd_an_eligible_result_out_of_the_inbox() {
    let (folder, mut brain) = inbox();
    for (key, kind, count) in [("meeting", brain::Kind::Meeting, 1), ("private", brain::Kind::Agent, 2000)] {
        brain.feed(key, kind, key, "").unwrap();
        brain.lets_agents(key, true).unwrap();
        let notes = (0..count)
            .map(|i| nova_brain::Came {
                ext: format!("entry-{i}"),
                talk: "lunch".into(),
                title: "Menu".into(),
                text: format!("Rye in {key} {i}"),
                at: nova_store::now(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        brain.put(key, &notes, None, nova_store::now()).unwrap();
    }
    let (_door, _host) = house::start(folder.path());
    let mut owner = house::here(folder.path()).await;
    watch_questions(&mut owner).await;
    let stream = Local::of(folder.path()).unwrap().dial().await.unwrap();
    let ask = call_on(stream, json!({"inbox":{"words":"Rye"}}));
    let (answer, ()) = tokio::join!(ask, allow(&mut owner, "Rye"));
    let answer = answer.unwrap();
    let text = answer["text"].as_str().unwrap();
    assert!(text.contains("Rye in meeting 0"), "{text}");
    assert!(!text.contains("private"), "{text}");
}
