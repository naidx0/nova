//! Slack through an app of one's own. Slack is a made-up one on this computer with the real engine behind the window, and
//! its pages are numbers: what the person does there is said by the test.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use nova_model::ServerId;
use nova_model::servers::{Login, slack_form};
use nova_pages::{Holder, News};
use stencil_ui::{Key, Modifiers};

use super::allow::{front, visit_of};
use super::seen;
use super::tests::{has_page, says_of};
use crate::control::orchard::{allow, serve};
use crate::tests::Screen;

const APP: &str = "4711001122.9922003344";

/// Gives where it takes calls, and which apps came to it for a key.
fn slack() -> (String, Arc<Mutex<Vec<String>>>) {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/slack/api", door.local_addr().unwrap());
    let apps = Arc::<Mutex<Vec<String>>>::default();
    let came = Arc::clone(&apps);
    serve(door, move |path, bearer, body| {
        let says = if path.ends_with("/oauth.v2.access") {
            let body = String::from_utf8_lossy(body);
            assert!(!body.contains("client_secret"), "{body}");
            came.lock().unwrap().extend(body.split('&').find_map(|it| it.strip_prefix("client_id=")).map(Into::into));
            r#"{"ok":true,"authed_user":{"id":"U1","access_token":"a-word-for-ada","token_type":"user"}}"#
        } else if bearer != "Bearer a-word-for-ada" {
            r#"{"ok":false,"error":"invalid_auth"}"#
        } else {
            r#"{"ok":true,"user_id":"U1","messages":{"matches":[]},"channels":[]}"#
        };
        Some((200, String::new(), says.into()))
    });
    (at, apps)
}

/// One looks for it in Connections, says yes, and is on Slack's page for a new app.
fn begins(at: &str) -> (Screen, nova_model::ThingId) {
    nova_desk::services::pretend("Slack", at);
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    super::web(&mut s.window.nova).allows.pretends = Some(100);
    s.press("#settings");
    s.press("#connections");
    s.every();
    s.press("#connect");
    s.types("Slack");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(
        (s.says(".yes-title"), s.says(".yes-line")),
        ("Connect Slack?".into(), "Uses an app you create. Nova fills in the details".into())
    );
    s.press("#yes");
    s.run(300.0);
    let page = has_page(&mut s, &slack_form(at));
    (s, page)
}

const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];

fn asks_for_allow(s: &mut Screen) -> ServerId {
    s.until("Slack asks for the Allow", |s| front(&s.window.nova).is_some());
    s.run(300.0);
    let id = front(&s.window.nova).unwrap();
    s.until("it waits", |s| {
        s.window.nova.desk.server(id).is_some_and(|it| it.login == Some(Login::Waiting) && !it.loading)
    });
    s.run(100.0);
    id
}

fn row(s: &Screen, id: ServerId) -> String {
    s.told(&format!("#server-{id}"))
}

#[test]
fn an_app_of_my_own_brings_slack_and_i_only_press_create_and_allow() {
    let (at, apps) = slack();
    let (mut s, page) = begins(&at);
    let card = s.says(".page-makes");
    let place = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.rect(it)
    };
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let (page, card) = (place(&mut s, ".page-lies"), place(&mut s, ".page-makes"));
        assert!(
            page[3] > 300.0 && page[1] + page[3] <= card[1] - 8.0,
            "it covers what is to be pressed: {page:?} {card:?}"
        );
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(200.0);
    for step in ["Sign in to Slack", "click Next, then Create", "Click Allow"] {
        assert!(card.contains(step), "{card}");
    }
    says_of(&mut s, page, News::App(APP.into()));
    let id = asks_for_allow(&mut s);
    assert!(s.window.nova.desk.thing(page).is_none_or(|it| it.settled), "the page with its secrets is put away");
    let visit = visit_of(&s.window.nova, id);
    assert!(visit.contains(&format!("client_id={APP}")) && visit.contains("code_challenge="), "{visit}");
    allow(&visit);
    s.until("it is said", |s| s.says(".note").contains("Slack is connected"));
    assert_eq!(*apps.lock().unwrap(), [APP]);
    s.until("its tick, where I pressed", |s| s.works(&format!("#server-{id}")));
    s.opens(&format!("#server-{id}"));
    assert!(row(&s, id).contains("No new talks"), "{}", row(&s, id));
    assert!(s.window.nova.went.is_empty(), "no other browser opened");
    assert!(seen(&s.window.nova).slack.is_none());
}

