//! A program that can have one sign-in only: another one takes its place. In the window with a real engine and a real shell, and
//! a script in the place of the program of the maker.

use serde_json::json;
use stencil_ui::{Key, Modifiers};

use crate::control::tests::connected;
use crate::tests::Screen;

/// What the script does: `logout` waits as long as there is a file `asks`, and signs out, unless there is a file `sticks`, which it says then. With a file `slow` its
/// program gives no answer after that. `login` waits for a file `go` and signs in when it says so, or says that it was
/// stopped. Each says so in a file `did`.
const DOES: &str = r#"cd "$1"; echo "$2" >> did
is() { cp "$1" agents.new; mv agents.new agents.json; }
if [ "$2" = logout ]; then while [ -e asks ]; do sleep 0.1; done; if [ -e sticks ]; then cat sticks; elif [ -e slow ]; then is hangs; else is out; fi; exit 0; fi
until [ -e go ]; do sleep 0.1; done
if grep -q in go; then rm go; is in; else rm go; echo "Login canceled"; fi
"#;

fn agy(signed_in: bool) -> Screen {
    one("antigravity", "Antigravity", signed_in)
}

/// Whether somebody is in Devin only a talk says.
fn one(name: &str, label: &str, signed_in: bool) -> Screen {
    Screen::with(|data| programs(data, name, label, signed_in))
}

/// What there is on that computer, before its engine looks.
fn programs(data: &std::path::Path, name: &str, label: &str, signed_in: bool) {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let at = data.display().to_string().replace('\\', "/");
    std::fs::write(data.join("agy.sh"), DOES).unwrap();
    for (file, is, model, hangs) in [
        ("in", true, "new", false),
        ("out", false, "old", false),
        ("hangs", false, "old", true),
        ("agents.json", signed_in, "old", false),
    ] {
        let all = json!([{"name": name, "label": label, "version": "1.6.5", "signed_in": is, "hangs": hangs,
            "talks": name == "devin", "says_who": false, "accounts": false, "models": [model],
            "sign_in": format!("sh '{at}/agy.sh' '{at}' login")}]);
        std::fs::write(data.join(file), all.to_string()).unwrap();
    }
}

fn did(s: &Screen) -> Vec<String> {
    let all = std::fs::read_to_string(s.folder().join("did")).unwrap_or_default();
    all.lines().map(str::to_owned).collect()
}

fn goes(s: &Screen, how: &str) {
    std::fs::write(s.folder().join("going"), how).unwrap();
    std::fs::rename(s.folder().join("going"), s.folder().join("go")).unwrap();
}

/// Behind the dots of its row.
fn chooses(s: &mut Screen, what: &str) {
    if s.all("#open-program-1 [data-does=\"more\"]").is_empty() {
        s.opens("#program-1");
    }
    s.press("#open-program-1 [data-does=\"more\"]");
    s.choose(what);
    s.run(300.0);
}

fn row(s: &Screen) -> String {
    let it = s.all(".shop-line#program-1, #need-program-1, #open-program-1").into_iter().next();
    it.and_then(|it| Some(s.window.ui.attr(it, "aria-label")?.text()?.into_owned())).unwrap_or_default()
}

