//! A new computer beside another one of the person: one press for each sign-in that is missing here, all of them one after the
//! other, and the card with that on its first page. The programs are made up, and so is the browser: a file with the name of
//! the agent stands for the yes that the person says there.

use std::path::{Path, PathBuf};

use iroh::address_lookup::memory::MemoryLookup;
use serde_json::json;
use stencil_ui::{Key, Modifiers};

use crate::control::orchard::{Orchard, allow};
use crate::control::places_tests::{HERE, SIGN_IN, THERE, agents, joins, no, under};
use crate::control::roster_tests::with_agents;
use crate::control::tests::{connected, zero::wants_a_key};
use crate::devices::tests::screen_with;
use crate::terminal::tests::{SH, SHELL};
use crate::tests::Screen;

const ALL: &str = "#sign-in-all";
const SKIP: &str = "#round-skip";
const STOP: &str = "#round-stop";
const ROUND: &str = "#round";

/// What a program of a maker does here: `out` nobody is in, `in` somebody is, `none` it is not here.
#[derive(Clone, Copy, PartialEq)]
pub enum Is {
    None,
    Out,
}

/// The agents of the new computer, and the commands that change how they are.
pub struct Makers {
    at: PathBuf,
}

impl Makers {
    /// In the data folder of its engine, whose list of agents these commands write.
    pub fn new(data: &Path, all: &[(&str, &str, Is)]) -> Self {
        SHELL.set(SH);
        let at = data.join("makers");
        std::fs::create_dir(&at).unwrap();
        let file = |name: &str| at.join(name).display().to_string();
        for (name, label, is) in all {
            let one = |version: Option<&str>, signed_in: Option<bool>| {
                json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "says_who": true,
                    "sign_in": format!("sh '{}' {name}", file("signs"))})
                .to_string()
            };
            let (none, out) = (one(None, None), one(Some("1"), Some(false)));
            std::fs::write(at.join(format!("{name}.is")), if *is == Is::None { &none } else { &out }).unwrap();
            std::fs::write(at.join(format!("{name}.out")), out).unwrap();
            std::fs::write(at.join(format!("{name}.in")), one(Some("1"), Some(true))).unwrap();
        }
        let joins = format!(
            "cd '{}'; (printf '['; cat {} | sed 's/}}{{/}},{{/g'; printf ']') > all.new; mv all.new ../agents.json",
            at.display(),
            all.iter().map(|it| format!("{}.is", it.0)).collect::<Vec<_>>().join(" ")
        );
        let signs = format!(
            "cd '{}'; touch \"$1.began\"\nwhile [ ! -e \"$1.yes\" ] && [ ! -e \"$1.no\" ]; do sleep 0.05; done\n\
             if [ -e \"$1.no\" ]; then echo 'Login cancelled.'; exit 1; fi\ncp \"$1.in\" \"$1.is\"; {joins}\n",
            at.display()
        );
        std::fs::write(at.join("signs"), signs).unwrap();
        // The line that brings the program of GitHub signs in to it, too.
        std::fs::write(at.join("gh.new"), json!({"does": "well", "data": {}}).to_string()).unwrap();
        let github = "if [ \"$1\" = github ]; then [ ! -e gh.asks ] || { printf 'Open github.com now?'; read it; touch gh.heard; }; mv gh.new ../gh.json; exit; fi; ";
        let brings = format!("cd '{}'; touch \"$1.came\"; {github}cp \"$1.out\" \"$1.is\"; {joins}\n", at.display());
        std::fs::write(at.join("brings"), brings).unwrap();
        nova_desk::known::pretend(&format!("sh '{}' {{agent}}", file("brings")));
        let it = Self { at };
        assert!(std::process::Command::new(SH).arg("-c").arg(joins).status().unwrap().success());
        it
    }

    /// The person says yes in the browser.
    pub fn yes(&self, agent: &str) {
        std::fs::write(self.at.join(format!("{agent}.yes")), "").unwrap();
    }

    fn no(&self, agent: &str) {
        std::fs::write(self.at.join(format!("{agent}.no")), "").unwrap();
    }

    pub fn has(&self, what: &str) -> bool {
        self.at.join(what).exists()
    }
}