/// It is on since 29 December 2026 (`SLACK_OWN`). Slack is the one of ours here and not a made-up one, so nobody says yes.
#[test]
fn slack_is_offered_wherever_the_others_are_and_opens_nothing_before_the_yes() {
    use nova_desk::services;
    let slack = services::by_key("slack").unwrap();
    assert!(slack.no().is_none() && services::find("").iter().any(|it| it.key == "slack"));
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    assert!(s.window.nova.desk.fills().any(|it| it.0.key == "slack" && !it.1));
    // The Inbox, with what one could connect there.
    s.press("#control");
    // It is there once the Inbox has looked everywhere, and that takes as long as it takes.
    s.until("Slack in the Inbox", |s| s.says(".centre").contains("Slack"));
    // A talk that asks for it.
    s.press("#new-tab");
    s.say("say I want Slack");
    s.until("the answer", |s| s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.typed(thing, "connect Slack"));
    assert!(s.window.nova.desk.lacks(thing).is_some());
    // Whoever looks for it by its name is asked first, and no page opens.
    s.press("#settings");
    s.press("#connections");
    s.every();
    s.press("#connect");
    s.types("Slack");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Connect Slack?");
    assert!(!s.text().contains("hasn't approved Nova yet"), "{}", s.text());
    assert!(seen(&s.window.nova).slack.is_none() && s.window.nova.desk.servers().is_empty());
}

/// A link to a talk is no yes to an app of one's own.
#[test]
fn a_link_to_slack_asks_before_its_page_opens() {
    let (at, _) = slack();
    nova_desk::services::pretend("Slack", &at);
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#settings");
    s.press("#connections");
    s.every();
    s.press("#connect");
    s.types("https://team.slack.com/archives/C1");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Connect Slack?");
    assert!(seen(&s.window.nova).slack.is_none(), "no page before the yes");
    s.press("#yes");
    s.run(300.0);
    has_page(&mut s, &slack_form(&at));
}