/// While it waits the window looks every few seconds. No test waits for that: when nobody works the time until then passes at
/// once. While a command runs or an answer is to come it passes as always, or a slow computer had no time to give it.
fn soon(s: &mut Screen, what: &str, so: impl Fn(&Screen) -> bool) {
    let works = |s: &Screen| {
        let nova = &s.window.nova;
        let mut all = nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
        all.any(|it| !it.settled && !crate::terminal::rests(nova, it.id))
            || nova.desk.asks_agents(0)
            || nova.desk.check_ends().is_some()
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < end {
        if so(s) {
            return;
        }
        if works(s) {
            s.frame();
        } else {
            s.jump(crate::first::AGAIN);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let nova = &s.window.nova;
    let all = nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    let all = all.map(|it| (it.settled, crate::terminal::rests(nova, it.id), crate::terminal::said(nova, it.id)));
    panic!("never: {what}\n{}\n{:?}\n{:?}", s.text(), nova.note(), all.collect::<Vec<_>>());
}

/// The terminals that are not done with.
fn terminals(s: &Screen) -> usize {
    let is = |it: &&nova_model::Thing| matches!(it.kind, nova_model::Kind::Terminal { .. }) && !it.settled;
    s.window.nova.desk.things().filter(is).count()
}

fn changes() -> Screen {
    let mut s = agy(true);
    connected(&mut s);
    s.until("its row", |s| row(s).starts_with("Antigravity, signed in"));
    chooses(&mut s, "Change account");
    assert_eq!(s.says(".yes-title"), "Switch Antigravity account?");
    assert_eq!(s.says(".yes-line"), "The new account replaces this one, including in the Antigravity app");
    assert_eq!(did(&s).len(), 0, "nothing is signed out before the yes");
    s.press("#yes");
    s.until("the old one is out and the new one is asked for", |s| did(s) == ["logout", "login"]);
    s.until("what to do", |s| s.says(".yes-line") == "Sign in to Antigravity in your browser");
    s
}

#[test]
fn another_account_takes_the_place_of_the_only_one_in_one_popup() {
    let mut s = changes();
    assert!(s.all(".term").is_empty(), "nobody has to read a terminal");
    s.press("#yes");
    s.run(300.0);
    assert_eq!(did(&s).len(), 2, "a second press begins nothing");
    goes(&s, "in");
    soon(&mut s, "the tick", |s| s.says(".yes-done") == "Done" || s.all(".yes-all").is_empty());
    s.run(1_500.0);
    assert!(s.all(".yes-all").is_empty() && !s.all("#open-program-1").is_empty(), "one is where one was");
    s.until("signed in", |s| row(s).starts_with("Antigravity, signed in"));
    let models = |s: &Screen| {
        let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
        let it = all.iter().find(|it| it.name == "antigravity");
        it.is_some_and(|it| it.models.iter().any(|it| it.id == "new"))
    };
    s.until("the models of the new one", models);
    assert_eq!((terminals(&s), did(&s).len()), (0, 2));
}

/// All of them are asked again and again while a sign-in runs, and one that is slow holds that answer up. What it says then
/// about this one is from before, and "The sign-in didn't finish" stood there although somebody was in.
#[test]
fn who_signed_in_is_in_while_an_answer_from_before_is_still_to_come() {
    let mut s = Screen::with(|data| {
        programs(data, "antigravity", "Antigravity", true);
        // Another one stands beside it, and hangs from the sign-out on.
        for (file, hangs) in [("agents.json", false), ("out", true), ("in", true)] {
            let at = data.join(file);
            let mut all: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
            all.push(json!({"name": "slow", "label": "Slow", "version": "1.0.0", "signed_in": true, "hangs": hangs}));
            std::fs::write(at, serde_json::to_vec(&all).unwrap()).unwrap();
        }
    });
    connected(&mut s);
    s.until("its row", |s| row(s).starts_with("Antigravity, signed in"));
    chooses(&mut s, "Change account");
    s.press("#yes");
    s.until("the new one is asked for", |s| did(s) == ["logout", "login"]);
    s.until("the list says that the old one is out", |s| {
        let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
        all.iter().any(|it| it.name == "antigravity" && it.signed_in == Some(false))
            && s.window.nova.desk.asks_agents(0)
    });
    goes(&s, "in");
    s.until("they are in", |s| s.says(".yes-done") == "Done" || !s.says(".yes-title").starts_with("Switch"));
    assert_eq!(s.says(".yes-done"), "Done", "{}", s.says(".yes-title"));
}

#[test]
fn who_stops_halfway_hears_that_the_old_account_is_out_and_has_a_way_back() {
    let mut s = changes();
    s.press("#yes-no");
    s.until("what stands now", |s| s.window.nova.note() == Some("Signed out of the old account"));
    s.until("the question has gone", |s| s.all(".yes-all").is_empty());
    s.until("its sign-in runs no more", |s| terminals(s) == 0);
    s.until("the row says so", |s| row(s).starts_with("Antigravity, not signed in"));
    assert_eq!(s.window.nova.way().unwrap().0, "Sign in");
}

#[test]
fn a_change_that_did_not_work_says_so_and_why() {
    let mut s = changes();
    goes(&s, "no");
    soon(&mut s, "why", |s| s.says(".yes-title") == "Couldn't sign in to Antigravity. It was canceled");
    s.press("#yes-close");
    s.run(300.0);
    assert_eq!(terminals(&s), 0);
    s.until("the row says so", |s| row(s).starts_with("Antigravity, not signed in"));
}

/// Else the browser opens, the program says that somebody is signed in, and that is still the old one.
#[test]
fn nobody_is_asked_for_a_new_account_while_the_old_one_is_still_in() {
    let mut s = agy(true);
    std::fs::write(s.folder().join("sticks"), "").unwrap();
    connected(&mut s);
    chooses(&mut s, "Change account");
    s.press("#yes");
    soon(&mut s, "why", |s| s.says(".yes-title") == "Couldn't sign out of Antigravity");
    assert_eq!(did(&s), ["logout"]);
}

/// Its program takes its time on a slow computer. It was signed out, and "did not sign out" stood there.
#[test]
fn a_program_that_answers_slowly_has_not_failed() {
    let mut s = agy(true);
    std::fs::write(s.folder().join("slow"), "").unwrap();
    connected(&mut s);
    chooses(&mut s, "Change account");
    s.press("#yes");
    // It says `did` first. Written before it hangs, the answer below would be lost.
    let hangs = std::fs::read(s.folder().join("hangs")).unwrap();
    s.until("it signs out", |s| std::fs::read(s.folder().join("agents.json")).is_ok_and(|it| it == hangs));
    // From then on it was given eight seconds.
    s.until("its command is over", |s| {
        let nova = &s.window.nova;
        nova.desk.things().any(|it| crate::terminal::rests(nova, it.id))
    });
    for _ in 0..2 {
        s.jump(crate::first::AGAIN);
        s.run(200.0);
    }
    assert_eq!(s.says(".yes-title"), "Switch Antigravity account?", "it has not answered yet");
    std::fs::rename(s.folder().join("out"), s.folder().join("agents.json")).unwrap();
    s.until("the new one is asked for", |s| did(s) == ["logout", "login"]);
}

/// The engine answers a moment after the yes, and Cancel can be quicker.
#[test]
fn who_cancels_before_the_engine_has_answered_is_not_signed_out() {
    for what in ["Change account", "Sign out"] {
        let mut s = agy(true);
        connected(&mut s);
        chooses(&mut s, what);
        s.tap("#yes");
        let is = |s: &Screen| {
            s.window.nova.desk.agents_at(0).unwrap().iter().find(|it| it.name == "antigravity").unwrap().signed_in
        };
        assert_eq!(is(&s), None, "the engine was asked: {what}");
        s.window.nova.shut_over();
        s.run(1_000.0);
        assert_eq!((terminals(&s), did(&s).len()), (0, 0), "{what}");
        s.until("the row says that they are in", |s| row(s).starts_with("Antigravity, signed in"));
    }
}

/// The same way for the others that keep one sign-in. That of Devin asks in its terminal, so one sees that.
#[test]
fn grok_and_devin_change_their_account_in_the_same_way() {
    for (name, label) in [("grok", "Grok Build"), ("devin", "Devin")] {
        let mut s = one(name, label, true);
        connected(&mut s);
        if name == "devin" {
            s.window.nova.act(|d| d.check(0, nova_model::health::Part::Agent("devin".into())));
        }
        s.until("its row", |s| row(s).starts_with(&format!("{label}, signed in")));
        chooses(&mut s, "Change account");
        assert_eq!(s.says(".yes-title"), format!("Switch {label} account?"));
        assert_eq!(s.says(".yes-line"), "The new account replaces this one");
        s.press("#yes");
        soon(&mut s, "the new one is asked for", |s| did(s) == ["logout", "login"]);
        if name == "devin" {
            s.until("its terminal", |s| s.all(".term").len() == 1 && s.all(".yes-all").is_empty());
        } else {
            s.until("what to do", |s| s.says(".yes-line") == format!("Sign in to {label} in your browser"));
        }
        goes(&s, "in");
        soon(&mut s, "it is over", |s| terminals(s) == 0);
        connected(&mut s);
        soon(&mut s, "signed in", |s| row(s).starts_with(&format!("{label}, signed in")));
        assert_eq!(did(&s).len(), 2, "{name}");
    }
}

/// Only a talk says that nobody is in Devin, and none is opened between the two. What it said itself decides.
#[test]
fn devin_is_not_asked_for_a_new_account_when_it_says_that_it_did_not_sign_out() {
    let mut s = one("devin", "Devin", true);
    std::fs::write(s.folder().join("sticks"), "error sending request for url\n").unwrap();
    connected(&mut s);
    s.window.nova.act(|d| d.check(0, nova_model::health::Part::Agent("devin".into())));
    s.until("its row", |s| row(s).starts_with("Devin, signed in"));
    chooses(&mut s, "Change account");
    s.press("#yes");
    soon(&mut s, "why", |s| s.says(".yes-title") == "Couldn't sign out of Devin. You're offline");
    assert_eq!(did(&s), ["logout"]);
    s.press("#yes-close");
    s.until("the row says that they are in", |s| row(s).starts_with("Devin, signed in"));
}

/// "Signed in to Devin" stood there after a sign-in that was given up: that was the old account, as it was before.
#[test]
fn a_new_account_of_devin_counts_once_a_talk_has_said_it() {
    let mut s = one("devin", "Devin", true);
    connected(&mut s);
    s.window.nova.act(|d| d.check(0, nova_model::health::Part::Agent("devin".into())));
    s.until("its row", |s| row(s).starts_with("Devin, signed in"));
    chooses(&mut s, "Change account");
    s.press("#yes");
    soon(&mut s, "the new one is asked for", |s| did(s) == ["logout", "login"]);
    goes(&s, "no");
    soon(&mut s, "why", |s| s.window.nova.note() == Some("Couldn't sign in to Devin. It was canceled"));
    connected(&mut s);
    s.until("the row says so", |s| row(s).starts_with("Devin, not signed in"));
}

/// Two sign-ins waited for the same browser.
#[test]
fn sign_in_beside_a_change_that_waits_shows_the_same_terminal() {
    let mut s = changes();
    s.press("#yes-aside");
    s.until("its terminal", |s| s.all(".term").len() == 1);
    crate::first::change::asks(&mut s.window.nova, 0, "pretend", None);
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Antigravity is already switching accounts. Finish that first");
    s.press("#yes-close");
    connected(&mut s);
    s.until("its row", |s| row(s).starts_with("Antigravity, not signed in"));
    s.acts("#program-1");
    s.until("the same terminal", |s| s.all(".term").len() == 1);
    s.run(500.0);
    assert_eq!((terminals(&s), did(&s).len()), (1, 2));
    goes(&s, "in");
    soon(&mut s, "it says that it worked", |s| s.window.nova.note() == Some("Signed in to Antigravity"));
    assert_eq!(terminals(&s), 0);
}

/// The question goes with the window, and what stands there is so.
#[test]
fn a_window_that_closes_halfway_comes_back_with_nobody_signed_in_and_a_way_on() {
    let first = changes();
    let mut s = first.beside();
    drop(first);
    connected(&mut s);
    assert!(s.all(".yes-all").is_empty());
    s.until("its row", |s| row(s).starts_with("Antigravity, not signed in"));
    s.acts("#program-1");
    s.until("its terminal", |s| s.all(".term").len() == 1);
    // That of the window before still waits as well, each for the page that it opened.
    s.until("it runs", |s| did(s) == ["logout", "login", "login"]);
    goes(&s, "in");
    s.until("one has heard it", |s| !s.folder().join("go").exists());
    goes(&s, "in");
    connected(&mut s);
    soon(&mut s, "signed in", |s| row(s).starts_with("Antigravity, signed in"));
}

/// The button had another name there, and signed in on top of the old account.
#[test]
fn who_has_no_plan_changes_the_account_there_and_the_session_goes_on() {
    let mut s = agy(true);
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() == 2));
    s.press("#new-tab");
    let thing = s.window.nova.here().unwrap();
    let pick = nova_model::Pick { agent: "antigravity".into(), model: Some("old".into()), effort: None };
    s.window.nova.act(|d| d.pick(thing, pick));
    s.say("fail Your account does not have access to Pretend. Subscribe at https://example.test/upgrade.");
    s.until("the ways on", |s| s.each(".goes-on button") == ["Change account", "Choose another plan"]);
    let starts = |s: &Screen| {
        let all = std::fs::read_to_string(s.folder().join("pretend.log")).unwrap();
        all.lines().filter(|it| it.starts_with("start ")).count()
    };
    assert_eq!(starts(&s), 1);
    s.press_with(s.all(".goes-on button")[0], stencil_ui::PointerButton::Primary);
    s.run(300.0);
    assert_eq!(s.says(".yes-title"), "Switch Antigravity account?");
    s.press("#yes");
    soon(&mut s, "the new one is asked for", |s| did(s) == ["logout", "login"]);
    goes(&s, "in");
    soon(&mut s, "the session goes on", |s| starts(s) == 2);
}

/// The browser is not everywhere: over a remote desktop it gives a code.
#[test]
fn what_its_program_says_is_one_press_away_and_the_change_goes_on() {
    let mut s = changes();
    s.press("#yes-aside");
    s.until("its terminal", |s| s.all(".term").len() == 1 && s.all(".yes-all").is_empty());
    goes(&s, "in");
    soon(&mut s, "it says that it worked", |s| s.window.nova.note() == Some("Signed in to Antigravity"));
    assert_eq!((terminals(&s), did(&s).len()), (0, 2));
}

#[test]
fn an_account_at_work_is_not_taken_away() {
    let mut s = at_work().0;
    connected(&mut s);
    for what in ["Change account", "Sign out"] {
        chooses(&mut s, what);
        assert_eq!(s.says(".yes-title"), "A session is using this account. Stop it or wait until it's done");
        s.press("#yes-close");
        s.run(300.0);
    }
    assert_eq!(did(&s).len(), 0);
}

/// The window can know less than its engine, and its engine can be older than this. Then nothing is signed out.
#[test]
fn what_the_engine_does_not_take_signs_nobody_out() {
    let (mut s, thing) = at_work();
    connected(&mut s);
    let mut rests = s.window.nova.desk.thing(thing).unwrap().clone();
    (rests.mark, rests.at_it, rests.background) = (nova_model::Mark::Seen, None, None);
    rests.rev += 1_000;
    let rows = vec![nova_model::Row::Thing(rests)];
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev: 0, rows, anew: false }));
    chooses(&mut s, "Change account");
    assert_eq!(s.says(".yes-title"), "Switch Antigravity account?");
    s.press("#yes");
    s.until("why", |s| {
        s.says(".yes-title").starts_with("A session is using this account. Stop it, or wait until it's done.")
    });
    assert_eq!((terminals(&s), did(&s).len()), (0, 0));
}