/// Until that is so. The clock of the window goes on meanwhile, as it does while somebody is in their browser.
pub fn waits(s: &mut Screen, what: &str, is: impl Fn(&Screen) -> bool) {
    waits_by(s, 100.0, what, is);
}

/// The same, and the clock goes on by so much each time.
fn waits_by(s: &mut Screen, ms: f64, what: &str, is: impl Fn(&Screen) -> bool) {
    for _ in 0..1200 {
        if is(s) {
            return;
        }
        s.jump(ms / 1000.0);
        s.run(ms.min(32.0));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("{what} did not come: {}", s.text());
}

/// The Desk where all of `there` are signed in, and beside it the new Laptop, with its list in front.
fn two(there: &[(&str, &str)], here: &[(&str, &str, Is)], site: Option<&Orchard>) -> (Screen, Screen, Makers) {
    two_with(there, here, site, |_| ())
}

/// The same, and this is so at the Desk before they are paired.
pub fn two_with(
    there: &[(&str, &str)],
    here: &[(&str, &str, Is)],
    site: Option<&Orchard>,
    before: impl FnOnce(&mut Screen),
) -> (Screen, Screen, Makers) {
    let book = MemoryLookup::new();
    let there: Vec<_> = there.iter().map(|it| (it.0, it.1, Some(true))).collect();
    let mut a = screen_with("Desk", &book, |data| {
        let github = there.iter().any(|it| it.0 == "github");
        if github {
            std::fs::write(data.join("gh.json"), json!({"does": "well", "data": {}}).to_string()).unwrap();
        }
        agents(data, &there[usize::from(github)..]);
    });
    before(&mut a);
    let mut makers = None;
    let mut b = screen_with("Laptop", &book, |data| makers = Some(Makers::new(data, here)));
    connected(&mut b);
    if let Some(site) = site {
        // The person closed the page of this one before, so it still wants a sign-in.
        b.every();
        b.press("#connect");
        b.types(&site.link());
        b.key(Key::Enter, Modifiers::default());
        b.until("its page", |s| !s.window.nova.went.is_empty());
        let id = b.window.nova.desk.servers()[0].id;
        b.acts(&format!("#server-{id}"));
        // A quick engine has its line in the list still, and then it is opened for that.
        b.home();
        b.until("it is not signed in", |s| s.says(&format!("#need-server-{id}")).contains("Sign in"));
    }
    joins(&mut b, &mut a);
    no(&mut b);
    b.until("what works here", |s| !under(s, HERE).is_empty());
    b.until("what is missing", |s| !under(s, SIGN_IN).is_empty() || !under(s, THERE).is_empty());
    b.run(600.0);
    (a, b, makers.unwrap())
}

fn presses(s: &mut Screen, what: &str) {
    s.window.ui.scroll_into_view(s.one(what), stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press(what);
    s.run(64.0);
}

/// To the page that was there before, where the card is closed.
fn goes_elsewhere(s: &mut Screen) {
    let first = s.all(".tabs .tab")[0];
    s.press_with(first, stencil_ui::PointerButton::Primary);
    s.run(32.0);
    s.press("#whole-close");
}

/// An agent that needs nobody stands on the page for agents.
fn row(s: &mut Screen, label: &str) -> String {
    if !s.each(".shop .shop-need b").iter().any(|it| it.starts_with(label)) {
        crate::control::roster_tests::page(s);
    }
    let all = s.all(".shop .shop-line, .shop .shop-need");
    let it = all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(label));
    let it = it.unwrap_or_else(|| panic!("no row of {label}: {}", s.says(".shop")));
    let id = s.window.ui.attr(it, "id").unwrap().text().unwrap().into_owned();
    id.trim_start_matches("need-").to_owned()
}

fn terminals(s: &Screen) -> usize {
    let is = |it: &&nova_model::Thing| matches!(it.kind, nova_model::Kind::Terminal { .. }) && !it.settled;
    s.window.nova.desk.things().filter(is).count()
}

/// The press is the only one. The list stays in front, the row says how far that is, and it goes up under the pointer.
#[test]
fn one_press_signs_in_behind_the_list_and_the_row_goes_up_by_itself() {
    let six = [
        ("claude", "Claude Code"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
        ("grok", "Grok Build"),
        ("copilot", "GitHub Copilot"),
    ];
    for (name, label) in six {
        // Whether the Desk has it or nobody does.
        for there in [&[(name, label)][..], &[]] {
            let (mut a, mut b, makers) = two(there, &[(name, label, Is::Out)], None);
            let id = row(&mut b, label);
            b.acts(&format!("#{id}"));
            b.run(64.0);
            b.home();
            waits(&mut b, "its program", |_| makers.has(&format!("{name}.began")));
            b.run(300.0);
            assert!(!b.all(".shop").is_empty() && b.all(".term").is_empty(), "{name}: the list stays in front");
            let says = b.says(&format!("#need-{id}")) + &b.told(&format!("#{id}"));
            assert!(says.contains("Sign in using your browser") && says.contains("Show"), "{name}: {says}");
            assert!(b.all(ROUND).is_empty(), "one alone needs no line of its own");

            makers.yes(name);
            waits_by(&mut b, 16.0, "it is up", |s| under(s, HERE).contains(&label.to_owned()));
            // It goes to the others, and their line says so in green.
            b.run(300.0);
            assert_eq!(under(&b, SIGN_IN).len() + under(&b, THERE).len(), 0, "{name}: {}", b.says(".shop"));
            assert_eq!(b.says("#to-agents .good"), format!("{label} connected"), "{name}");
            waits(&mut b, "its terminal goes", |s| terminals(s) == 0);
            assert!(!b.all(".shop").is_empty(), "{name}: and one still looks at the list");
            a.run(16.0);
        }
    }
}

/// Devin asks in its terminal, so one sees that. After it one is back at the list.
#[test]
fn one_that_asks_in_its_terminal_shows_it_and_leads_back() {
    let (mut a, mut b, makers) = two(&[], &[("devin", "Devin", Is::Out)], None);
    let id = row(&mut b, "Devin");
    b.acts(&format!("#{id}"));
    b.run(64.0);
    b.until("its terminal", |s| !s.all(".term").is_empty() && s.all(".shop").is_empty());
    makers.yes("devin");
    waits(&mut b, "the list again", |s| !s.all(".shop").is_empty() && under(s, HERE).contains(&"Devin".to_owned()));
    waits(&mut b, "its terminal goes", |s| terminals(s) == 0);
    a.run(16.0);
}

/// What the other computer uses and this one does not even have comes first, and then its sign-in. That is said before.
#[test]
fn one_that_is_not_here_comes_first_and_is_signed_in_to_with_the_same_press() {
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &[("codex", "Codex", Is::None)], None);
    let codex = b.act_says("#program-1");
    assert_eq!(codex, "Install here", "that it is installed first is on the button");
    b.home();
    let id = row(&mut b, "Codex");
    b.acts(&format!("#{id}"));
    b.run(64.0);
    b.home();
    waits(&mut b, "its program", |_| makers.has("codex.came"));
    waits(&mut b, "its sign-in", |_| makers.has("codex.began"));
    makers.yes("codex");
    waits(&mut b, "it is up", |s| under(s, HERE).contains(&"Codex".to_owned()));
    assert_eq!(under(&b, HERE).len(), 2, "{}", b.says(".shop"));
    a.run(16.0);
}

/// One after the other, each when the one before it is done. Nobody presses anything between.
#[test]
fn all_are_signed_in_to_one_after_the_other_with_one_press() {
    let site = Orchard::open();
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &here, Some(&site));
    assert_eq!((under(&b, HERE).len(), under(&b, SIGN_IN).len()), (1, 2), "{}", b.says(".shop"));
    assert!(b.says(".shop-needs").contains("Also Codex, on this computer"), "{}", b.says(".shop-needs"));
    let went = b.window.nova.went.len();
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    b.run(2000.0);
    assert!(!makers.has("grok.began") && b.window.nova.went.len() == went, "one at a time");
    assert!(b.all(ALL).is_empty());
    let says = b.says(ROUND);
    assert!(says.contains("Sign in to Codex in your browser") && says.contains("1 of 3"), "{says}");

    makers.yes("codex");
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    assert!(under(&b, HERE).contains(&"Codex".to_owned()), "it was up before the next began");
    assert!(b.says(ROUND).contains("2 of 3"), "{}", b.says(ROUND));
    makers.yes("grok");
    waits(&mut b, "the service", |s| s.window.nova.went.len() > went);
    assert!(b.says(ROUND).contains("3 of 3"), "{}", b.says(ROUND));
    allow(&b.window.nova.went[went]);
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty() && under(s, HERE).len() == 4);
    assert!(b.all(".shop-needs").is_empty(), "nothing needs the person: {}", b.says(".shop"));
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    a.run(16.0);
}