/// It is not there yet, so there is nothing to sign out of: only its page, which would go on by itself.
#[test]
fn who_cancels_in_the_talk_has_no_page_of_slack_left_that_goes_on() {
    let (at, _) = slack();
    nova_desk::services::pretend("Slack", &at);
    let mut s = Screen::new();
    s.say("say I want Slack");
    s.until("the answer", |s| s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.types("connect Slack");
    s.until("the offer", |s| !s.all(".lacks-yes").is_empty());
    s.run(300.0);
    s.press(".lacks-yes");
    s.run(300.0);
    let page = has_page(&mut s, &slack_form(&at));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    s.until("it waits", |s| s.says(".lacks-no") == "Cancel");
    s.run(300.0);
    s.press(".lacks-no");
    s.run(300.0);
    assert!(s.window.nova.desk.thing(page).is_none_or(|it| it.settled), "its page is put away");
    assert!(seen(&s.window.nova).slack.is_none() && s.window.nova.desk.servers().is_empty());
}

/// Two talks in which Connect was pressed, and the page they share.
fn two_wait(at: &str) -> (Screen, [nova_model::ThingId; 2], nova_model::ThingId) {
    nova_desk::services::pretend("Slack", at);
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    super::web(&mut s.window.nova).allows.pretends = Some(100);
    let connects = |s: &mut Screen| {
        s.say("say I want Slack");
        s.until("the answer", |s| s.window.nova.desk.running().is_empty());
        let talk = s.window.nova.here().unwrap();
        s.types("connect Slack");
        s.until("the offer", |s| !s.all(".lacks-yes").is_empty());
        s.run(300.0);
        s.press(".lacks-yes");
        s.run(300.0);
        (talk, has_page(s, &slack_form(at)))
    };
    let (one, page) = connects(&mut s);
    s.press("#new-tab");
    let (two, same) = connects(&mut s);
    assert_eq!(page, same, "there is one app to make, so there is no second form");
    (s, [one, two], page)
}

fn cancels(s: &mut Screen, talk: nova_model::ThingId) {
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
    s.until("it waits", |s| s.says(".lacks-no") == "Cancel");
    s.run(300.0);
    s.press(".lacks-no");
    s.run(300.0);
}

fn stands(s: &Screen, page: nova_model::ThingId) -> bool {
    let there = s.window.nova.desk.thing(page).is_some_and(|it| !it.settled);
    assert_eq!(seen(&s.window.nova).slack.is_some(), there);
    there
}

#[test]
fn the_page_of_slack_stays_until_the_last_talk_that_waits_cancels() {
    let (at, _) = slack();
    let (mut s, [one, two], page) = two_wait(&at);
    cancels(&mut s, one);
    assert!(stands(&s, page), "the other one waits for it");
    cancels(&mut s, two);
    assert!(!stands(&s, page));
}

/// One that is gone waits for nothing.
#[test]
fn a_talk_that_was_deleted_does_not_keep_the_page_of_slack() {
    let (at, _) = slack();
    let (mut s, [one, two], page) = two_wait(&at);
    s.window.nova.act(|d| d.delete(one));
    s.run(300.0);
    assert!(stands(&s, page));
    cancels(&mut s, two);
    assert!(!stands(&s, page));
}

/// Its sign-in is one for both as well.
#[test]
fn who_cancels_while_slack_asks_for_the_allow_does_not_end_it_for_the_other_talk() {
    let (at, _) = slack();
    let (mut s, [one, _], page) = two_wait(&at);
    says_of(&mut s, page, News::App(APP.into()));
    let id = asks_for_allow(&mut s);
    cancels(&mut s, one);
    assert_eq!(s.window.nova.desk.server(id).and_then(|it| it.login), Some(Login::Waiting));
    allow(&visit_of(&s.window.nova, id));
    s.until("it is there", |s| s.says(".note").contains("Slack is connected"));
}

/// They said yes in Connections, and a talk that shares the page cannot take that back.
#[test]
fn a_page_of_slack_that_was_begun_in_connections_outlives_the_cancel_of_a_talk() {
    let (at, _) = slack();
    let (mut s, page) = begins(&at);
    s.press("#new-tab");
    s.say("say I want Slack");
    s.until("the answer", |s| s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.types("connect Slack");
    s.until("the offer", |s| !s.all(".lacks-yes").is_empty());
    s.run(300.0);
    s.press(".lacks-yes");
    s.run(300.0);
    assert_eq!(has_page(&mut s, &slack_form(&at)), page);
    cancels(&mut s, talk);
    assert!(stands(&s, page));
}

/// Nobody reads it on a page that an agent has, or that looks different one day.
#[test]
fn i_can_write_the_number_of_my_app_myself() {
    let (at, apps) = slack();
    let (mut s, page) = begins(&at);
    says_of(&mut s, page, News::Held(Holder::Agent(uuid::Uuid::from_u128(1))));
    assert!(s.all(".page-makes").is_empty(), "an agent has the page");
    says_of(&mut s, page, News::Held(Holder::Nobody));
    assert!(s.all("#slack-number").is_empty() && s.all(".page-makes .main").is_empty(), "what is next is at Slack");
    s.press("#slack-writes");
    s.run(100.0);
    s.types("the-word-that-signs");
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert!(s.says(".note").contains("A Client ID is two numbers separated by a dot"), "{}", s.says(".note"));
    assert!(s.window.nova.desk.servers().is_empty());
    s.window.nova.later(|doc, _| {
        let field = doc.get_element_by_id("slack-number").unwrap();
        doc.set_input_value(field, "");
    });
    s.run(100.0);
    s.press("#slack-number");
    s.types(&format!(" {APP} "));
    s.press("#slack-use");
    let id = asks_for_allow(&mut s);
    allow(&visit_of(&s.window.nova, id));
    s.until("it is there", |s| s.says(".note").contains("Slack is connected"));
    assert_eq!(*apps.lock().unwrap(), [APP]);
}

/// A real page lies over it, which would be laid out again and jump with each step of its edge.
#[test]
fn whatever_the_card_says_neither_it_nor_the_page_changes_its_place() {
    let (at, _) = slack();
    let (mut s, page) = begins(&at);
    let both = |s: &mut Screen| {
        [".page-lies", ".page-makes"].map(|what| {
            let it = s.one(what);
            s.rect(it)
        })
    };
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let stood = both(&mut s);
        if s.all("#slack-number").is_empty() {
            s.press("#slack-writes");
        }
        for n in 0..30 {
            s.pictures.invalidate();
            s.moment();
            assert_eq!(both(&mut s), stood, "picture {n} at {wide}");
        }
    }
    let stood = both(&mut s);
    super::web(&mut s.window.nova).slack.iter_mut().for_each(|it| it.knows(APP));
    says_of(&mut s, page, News::Held(Holder::Nobody));
    assert!(s.says(".page-makes").contains("Click Allow in Slack next"), "{}", s.says(".page-makes"));
    assert_eq!(both(&mut s), stood);
}

/// Slack can forget what was filled in while one signs in.
#[test]
fn a_form_that_got_lost_is_filled_in_again_and_who_goes_away_connected_nothing() {
    let (at, _) = slack();
    let (mut s, page) = begins(&at);
    assert!(s.all("#slack-again").is_empty());
    let list = at.replace("/api", "/apps");
    says_of(&mut s, page, News::Address(format!("{at}/signin")));
    assert!(!seen(&s.window.nova).slack.as_ref().unwrap().went_again(), "they sign in");
    says_of(&mut s, page, News::Address(list));
    s.run(100.0);
    assert!(seen(&s.window.nova).slack.as_ref().unwrap().went_again(), "once by itself");
    assert_eq!(s.says("#slack-again"), "Fill in again");
    says_of(&mut s, page, News::Address(slack_form(&at)));
    assert!(s.all("#slack-again").is_empty());
    s.press("#slack-no");
    s.run(200.0);
    assert!(seen(&s.window.nova).slack.is_none() && s.window.nova.desk.servers().is_empty());
    assert!(s.window.nova.desk.thing(page).is_none_or(|it| it.settled));
}

/// That can take days. Its app is made and stays, so one goes on with a press.
#[test]
fn where_an_admin_has_to_allow_it_the_row_waits_and_i_go_on_later() {
    let (at, apps) = slack();
    let (mut s, page) = begins(&at);
    says_of(&mut s, page, News::App(APP.into()));
    let id = asks_for_allow(&mut s);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(200.0);
    let site = s.one(".allow-site b");
    assert!(s.window.ui.scroll_size(site).w <= s.window.ui.rect_now(site).raw().w + 0.6, "whose page it is, whole");
    s.press("#allow-admin");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("the row waits", |s| row(s, id).contains("Waiting for your admin"));
    assert!(!row(&s, id).contains("Sign-in page closed"), "{}", row(&s, id));
    s.acts(&format!("#server-{id}"));
    let again = asks_for_allow(&mut s);
    assert_eq!(again, id);
    let visit = visit_of(&s.window.nova, id);
    assert!(visit.contains(&format!("client_id={APP}")), "the same app: {visit}");
    allow(&visit);
    s.until("it is there", |s| row(s, id).contains("No new talks"));
    assert_eq!(*apps.lock().unwrap(), [APP]);
}

/// `NOVA_PICTURES=<folder>`: what one sees at each step.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_slack_through_my_own_app() {
    let (at, _) = slack();
    nova_desk::services::pretend("Slack", &at);
    for (theme, name) in [("night", "night"), ("ultra", "ultra")] {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        super::web(&mut s.window.nova).allows.pretends = Some(100);
        s.window.nova.act(|d| _ = d.set("frame", theme));
        s.press("#settings");
        s.press("#connections");
        s.every();
        s.press("#connect");
        s.types("Slack");
        s.key(Key::Enter, Modifiers::default());
        s.shots(&format!("slack-1-asks-{name}"), &SIZES, 500.0);
        s.press("#yes");
        s.run(300.0);
        let page = has_page(&mut s, &slack_form(&at));
        s.shots(&format!("slack-2-create-{name}"), &SIZES, 500.0);
        s.press("#slack-writes");
        s.shots(&format!("slack-2-paste-{name}"), &SIZES, 500.0);
        says_of(&mut s, page, News::App(APP.into()));
        let id = asks_for_allow(&mut s);
        s.shots(&format!("slack-3-allow-{name}"), &SIZES, 500.0);
        s.press("#allow-admin");
        s.until("the row waits", |s| row(s, id).contains("Waiting for your admin"));
        s.shots(&format!("slack-4-admin-{name}"), &SIZES, 500.0);
        s.acts(&format!("#server-{id}"));
        asks_for_allow(&mut s);
        allow(&visit_of(&s.window.nova, id));
        s.until("it is there", |s| row(s, id).contains("No new talks"));
        s.shots(&format!("slack-5-there-{name}"), &SIZES, 500.0);
    }
}