fn at_work() -> (Screen, nova_model::ThingId) {
    let mut s = agy(true);
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() == 2));
    s.press("#new-tab");
    let thing = s.window.nova.here().unwrap();
    let pick = nova_model::Pick { agent: "antigravity".into(), model: Some("old".into()), effort: None };
    s.window.nova.act(|d| d.pick(thing, pick));
    s.say("say One\nhold");
    s.until("at work", |s| s.says(".answer").contains("One"));
    (s, thing)
}

#[test]
fn who_closes_the_terminal_while_it_signs_in_hears_that_it_did_not() {
    let mut s = changes();
    s.press("#yes-aside");
    s.until("its terminal", |s| s.all(".term").len() == 1);
    let front = s.window.nova.desk.front().thing().unwrap();
    s.window.nova.act(|d| d.settle(front, true));
    soon(&mut s, "why", |s| {
        s.window.nova.note() == Some("Couldn't sign in to Antigravity. The sign-in wasn't completed")
    });
    assert_eq!((terminals(&s), did(&s).len()), (0, 2));
}

#[test]
fn two_quick_presses_bring_one_question() {
    let mut s = agy(true);
    connected(&mut s);
    for _ in 0..2 {
        crate::first::change::asks(&mut s.window.nova, 0, "antigravity", None);
    }
    s.run(300.0);
    s.press("#yes-no");
    s.run(400.0);
    assert!(s.all(".yes-all").is_empty(), "no second one stood behind it");
    assert_eq!(did(&s).len(), 0);
}

