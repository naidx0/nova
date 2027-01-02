//! Who signs out of an agent at one computer means all of their own, and is asked once. Two computers, each with a real engine.
//! The command here is typed in a terminal as always, and the engine of the other one runs its own.

use std::path::Path;
use std::time::Duration;

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::signed::{How, signs};
use serde_json::{Value, json};

use super::one::chooses;
use super::{SWITCH, home, names, second};
use crate::control::places_tests::{joins, no};
use crate::control::tests::connected;
use crate::devices::tests::{TurnsOff, screen_and_engine};
use crate::terminal::tests::first;
use crate::tests::Screen;

fn agent(name: &str, label: &str, more: Value) -> Value {
    let mut it = json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "says_who": true,
        "sign_in": "echo login"});
    more.as_object().unwrap().iter().for_each(|(key, is)| it[key] = is.clone());
    it
}

/// The Laptop and the Desk that it works with. On each there is what `before` puts there.
fn two(before: impl Fn(&Path), each: impl Fn(&mut Screen)) -> (Screen, Screen, TurnsOff) {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let book = MemoryLookup::new();
    let (mut desk, engine) = screen_and_engine("Desk", &book, &before);
    let (mut laptop, _) = screen_and_engine("Laptop", &book, &before);
    for s in [&mut desk, &mut laptop] {
        connected(s);
        each(s);
    }
    connected(&mut laptop);
    joins(&mut laptop, &mut desk);
    laptop.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    no(&mut laptop);
    laptop.until("who is in there", |s| {
        let all = signs(&s.window.nova.desk);
        all.lines.iter().any(|it| it.how.len() == 2 && it.how.iter().all(|it| *it == How::In))
    });
    (laptop, desk, engine)
}

fn with(agent: &Value) -> (Screen, Screen, TurnsOff) {
    let all = json!([agent]).to_string();
    two(|data| std::fs::write(data.join("agents.json"), &all).unwrap(), |_| ())
}