/// `NOVA_PICTURES=<folder>`: the card comes, and the field takes the place of the steps, at 120 pictures a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_card_at_slack() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("slack-film");
    std::fs::create_dir_all(&folder).unwrap();
    let (at, _) = slack();
    nova_desk::services::pretend("Slack", &at);
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.window.ui.set_viewport(1100.0, 700.0, 1.5);
    s.press("#settings");
    s.press("#connections");
    s.every();
    s.press("#connect");
    s.types("Slack");
    s.key(Key::Enter, Modifiers::default());
    s.run(500.0);
    // The page itself is another program's and not in these pictures: its place has a colour here.
    let (label, body) = (s.window.ui.create(stencil_ui::Tag::Div), s.window.ui.body());
    s.window.ui.set_style(label, "position: fixed; z-index: 99; left: 260px; top: 70px; padding: 6px 12px; font: 600 16px sans-serif; color: #000; background: #ffd34d; border-radius: 8px");
    let says = s.window.ui.append_text(label, "");
    s.window.ui.append(body, label);
    let mut n = 0;
    let mut films = |s: &mut Screen, words: &str| {
        s.window.ui.set_text(says, words);
        for _ in 0..36 {
            if let Some(page) = s.all(".page-lies").first() {
                s.window.ui.set_style(*page, "background: #2f5d8a");
            }
            s.pictures.invalidate();
            s.moment();
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    films(&mut s, "0  At rest");
    s.press("#yes");
    films(&mut s, "1  Connect: the page and its card");
    s.run(300.0);
    s.press("#slack-writes");
    films(&mut s, "2  Paste the Client ID");
}