/// Beside a session of another computer the command would have run there.
#[test]
fn what_signs_in_runs_at_this_computer_also_beside_a_session_of_another_one() {
    use nova_model::{Down, Host, HostId, Kind, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = agy(true);
    connected(&mut s);
    let (space, far) = (WorkspaceId::new(), ThingId::new());
    s.window.nova.act(|d| {
        d.link("other");
        let (name, system) = ("Desktop".into(), "windows".into());
        let host = Host { id: HostId::new(), name, system, laptop: false, made: None, version: "1".into() };
        let protocol = nova_model::PROTOCOL;
        d.hear("other", Down::Welcome { protocol, host, start: StartId::new(), nova: ThingId::new() });
        let now = d.now();
        let its = Workspace::new(space, "Shop".into(), Some("C:/shop".into()), now);
        let thing = Thing::new(far, space, Kind::Thread { pick: None }, "Cart".into(), now);
        d.hear("other", Down::Rows { rev: 1, rows: vec![Row::Workspace(its), Row::Thing(thing)], anew: true });
        d.go(nova_desk::View::Thing(far));
    });
    s.run(300.0);
    let there = s.window.nova.desk.host_for(far);
    assert_ne!(there, 0, "it is on the other one");
    crate::first::change::asks(&mut s.window.nova, there, "antigravity", None);
    crate::first::change::signs_out(&mut s.window.nova, there, "antigravity", "agy logout");
    assert!(crate::terminal::tests::first(&s).is_empty(), "nothing of another computer is typed here");
    for beside in [false, true] {
        let it = match beside {
            false => crate::terminal::under(&mut s.window.nova, "true".into(), "Hidden"),
            true => crate::terminal::beside(&mut s.window.nova, "true".into(), None),
        };
        assert_eq!(s.window.nova.desk.host_for(it), 0, "beside: {beside}");
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(far)));
    }
}