/// What the engine there was to do is done, if there was anything.
fn rests(s: &mut Screen) {
    for _ in 0..60 {
        s.run(32.0);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `says`: the title and the line of the question. `here`: what is typed at this computer. `there`: what the engine of the other
/// one does.
fn goes_to_all(agent: &Value, press: &str, says: [&str; 2], here: &str, there: &str) {
    for (answer, all) in [("#yes", true), ("#yes-aside", false)] {
        let (mut laptop, desk, _engine) = with(agent);
        chooses(&mut laptop, press);
        assert_eq!([".yes-title", ".yes-line"].map(|it| laptop.says(it)), says);
        assert_eq!(["#yes", "#yes-aside"].map(|it| laptop.says(it)), ["Sign out", "Only on Laptop"]);
        assert!(first(&laptop).is_empty() && !desk.log().contains("signs out"), "first comes the answer");
        laptop.press(answer);
        laptop.until("its command here", |s| first(s) == [here]);
        laptop.until("the question has gone", |s| s.all(".yes-all").is_empty());
        if all {
            laptop.until("and at the other computer", |_| desk.log().lines().any(|it| it.ends_with(there)));
        }
        rests(&mut laptop);
        assert!(laptop.all(".yes-all").is_empty(), "one answer is enough");
        assert_eq!(desk.log().matches("signs out").count(), usize::from(all), "{answer}: {}", desk.log());
    }
}

#[test]
fn the_only_account_of_an_agent_is_signed_out_on_all_computers() {
    let grok = agent("grok", "Grok Build", json!({"accounts": false}));
    let says = ["Sign out of Grok Build on all computers?", ""];
    goes_to_all(&grok, "Sign out", says, "echo logout", "signs out grok");
}

/// One question for both things that there are to say.
#[test]
fn antigravity_is_signed_out_on_all_computers_with_one_question() {
    let agy = agent("antigravity", "Antigravity", json!({"accounts": false}));
    let says = ["Sign out of Antigravity on all computers?", "This also signs you out of the Antigravity app"];
    goes_to_all(&agy, "Sign out", says, "echo logout", "signs out antigravity");
}

#[test]
fn an_agent_that_can_have_more_accounts_is_signed_out_on_all_computers() {
    let claude = agent("claude", "Claude Code", json!({}));
    let says = ["Sign out of Claude Code on all computers?", ""];
    goes_to_all(&claude, "Sign out", says, "echo logout", "signs out claude");
}

#[test]
fn a_plan_of_omp_is_signed_out_on_all_computers() {
    let models = json!(["openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6"]);
    let omp = agent("omp", "OMP", json!({"can": {"signs_out": false}, "no_model": true, "models": models}));
    let says = ["Sign out of ChatGPT on all computers?", "OMP"];
    let here = "echo auth-broker logout openai-codex";
    goes_to_all(&omp, "Sign out of ChatGPT", says, here, "signs out omp of openai-codex");
}

/// One of two accounts, in the glass of the accounts and behind the dots of its plan in Usage. The other one stays.
#[test]
fn one_of_several_accounts_is_signed_out_on_all_computers() {
    for usage in [false, true] {
        let before = |data: &Path| std::fs::create_dir(data.join("accounts")).unwrap();
        let (mut laptop, desk, _engine) = two(before, |s| {
            second(s);
            s.window.nova.act(|d| {
                d.do_account(
                    0,
                    nova_model::DoAccount::Name { agent: "pretend".into(), account: "2".into(), name: "Work".into() },
                )
            });
            s.until("its explicit name", |s| {
                s.window.nova.desk.accounts(0, "pretend").and_then(|it| it.get("2")).is_some_and(|it| it.name == "Work")
            });
        });
        chooses_second_out(&mut laptop, usage);
        laptop.run(300.0);
        assert_eq!(laptop.says(".yes-title"), "Sign out of Work on all computers?", "usage: {usage}");
        laptop.press("#yes");
        for s in [&laptop, &desk].map(|s| home(s, "2").join("in")) {
            laptop.until("signed out on both", |_| !s.exists());
        }
        rests(&mut laptop);
        assert_eq!(desk.log().matches("signs out").count(), 1, "{}", desk.log());
    }
}

fn chooses_second_out(s: &mut Screen, usage: bool) {
    if usage {
        super::super::choices(&mut s.window.nova, 0, "pretend@2", "Pretend", "settings".into());
        s.run(300.0);
    } else {
        connected(s);
        s.opens("[id^=\"program-\"]");
        s.press(SWITCH);
        s.until("both", |s| names(s).len() == 2);
        s.press("#more-account-2");
    }
    s.choose("Sign out");
}

#[test]
fn default_named_accounts_are_only_signed_out_on_the_computer_chosen() {
    for usage in [false, true] {
        let before = |data: &Path| std::fs::create_dir(data.join("accounts")).unwrap();
        let (mut laptop, desk, _engine) = two(before, second);
        let local = home(&laptop, "2").join("in");
        chooses_second_out(&mut laptop, usage);
        laptop.until("the local account is out", |_| !local.exists());
        rests(&mut laptop);
        assert!(laptop.all("#yes").is_empty(), "a default name identifies no account on Desk, usage: {usage}");
        assert!(home(&desk, "2").join("in").exists(), "Desk's default-named account stays in, usage: {usage}");
        assert_eq!(desk.log().matches("signs out").count(), 0, "usage: {usage}: {}", desk.log());
    }
}

/// Found by a reader, 2 January: this computer has one account and the other one has two. The press was about one of them at
/// the most, and both were signed out there.
#[test]
fn the_only_account_here_signs_out_of_none_of_two_others_there() {
    let claude = json!([agent("claude", "Claude Code", json!({}))]).to_string();
    let before = |data: &Path| {
        std::fs::create_dir(data.join("accounts")).unwrap();
        std::fs::write(data.join("agents.json"), &claude).unwrap();
    };
    // The desk comes first.
    let is_desk = std::cell::Cell::new(true);
    let (mut laptop, desk, _engine) = two(before, |s| {
        if is_desk.replace(false) {
            let new = || nova_model::DoAccount::New { agent: "claude".into(), account: "2".into() };
            let home = s.folder().join("accounts/claude-2");
            s.window.nova.act(|d| d.do_account(0, new()));
            s.until("its folder", |_| home.exists());
            std::fs::write(home.join("in"), "").unwrap();
            s.window.nova.act(|d| d.do_account(0, new()));
            s.until("two", |s| s.window.nova.desk.accounts(0, "claude").is_some_and(|it| it.several()));
        }
    });
    laptop.until("both of the desk", |s| {
        let d = &s.window.nova.desk;
        d.own_computers().iter().any(|(at, _)| d.accounts(*at, "claude").is_some_and(|it| it.several()))
    });
    chooses(&mut laptop, "Sign out");
    if !laptop.all("#yes").is_empty() {
        laptop.press("#yes");
    }
    laptop.until("its command here", |s| first(s) == ["echo logout"]);
    rests(&mut laptop);
    assert_eq!(desk.log().matches("signs out").count(), 0, "{}", desk.log());
    assert!(desk.folder().join("accounts/claude-2/in").exists());
}

/// "A computer that is asleep does it as soon as it is there", and until then the row says so.
#[test]
fn a_computer_that_is_asleep_signs_out_when_it_wakes_up() {
    let (mut laptop, desk, engine) = with(&agent("grok", "Grok Build", json!({"accounts": false})));
    engine.off();
    let away = |s: &Screen| {
        let all = s.window.nova.desk.own_computers();
        all.iter().filter(|(_, it)| it.reach != nova_desk::Reach::Here).count() == 1
    };
    laptop.until("it is off", away);
    chooses(&mut laptop, "Sign out");
    laptop.press("#yes");
    const SAYS: &str = "Signs out on Desk when it's back online";
    laptop.until("the row says so", |s| connected_row(s).contains(SAYS));
    assert!(!desk.log().contains("signs out"));
    engine.on();
    laptop.until("it did", |_| desk.log().contains("signs out grok"));
    laptop.until("nothing is left to say", |s| !connected_row(s).contains(SAYS));
}

fn connected_row(s: &Screen) -> String {
    if s.all("#program-1").is_empty() { String::new() } else { s.says("#program-1") }
}

#[test]
#[ignore = "pictures for a person to look at"]
fn pictures_of_signing_out_on_all_computers() {
    const WIDE: [(f32, f32); 2] = [(1440.0, 900.0), (900.0, 700.0)];
    let (mut laptop, _desk, engine) = with(&agent("antigravity", "Antigravity", json!({"accounts": false})));
    chooses(&mut laptop, "Sign out");
    laptop.shots("asks", &WIDE, 400.0);
    engine.off();
    laptop.press("#yes");
    connected(&mut laptop);
    rests(&mut laptop);
    laptop.shots("sleeps", &WIDE, 400.0);
}