/// GitHub has a program of its own, which comes first and signs in.
#[test]
fn github_is_one_of_them() {
    let (mut a, mut b, makers) = two(&[("github", "GitHub")], &[("grok", "Grok Build", Is::Out)], None);
    b.until("GitHub of the Desk", |s| s.says(".shop-needs").contains("GitHub is installed first"));
    assert_eq!(b.all(ALL).len(), 1);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty() && under(s, HERE).contains(&"GitHub".to_owned()));
    assert!(makers.has("github.came") && b.all(".shop-needs").is_empty(), "{}", b.says(".shop"));
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    a.run(16.0);
}

/// Somebody types in the terminal of a sign-in, so it goes on in another one. It is still the same sign-in.
#[test]
fn a_sign_in_whose_terminal_somebody_took_goes_on_in_another_one() {
    let (mut a, mut b, makers) = two(&[], &[("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)], None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    let is = |it: &&nova_model::Thing| matches!(it.kind, nova_model::Kind::Terminal { .. }) && !it.settled;
    let from = b.window.nova.desk.things().find(is).unwrap().id;
    let to = crate::terminal::under(&mut b.window.nova, "sleep 30".into(), "Codex");
    super::moves(&mut b.window.nova, from, to);
    b.window.nova.act(|d| d.under_all(|d| d.settle(from, true)));
    b.run(3000.0);
    assert!(b.says(ROUND).contains("1 of 2") && !makers.has("grok.began"), "{}", b.text());
    makers.yes("codex");
    b.press(SKIP);
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    // What was said over another page goes first.
    b.run(600.0);
    b.press(STOP);
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    a.run(16.0);
}

#[test]
fn one_is_skipped_and_the_rest_goes_on_and_with_stop_what_was_done_stays_done() {
    let here = [("claude", "Claude Code", Is::Out), ("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("claude.began"));
    presses(&mut b, SKIP);
    waits(&mut b, "the second one", |_| makers.has("codex.began"));
    assert_eq!(terminals(&b), 1, "the first one waits for nobody any more");
    makers.yes("codex");
    waits(&mut b, "the third one", |_| makers.has("grok.began"));
    presses(&mut b, STOP);
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    b.run(3000.0);
    assert!(b.all(ROUND).is_empty() && !makers.has("grok.yes"), "{}", b.text());
    assert_eq!(under(&b, HERE), ["Pretend", "Codex"], "{}", b.says(".shop"));
    assert_eq!(under(&b, SIGN_IN), ["Claude Code", "Grok Build"]);
    assert!(b.window.nova.note().is_none(), "who skips knows that: {:?}", b.window.nova.note());
    // Late words of a browser that was left open change nothing by themselves.
    assert!(!b.all(ALL).is_empty());
    a.run(16.0);
}

/// One that says no ends nothing for the others, and at the end one hears which it was and why.
#[test]
fn one_that_did_not_come_about_is_said_at_the_end_and_does_not_hold_up_the_others() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    makers.no("codex");
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty() && s.window.nova.notes.iter().any(|it| it.contains("Codex")));
    assert_eq!(b.window.nova.notes.last().unwrap(), "Couldn't sign in to Codex. It was canceled");
    assert_eq!(under(&b, SIGN_IN), ["Codex"]);
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    a.run(16.0);
}

/// Whoever closes the page of a service has skipped it. Nothing has to be said of that.
#[test]
fn a_service_whose_page_is_closed_is_skipped() {
    let site = Orchard::open();
    let (mut a, mut b, makers) = two(&[], &[("codex", "Codex", Is::Out)], Some(&site));
    let went = b.window.nova.went.len();
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    makers.yes("codex");
    waits(&mut b, "the service", |s| s.window.nova.went.len() > went);
    let id = b.window.nova.desk.servers()[0].id;
    let said = b.window.nova.notes.len();
    b.acts(&format!("#server-{id}"));
    b.run(64.0);
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty());
    assert_eq!((under(&b, SIGN_IN).len(), b.window.nova.notes.len()), (1, said), "{:?}", b.window.nova.notes);
    a.run(16.0);
}

/// The way to skip and to stop is there wherever one is: the list was closed meanwhile.
#[test]
fn whoever_goes_somewhere_else_still_has_skip_and_stop() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    goes_elsewhere(&mut b);
    b.run(400.0);
    assert_eq!(b.all(ROUND).len(), 1, "{}", b.text());
    let (line, foot) = (b.rect(b.one(ROUND)), b.rect(b.one(".foot")));
    assert!(line[1] + line[3] > foot[1] - 80.0 && line[3] < 60.0, "low, and in one line: {line:?} over {foot:?}");
    b.press(SKIP);
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    b.press(STOP);
    waits(&mut b, "no terminal is left", |s| terminals(s) == 0);
    b.run(1000.0);
    assert!(b.all(ROUND).is_empty());
    a.run(16.0);
}

/// Nobody pressed for what it asks after its first press. The keyboard stands on no answer, also beside a field, so an Enter that was
/// meant for something else is no yes and no no, and while somebody writes nothing comes up. It took the keyboard in the middle of a word.
#[test]
fn what_it_asks_by_itself_waits_while_somebody_writes_and_is_no_yes_by_accident() {
    let (mut a, mut b, makers) = two(&[], &[("codex", "Codex", Is::Out)], None);
    b.every();
    b.press("#connect");
    b.types(&wants_a_key());
    b.key(Key::Enter, Modifiers::default());
    b.until("what it needs", |s| s.says(".shop").contains("Add an API key"));
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    goes_elsewhere(&mut b);
    b.window.nova.focus_box();
    b.run(64.0);
    makers.yes("codex");
    waits(&mut b, "it is done", |s| s.says(ROUND).contains("Codex is connected"));
    for _ in 0..8 {
        b.types("word ");
        b.run(1_000.0);
        assert!(b.all("#yes-field").is_empty(), "somebody writes");
    }
    waits(&mut b, "its question", |s| !s.all("#yes-field").is_empty());
    b.run(300.0);
    b.key(Key::Enter, Modifiers::default());
    b.run(600.0);
    assert_eq!(b.all("#yes-field").len(), 1, "it still waits for its answer");
    b.press("#yes-no");
    b.run(600.0);
    assert!(b.all("#yes-field").is_empty());
    let here = b.window.nova.here().unwrap();
    assert_eq!(b.window.nova.desk.paper(here).text, "word ".repeat(8));
    a.run(16.0);
}

/// One that asks in its terminal takes nobody away from where they went meanwhile. The line leads there.
#[test]
fn one_that_asks_in_its_terminal_stays_behind_for_who_went_somewhere_else() {
    let here = [("codex", "Codex", Is::Out), ("devin", "Devin", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    goes_elsewhere(&mut b);
    b.run(400.0);
    makers.yes("codex");
    waits(&mut b, "the second one", |_| makers.has("devin.began"));
    b.run(600.0);
    assert!(b.all(".term").is_empty(), "{}", b.text());
    assert!(b.says(ROUND).contains("Sign in to Devin in its terminal"), "{}", b.says(ROUND));
    b.press("#round-shows");
    b.until("its terminal", |s| !s.all(".term").is_empty());
    makers.yes("devin");
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty() && terminals(s) == 0);
    a.run(16.0);
}

/// The page of a service comes when the service has answered, which is a while after it began. Who writes again by then goes on
/// writing, and when it comes no key goes to it before one pressed there.
#[test]
fn the_page_of_a_service_waits_while_somebody_writes_and_does_not_take_the_keyboard() {
    let site = Orchard::open();
    let (mut a, mut b, makers) = two(&[], &[("codex", "Codex", Is::Out)], Some(&site));
    crate::pages::allow::pretends(&mut b.window.nova);
    let id = b.window.nova.desk.servers()[0].id;
    let page = nova_desk::View::Allow(id);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    goes_elsewhere(&mut b);
    b.window.nova.focus_box();
    b.run(400.0);
    let talk = b.window.nova.here().unwrap();
    site.holds(true);
    makers.yes("codex");
    waits(&mut b, "the service", |s| s.says(ROUND).contains("Sign in to") && !s.says(ROUND).contains("Codex"));
    assert_ne!(b.window.nova.desk.front(), page, "it has not answered yet");
    for n in 0..20 {
        b.types("word ");
        site.holds(n == 0);
        b.run(200.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_ne!(b.window.nova.desk.front(), page, "somebody writes");
    }
    assert_eq!(b.window.nova.desk.paper(talk).text, "word ".repeat(20));
    waits(&mut b, "its page", |s| s.window.nova.desk.front() == page);
    b.run(400.0);
    assert!(!crate::pages::allow::has_keys(&b.window.nova), "an Enter would be for that page");
    b.press(".page-lies");
    b.run(100.0);
    assert!(crate::pages::allow::has_keys(&b.window.nova), "one press and one types in it");
    a.run(16.0);
}

/// A program that asks in its terminal asks there with Enter for yes. The person pressed for the first one only.
#[test]
fn a_terminal_that_comes_by_itself_does_not_take_the_keyboard() {
    let here = [("codex", "Codex", Is::Out), ("devin", "Devin", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    makers.yes("codex");
    waits(&mut b, "the second one", |s| makers.has("devin.began") && !s.all(".term").is_empty());
    b.run(600.0);
    let typed = |s: &Screen| s.window.ui.focused().is_some_and(|it| s.window.ui.closest(it, ".term").is_some());
    assert!(!typed(&b), "an Enter would be a yes in there");
    b.press(".term");
    b.run(100.0);
    assert!(typed(&b), "one press and one types in it");
    makers.yes("devin");
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty());
    a.run(16.0);
}

/// GitHub asks before it opens the browser. Its terminal comes to the front for that, and nobody gives it by accident.
#[test]
fn the_terminal_of_github_comes_by_itself_without_the_keyboard() {
    let (mut a, mut b, makers) = two(&[("github", "GitHub")], &[("grok", "Grok Build", Is::Out)], None);
    b.until("GitHub of the Desk", |s| s.says(".shop-needs").contains("GitHub is installed first"));
    std::fs::write(makers.at.join("gh.asks"), "").unwrap();
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "its terminal", |s| !s.all(".term").is_empty());
    b.run(600.0);
    b.key(Key::Enter, Modifiers::default());
    b.run(600.0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(!makers.has("gh.heard"), "that Enter was meant for something else");
    b.press(".term");
    b.key(Key::Enter, Modifiers::default());
    waits(&mut b, "the end", |s| makers.has("gh.heard") && s.all(ROUND).is_empty());
    a.run(16.0);
}

/// Whoever went somewhere else stays there, as with an agent, and the line leads to its question.
#[test]
fn the_terminal_of_github_stays_behind_for_who_went_somewhere_else() {
    let (mut a, mut b, makers) = two(&[("github", "GitHub")], &[("grok", "Grok Build", Is::Out)], None);
    b.until("GitHub of the Desk", |s| s.says(".shop-needs").contains("GitHub is installed first"));
    std::fs::write(makers.at.join("gh.asks"), "").unwrap();
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("grok.began"));
    goes_elsewhere(&mut b);
    b.window.nova.focus_box();
    b.run(64.0);
    b.types("half a word");
    b.run(400.0);
    let front = b.window.nova.desk.front();
    makers.yes("grok");
    waits(&mut b, "it runs", |_| makers.has("github.came"));
    for _ in 0..40 {
        b.jump(0.5);
        b.run(32.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(b.window.nova.desk.front(), front, "{}", b.text());
    }
    assert_eq!(b.window.nova.desk.paper(front.thing().unwrap()).text, "half a word");
    assert!(b.says(ROUND).contains("Sign in to GitHub"), "{}", b.says(ROUND));
    b.press("#round-shows");
    b.until("its terminal", |s| !s.all(".term").is_empty());
    b.run(300.0);
    b.key(Key::Enter, Modifiers::default());
    waits(&mut b, "the end", |s| makers.has("gh.heard") && s.all(ROUND).is_empty());
    a.run(16.0);
}

/// Nothing comes after the last one, so there is nothing to wait for: it is said at once, and no line stands there without words.
#[test]
fn the_last_one_that_fails_is_said_at_once_also_while_somebody_writes() {
    let (mut a, mut b, makers) = two(&[], &[("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)], None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    makers.yes("codex");
    waits(&mut b, "the last one", |_| makers.has("grok.began"));
    goes_elsewhere(&mut b);
    b.window.nova.focus_box();
    b.run(64.0);
    makers.no("grok");
    for _ in 0..200 {
        b.types("w");
        b.run(250.0);
        if b.all(ROUND).is_empty() {
            break;
        }
        assert!(!b.says(".round-says").is_empty(), "it says nothing");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(b.all(ROUND).is_empty(), "{}", b.says(ROUND));
    assert!(
        b.window.nova.notes.iter().any(|it| it.contains("Couldn't sign in to Grok Build")),
        "{:?}",
        b.window.nova.notes
    );
    a.run(16.0);
}

/// A web page keeps its letters to itself. While one has the keyboard it counts when this computer was last touched, and in a
/// test that is always now.
#[test]
fn it_waits_too_while_somebody_writes_in_a_web_page() {
    let here = [("codex", "Codex", Is::Out), ("devin", "Devin", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    goes_elsewhere(&mut b);
    b.window.nova.act(|d| d.page_has_keyboard(true));
    makers.yes("codex");
    waits(&mut b, "it is done", |s| s.says(ROUND).contains("Codex is connected"));
    for _ in 0..10 {
        b.run(1_000.0);
        assert!(!makers.has("devin.began"), "they write in that page");
    }
    b.window.nova.act(|d| d.page_has_keyboard(false));
    waits(&mut b, "the second one", |_| makers.has("devin.began"));
    makers.yes("devin");
    waits(&mut b, "the end", |s| s.all(ROUND).is_empty());
    a.run(16.0);
}

/// On the first page of the new computer, once. Closed it is gone, also after a restart. The other computer never has it.
#[test]
fn the_first_page_after_pairing_has_it_as_a_card_until_it_is_closed() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &here, None);
    assert!(b.all("#whole-card").is_empty(), "the list has it already");
    let main = |s: &Screen| s.each(".shop .act.main");
    assert_eq!(main(&b), ["Sign in to all"], "one press stands out, also beside the only row that wants a sign-in");
    b.leaves();
    b.run(400.0);
    let says = b.says("#whole-card");
    assert!(says.contains("1 works here, 1 works via Desk, 1 needs a sign-in"), "{says}");
    a.leaves();
    a.run(400.0);
    assert!(a.all("#whole-card").is_empty(), "{}", a.text());

    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    assert!(b.says("#whole-card").contains("Sign in to Codex in your browser"), "{}", b.says("#whole-card"));
    assert!(b.all(".term").is_empty(), "the page stays in front");
    makers.yes("codex");
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "the end", |s| s.says("#whole-card").contains("3 work here"));
    b.press("#whole-close");
    b.run(400.0);
    assert!(b.all("#whole-card").is_empty());
    _ = b.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    b.run(400.0);
    assert!(b.all("#whole-card").is_empty(), "closed once it is gone");
    b.run(1_000.0);
    let b = b.again();
    assert!(b.all("#whole-card").is_empty(), "also after a restart");
    a.run(16.0);
}

/// The page Connections said "All of this works" and the card on the first page, a moment later, "Nothing works here yet".
#[test]
fn the_list_and_the_card_say_in_one_sentence_what_works_through_the_other_computer() {
    let there = [("codex", "Codex"), ("grok", "Grok Build")];
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&there, &here, None);
    b.until("the list", |s| with_agents(s).matches("on Desk").count() == 2);
    b.leaves();
    b.run(400.0);
    assert_eq!(b.says(".whole-sums"), "1 works here, 2 work via Desk");
    assert_eq!(b.says("#whole-card").matches("via Desk").count(), 1, "once is enough: {}", b.says("#whole-card"));
    a.run(16.0);
    drop(makers);
}

/// Nobody opened the list since this window was, so nobody asked for GitHub there.
#[test]
fn the_card_knows_of_github_also_before_the_list_was_opened() {
    let (mut a, mut b, makers) = two(&[("github", "GitHub")], &[("grok", "Grok Build", Is::Out)], None);
    b.leaves();
    b.run(1_000.0);
    let mut b = b.again();
    waits(&mut b, "both", |s| s.says("#whole-card").contains("1 works via Desk, 1 needs a sign-in"));
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "GitHub", |s| makers.has("github.came") && !s.says("#whole-card").contains("a sign-in"));
    a.run(16.0);
}

/// What one sees of it, for a look: the list, the card and the line, before and while it goes. Each look has a test, as the
/// made-up installer is one for a whole program.
fn pictures(look: &str) {
    let here = [
        ("codex", "Codex", Is::None),
        ("claude", "Claude Code", Is::Out),
        ("grok", "Grok Build", Is::Out),
        ("devin", "Devin", Is::Out),
    ];
    let (mut a, mut b, makers) = two(&[("codex", "Codex"), ("claude", "Claude Code")], &here, None);
    b.window.nova.act(|d| _ = d.set("frame", look));
    let sizes = [(860.0, 760.0), (1440.0, 900.0), (480.0, 480.0)];
    b.over_nothing();
    b.run(600.0);
    b.shots(&format!("all-list-{look}"), &sizes, 400.0);
    b.leaves();
    b.run(600.0);
    b.shots(&format!("all-card-{look}"), &sizes, 400.0);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    b.run(600.0);
    b.shots(&format!("all-card-goes-{look}"), &sizes, 400.0);
    connected(&mut b);
    b.run(600.0);
    b.shots(&format!("all-list-goes-{look}"), &sizes, 400.0);
    makers.yes("codex");
    waits(&mut b, "it is up", |s| under(s, HERE).contains(&"Codex".to_owned()));
    b.run(500.0);
    b.shots(&format!("all-list-one-is-in-{look}"), &sizes, 100.0);
    waits(&mut b, "the second one", |_| makers.has("claude.began"));
    goes_elsewhere(&mut b);
    b.run(600.0);
    b.shots(&format!("all-line-{look}"), &sizes, 400.0);
    a.run(16.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_press_for_all_in_night() {
    pictures("night");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_press_for_all_in_ultra_black() {
    pictures("black");
}

/// One press, and the row goes up by itself. 25 pictures for a second.
#[test]
#[ignore = "a film to look at"]
fn film_of_a_row_that_goes_up_by_itself() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &here, None);
    b.window.ui.set_viewport(860.0, 760.0, 1.0);
    b.run(600.0);
    let mut no = 0;
    let mut films = |b: &mut Screen, many: usize| {
        for _ in 0..many {
            b.run(40.0);
            b.shot(&format!("film-up-{no:04}"));
            no += 1;
        }
    };
    films(&mut b, 25);
    b.press(ALL);
    for (name, label) in [("codex", "Codex"), ("grok", "Grok Build")] {
        films(&mut b, 25);
        waits(&mut b, "its program", |_| makers.has(&format!("{name}.began")));
        makers.yes(name);
        // Only the last moment before it goes up is in the film.
        waits_by(&mut b, 16.0, "it is up", |s| under(s, HERE).contains(&label.to_owned()));
        films(&mut b, 40);
    }
    films(&mut b, 25);
    a.run(16.0);
}