/// The terminal stayed for good, and the row said "signed in".
#[test]
fn who_signs_out_sees_it_and_the_terminal_goes() {
    let mut s = agy(true);
    connected(&mut s);
    chooses(&mut s, "Sign out");
    let here = s.window.nova.desk.computers()[0].name.to_owned();
    assert_eq!(s.says(".yes-title"), format!("Sign out of Antigravity on {here}?"));
    assert_eq!(s.says(".yes-line"), "This also signs you out of the Antigravity app");
    assert_eq!(did(&s).len(), 0, "it reaches further than Nova, so it is asked once");
    s.press("#yes");
    s.until("it runs", |s| did(s) == ["logout"]);
    soon(&mut s, "its terminal has gone", |s| terminals(s) == 0);
    connected(&mut s);
    s.until("the row says so", |s| row(s).starts_with("Antigravity, not signed in"));
}

/// "Not signed in" stood there, and its terminal with the reason was gone. Who hands the computer on relies on that word.
#[test]
fn a_sign_out_that_failed_says_so_and_keeps_its_terminal() {
    for (says, note) in [
        ("error sending request for url\n", "Couldn't sign out of Devin. You're offline"),
        ("Error: the vault said no\n", "Couldn't sign out of Devin"),
        // Silence is no proof.
        ("", "Couldn't sign out of Devin"),
    ] {
        let mut s = one("devin", "Devin", true);
        std::fs::write(s.folder().join("sticks"), says).unwrap();
        connected(&mut s);
        s.window.nova.act(|d| d.check(0, nova_model::health::Part::Agent("devin".into())));
        s.until("its row", |s| row(s).starts_with("Devin, signed in"));
        chooses(&mut s, "Sign out");
        s.until("it runs", |s| did(s) == ["logout"]);
        s.window.nova.act(|d| _ = d.new_tab(nova_desk::Strip::Agent));
        soon(&mut s, "why", |s| s.window.nova.note() == Some(note));
        assert_eq!(terminals(&s), 1, "what it said is there to be read");
        connected(&mut s);
        s.until("the row says that they are in", |s| row(s).starts_with("Devin, signed in"));
    }
}

