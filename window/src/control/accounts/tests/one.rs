//! A program that can have one sign-in only: another one takes its place. In the window with a real engine and a real shell, and
//! a script in the place of the program of the maker.

use serde_json::json;
use stencil_ui::{Key, Modifiers};

use crate::control::tests::connected;
use crate::tests::Screen;

/// What the script does: `logout` signs out, unless there is a file `sticks`. `login` waits for a file `go` and signs in when
/// it says so, or says that it was stopped. Each says so in a file `did`.
const DOES: &str = r#"cd "$1"; echo "$2" >> did
is() { cp "$1" agents.new; mv agents.new agents.json; }
if [ "$2" = logout ]; then [ -e sticks ] || is out; exit 0; fi
until [ -e go ]; do sleep 0.1; done
if grep -q in go; then rm go; is in; else rm go; echo "Login canceled"; fi
"#;

fn agy(signed_in: bool) -> Screen {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    Screen::with(|data| {
        let at = data.display().to_string().replace('\\', "/");
        std::fs::write(data.join("agy.sh"), DOES).unwrap();
        for (file, is, model) in [("in", true, "new"), ("out", false, "old"), ("agents.json", signed_in, "old")] {
            let all = json!([{"name": "antigravity", "label": "Antigravity", "version": "1.6.5", "signed_in": is,
                "says_who": false, "accounts": false, "models": [model], "sign_in": format!("sh '{at}/agy.sh' '{at}' login")}]);
            std::fs::write(data.join(file), all.to_string()).unwrap();
        }
    })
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
    if s.all("#program-1 [data-does=\"more\"]").is_empty() {
        s.press("#program-1 .entry");
    }
    s.press("#program-1 [data-does=\"more\"]");
    s.choose(what);
    s.run(300.0);
}

fn row(s: &Screen) -> String {
    s.window.ui.attr(s.one("#program-1"), "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

/// While it waits the window looks every few seconds. No test waits for that.
fn soon(s: &mut Screen, what: &str, so: impl Fn(&Screen) -> bool) {
    for _ in 0..200 {
        if so(s) {
            return;
        }
        s.jump(crate::first::AGAIN);
        s.run(100.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("never: {what}\n{}\n{:?}", s.text(), s.window.nova.note());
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
    assert_eq!(s.says(".yes-title"), "Change the account of Antigravity?");
    assert_eq!(s.says(".yes-line"), "The new one takes the place of this one");
    assert_eq!(did(&s).len(), 0, "nothing is signed out before the yes");
    s.press("#yes");
    s.until("the old one is out and the new one is asked for", |s| did(s) == ["logout", "login"]);
    s.until("what to do", |s| s.says(".yes-line") == "Sign in in your browser");
    s
}

#[test]
fn another_account_takes_the_place_of_the_only_one_in_one_popup() {
    let mut s = changes();
    assert!(s.all(".term").is_empty(), "nobody has to read a terminal");
    s.shots("account-changes", &[(1440.0, 900.0), (860.0, 700.0)], 300.0);
    s.press("#yes");
    s.run(300.0);
    assert_eq!(did(&s).len(), 2, "a second press begins nothing");
    goes(&s, "in");
    soon(&mut s, "the tick", |s| s.says(".yes-done") == "Done" || s.all(".yes-all").is_empty());
    s.run(1_500.0);
    assert!(s.all(".yes-all").is_empty() && !s.all("#list-connected").is_empty(), "one is where one was");
    s.until("signed in", |s| row(s).starts_with("Antigravity, signed in"));
    let models = |s: &Screen| {
        let all = s.window.nova.desk.agents_at(0).unwrap_or_default();
        let it = all.iter().find(|it| it.name == "antigravity");
        it.is_some_and(|it| it.models.iter().any(|it| it.id == "new"))
    };
    s.until("the models of the new one", models);
    assert_eq!((terminals(&s), did(&s).len()), (0, 2));
}

#[test]
fn who_stops_halfway_hears_that_the_old_account_is_out_and_has_a_way_back() {
    let mut s = changes();
    s.press("#yes-no");
    s.until("what stands now", |s| s.window.nova.note() == Some("The old account is signed out"));
    assert!(s.all(".yes-all").is_empty());
    s.until("its sign-in runs no more", |s| terminals(s) == 0);
    s.until("the row says so", |s| row(s).starts_with("Antigravity, not signed in"));
    assert_eq!(s.window.nova.way().unwrap().0, "Sign in");
}

#[test]
fn a_change_that_did_not_work_says_so_and_why() {
    let mut s = changes();
    goes(&s, "no");
    soon(&mut s, "why", |s| s.says(".yes-title") == "Antigravity did not sign in. It was stopped");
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
    soon(&mut s, "why", |s| s.says(".yes-title") == "Antigravity did not sign out");
    assert_eq!(did(&s), ["logout"]);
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
    let mut s = agy(true);
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() == 2));
    s.press("#new-tab");
    let thing = s.window.nova.here().unwrap();
    let pick = nova_model::Pick { agent: "antigravity".into(), model: Some("old".into()), effort: None };
    s.window.nova.act(|d| d.pick(thing, pick));
    s.say("say One\nhold");
    s.until("at work", |s| s.says(".answer").contains("One"));
    connected(&mut s);
    for what in ["Change account", "Sign out"] {
        chooses(&mut s, what);
        assert_eq!(s.says(".yes-title"), "A session works with this account. Stop it, or wait until it is done");
        s.press("#yes-close");
        s.run(300.0);
    }
    assert_eq!(did(&s).len(), 0);
}

/// The terminal stayed for good, and the row said "signed in".
#[test]
fn who_signs_out_sees_it_and_the_terminal_goes() {
    let mut s = agy(true);
    connected(&mut s);
    chooses(&mut s, "Sign out");
    s.until("it runs", |s| did(s) == ["logout"]);
    soon(&mut s, "its terminal has gone", |s| terminals(s) == 0);
    connected(&mut s);
    s.until("the row says so", |s| row(s).starts_with("Antigravity, not signed in"));
}

/// Two terminals waited for the same browser.
#[test]
fn a_second_press_on_sign_in_shows_the_first() {
    let mut s = agy(false);
    for _ in 0..2 {
        connected(&mut s);
        s.until("its row", |s| row(s).starts_with("Antigravity, not signed in"));
        s.press("#program-1 [data-does=\"does\"]");
        s.until("its terminal", |s| s.all(".term").len() == 1);
        s.until("it runs", |s| !did(s).is_empty());
        s.run(500.0);
    }
    assert_eq!((terminals(&s), did(&s).len()), (1, 1));
    s.key(Key::Escape, Modifiers::default());
}