/// The command says nothing in either case. Only a talk tells them apart, and one that says nothing proves nothing.
#[test]
fn a_sign_out_without_a_word_counts_once_a_talk_has_said_it() {
    for knows in [true, false] {
        let mut s = one("devin", "Devin", true);
        std::fs::write(s.folder().join("asks"), "").unwrap();
        connected(&mut s);
        s.window.nova.act(|d| d.check(0, nova_model::health::Part::Agent("devin".into())));
        s.until("its row", |s| row(s).starts_with("Devin, signed in"));
        chooses(&mut s, "Sign out");
        s.until("it runs", |s| did(s) == ["logout"]);
        if !knows {
            std::fs::write(s.folder().join("sticks"), "").unwrap();
            let all = std::fs::read(s.folder().join("agents.json")).unwrap();
            let mut all: serde_json::Value = serde_json::from_slice(&all).unwrap();
            (all[0]["talks"], all[0]["signed_in"]) = (json!(false), json!(null));
            std::fs::write(s.folder().join("none"), all.to_string()).unwrap();
            std::fs::rename(s.folder().join("none"), s.folder().join("agents.json")).unwrap();
        }
        let opens = |s: &Screen| {
            let all = std::fs::read_to_string(s.folder().join("pretend.log")).unwrap_or_default();
            all.lines().filter(|it| *it == "opens devin").count()
        };
        let before = opens(&s);
        std::fs::remove_file(s.folder().join("asks")).unwrap();
        if knows {
            soon(&mut s, "its terminal has gone", |s| terminals(s) == 0);
            assert_eq!(opens(&s), before + 1, "a talk has said it");
            assert_eq!(s.window.nova.note(), None);
            connected(&mut s);
            s.until("the row says so", |s| row(s).starts_with("Devin, not signed in"));
        } else {
            soon(&mut s, "so", |s| s.window.nova.note() == Some("Couldn't confirm that Devin signed out"));
            assert_eq!(terminals(&s), 1);
        }
    }
}

/// It can hang or ask something, and only a sign that turned said so.
#[test]
fn what_it_says_while_it_signs_out_is_one_press_away() {
    let mut s = agy(true);
    std::fs::write(s.folder().join("asks"), "").unwrap();
    connected(&mut s);
    s.until("its row", |s| row(s).starts_with("Antigravity, signed in"));
    chooses(&mut s, "Change account");
    s.press("#yes");
    s.until("what it does", |s| s.says(".yes-line") == "Signing out of Antigravity");
    s.press("#yes-aside");
    s.until("its terminal", |s| s.all(".term").len() == 1 && s.all(".yes-all").is_empty());
    std::fs::remove_file(s.folder().join("asks")).unwrap();
    soon(&mut s, "the new one is asked for", |s| did(s) == ["logout", "login"]);
}

/// Two terminals waited for the same browser.
#[test]
fn a_second_press_on_sign_in_shows_the_first() {
    let mut s = agy(false);
    for _ in 0..2 {
        connected(&mut s);
        s.until("its row", |s| row(s).starts_with("Antigravity, not signed in"));
        s.acts("#program-1");
        s.until("its terminal", |s| s.all(".term").len() == 1);
        s.until("it runs", |s| !did(s).is_empty());
        s.run(500.0);
    }
    assert_eq!((terminals(&s), did(&s).len()), (1, 1));
    s.key(Key::Escape, Modifiers::default());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_change() {
    let looks = |s: &mut Screen, name: &str| {
        for ground in ["night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", ground));
            s.shots(&format!("change-{name}-{ground}"), &[(1440.0, 900.0), (860.0, 700.0)], 300.0);
        }
    };
    let mut s = agy(true);
    connected(&mut s);
    s.until("its row", |s| row(s).starts_with("Antigravity, signed in"));
    chooses(&mut s, "Change account");
    looks(&mut s, "1-asks");
    let mut s = changes();
    looks(&mut s, "2-signs-in");
    goes(&s, "no");
    soon(&mut s, "why", |s| s.says(".yes-title").starts_with("Couldn't sign in to Antigravity"));
    looks(&mut s, "5-went-wrong");
    let mut s = changes();
    goes(&s, "in");
    soon(&mut s, "the tick", |s| s.says(".yes-done") == "Done");
    // It goes by itself, and every picture takes a part of that time.
    s.shots("change-4-done-night", &[(1440.0, 900.0)], 200.0);
    let mut s = changes();
    s.press("#yes-aside");
    s.until("its terminal", |s| s.all(".term").len() == 1 && s.all(".yes-all").is_empty());
    looks(&mut s, "3-what-it-says");
    let mut s = agy(true);
    connected(&mut s);
    chooses(&mut s, "Sign out");
    looks(&mut s, "6-signs-out");
}
