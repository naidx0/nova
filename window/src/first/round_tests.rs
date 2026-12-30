//! A new computer beside another one of the person: one press for each sign-in that is missing here, all of them one after the
//! other, and the card with that on its first page. The programs are made up, and so is the browser: a file with the name of
//! the agent stands for the yes that the person says there.

use std::path::{Path, PathBuf};

use iroh::address_lookup::memory::MemoryLookup;
use serde_json::json;
use stencil_ui::{Key, Modifiers};

use crate::control::orchard::{Orchard, allow};
use crate::control::places_tests::{agents, joins, no, under};
use crate::control::tests::connected;
use crate::devices::tests::screen_with;
use crate::terminal::tests::{SH, SHELL};
use crate::tests::Screen;

const HERE: &str = "works-here";
const THERE: &str = "works-there";
const SIGN_IN: &str = "wants-sign-in";

const ALL: &str = "#sign-in-all";
const SKIP: &str = "#round-skip";
const STOP: &str = "#round-stop";
const ROUND: &str = "#round";

/// What a program of a maker does here: `out` nobody is in, `in` somebody is, `none` it is not here.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    None,
    Out,
}

/// The agents of the new computer, and the commands that change how they are.
struct Makers {
    at: PathBuf,
}

impl Makers {
    /// In the data folder of its engine, whose list of agents these commands write.
    fn new(data: &Path, all: &[(&str, &str, Is)]) -> Self {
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
        let brings = format!("cd '{}'; touch \"$1.came\"; cp \"$1.out\" \"$1.is\"; {joins}\n", at.display());
        std::fs::write(at.join("brings"), brings).unwrap();
        nova_desk::known::pretend(&format!("sh '{}' {{agent}}", file("brings")));
        let it = Self { at };
        assert!(std::process::Command::new("sh").arg("-c").arg(joins).status().unwrap().success());
        it
    }

    /// The person says yes in the browser.
    fn yes(&self, agent: &str) {
        std::fs::write(self.at.join(format!("{agent}.yes")), "").unwrap();
    }

    fn no(&self, agent: &str) {
        std::fs::write(self.at.join(format!("{agent}.no")), "").unwrap();
    }

    fn has(&self, what: &str) -> bool {
        self.at.join(what).exists()
    }
}

/// Until that is so. The clock of the window goes on meanwhile, as it does while somebody is in their browser.
fn waits(s: &mut Screen, what: &str, is: impl Fn(&Screen) -> bool) {
    for _ in 0..600 {
        if is(s) {
            return;
        }
        s.jump(0.5);
        s.run(32.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("{what} did not come: {}", s.text());
}

/// The Desk where all of `there` are signed in, and beside it the new Laptop, with its list in front.
fn two(there: &[(&str, &str)], here: &[(&str, &str, Is)], site: Option<&Orchard>) -> (Screen, Screen, Makers) {
    let book = MemoryLookup::new();
    let there: Vec<_> = there.iter().map(|it| (it.0, it.1, Some(true))).collect();
    let mut a = screen_with("Desk", &book, |data| agents(data, &there));
    let mut makers = None;
    let mut b = screen_with("Laptop", &book, |data| makers = Some(Makers::new(data, here)));
    connected(&mut b);
    if let Some(site) = site {
        // The person closed the page of this one before, so it still wants a sign-in.
        b.press("#connect");
        b.types(&site.link());
        b.key(Key::Enter, Modifiers::default());
        b.until("its page", |s| !s.window.nova.went.is_empty());
        let id = b.window.nova.desk.servers()[0].id;
        b.press(&format!("#server-{id} [data-does=\"does\"]"));
        b.until("it is not signed in", |s| s.says(&format!("#server-{id}")).contains("Sign in"));
    }
    joins(&mut b, &mut a);
    no(&mut b);
    b.until("three groups", |s| !s.all("#works-here").is_empty());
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

fn row(s: &Screen, label: &str) -> String {
    let all = s.all(".plug-places .plug-row");
    let it = all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(label));
    let it = it.unwrap_or_else(|| panic!("no row of {label}: {}", s.says(".plugs")));
    s.window.ui.attr(it, "id").unwrap().text().unwrap().into_owned()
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
            let id = row(&b, label);
            presses(&mut b, &format!("#{id} [data-does=\"does\"]"));
            waits(&mut b, "its program", |_| makers.has(&format!("{name}.began")));
            b.run(300.0);
            assert!(!b.all(".set").is_empty() && b.all(".term").is_empty(), "{name}: the list stays in front");
            let says = b.says(&format!("#{id}"));
            assert!(says.contains("Sign in in your browser") && says.contains("Show it"), "{name}: {says}");
            assert!(b.all(ROUND).is_empty(), "one alone needs no line of its own");

            makers.yes(name);
            waits(&mut b, "it is up", |s| under(s, HERE).contains(&label.to_owned()));
            assert_eq!(under(&b, SIGN_IN).len() + under(&b, THERE).len(), 0, "{name}: {}", b.says(".plugs"));
            assert!(b.says("#works-here").contains("Connected"), "{name}: it says so in green");
            waits(&mut b, "its terminal goes", |s| terminals(s) == 0);
            assert!(!b.all(".set").is_empty(), "{name}: and one still looks at the list");
            a.run(16.0);
        }
    }
}

/// Devin asks in its terminal, so one sees that. After it one is back at the list.
#[test]
fn one_that_asks_in_its_terminal_shows_it_and_leads_back() {
    let (mut a, mut b, makers) = two(&[], &[("devin", "Devin", Is::Out)], None);
    let id = row(&b, "Devin");
    presses(&mut b, &format!("#{id} [data-does=\"does\"]"));
    b.until("its terminal", |s| !s.all(".term").is_empty() && s.all(".set").is_empty());
    makers.yes("devin");
    waits(&mut b, "the list again", |s| !s.all(".set").is_empty() && under(s, HERE).contains(&"Devin".to_owned()));
    waits(&mut b, "its terminal goes", |s| terminals(s) == 0);
    a.run(16.0);
}

/// What the other computer uses and this one does not even have comes first, and then its sign-in. That is said before.
#[test]
fn one_that_is_not_here_comes_first_and_is_signed_in_to_with_the_same_press() {
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &[("codex", "Codex", Is::None)], None);
    let whole = b.says("#whole");
    assert!(whole.contains("Sign in here: 1") && whole.contains("Codex is installed first"), "{whole}");
    let id = row(&b, "Codex");
    presses(&mut b, &format!("#{id} [data-does=\"does\"]"));
    waits(&mut b, "its program", |_| makers.has("codex.came"));
    waits(&mut b, "its sign-in", |_| makers.has("codex.began"));
    makers.yes("codex");
    waits(&mut b, "it is up", |s| under(s, HERE).contains(&"Codex".to_owned()));
    assert!(b.says("#whole").contains("Works here: 2"), "{}", b.says("#whole"));
    a.run(16.0);
}

/// One after the other, each when the one before it is done. Nobody presses anything between.
#[test]
fn all_are_signed_in_to_one_after_the_other_with_one_press() {
    let site = Orchard::open();
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &here, Some(&site));
    let whole = b.says("#whole");
    assert!(whole.contains("Works here: 1") && whole.contains("Sign in here: 3"), "{whole}");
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
    let whole = b.says("#whole");
    assert!(whole.contains("Works here: 4") && !whole.contains("Sign in here"), "{whole}");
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
    b.run(3000.0);
    assert!(b.all(ROUND).is_empty() && terminals(&b) == 0, "{}", b.text());
    assert_eq!(under(&b, HERE), ["Codex", "Pretend"], "{}", b.says(".plugs"));
    assert_eq!(under(&b, SIGN_IN), ["Claude Code", "Grok Build"]);
    assert!(b.window.nova.note().is_none(), "who skips knows that: {:?}", b.window.nova.note());
    // Late words of a browser that was left open change nothing by themselves.
    assert!(b.says("#whole").contains("Sign in here: 2") && !b.all(ALL).is_empty());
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
    assert_eq!(b.window.nova.notes.last().unwrap(), "Codex did not sign in. It was stopped");
    assert_eq!((under(&b, SIGN_IN), terminals(&b)), (vec!["Codex".to_owned()], 0));
    a.run(16.0);
}

/// The way to skip and to stop is there wherever one is: the list was closed meanwhile.
#[test]
fn whoever_goes_somewhere_else_still_has_skip_and_stop() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[], &here, None);
    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    b.press("#settings-close");
    b.press("#whole-close");
    b.run(400.0);
    assert_eq!(b.all(ROUND).len(), 1, "{}", b.text());
    b.press(SKIP);
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    b.press(STOP);
    b.run(1000.0);
    assert!(b.all(ROUND).is_empty() && terminals(&b) == 0);
    a.run(16.0);
}

/// On the first page of the new computer, once. Closed it is gone, also after a restart. The other computer never has it.
#[test]
fn the_first_page_after_pairing_has_it_as_a_card_until_it_is_closed() {
    let here = [("codex", "Codex", Is::Out), ("grok", "Grok Build", Is::Out)];
    let (mut a, mut b, makers) = two(&[("codex", "Codex")], &here, None);
    assert!(b.all("#whole-card").is_empty(), "the list has it already");
    b.press("#settings-close");
    b.run(400.0);
    let says = b.says("#whole-card");
    assert!(says.contains("Works here: 1") && says.contains("Sign in here: 2"), "{says}");
    a.press("#settings-close");
    a.run(400.0);
    assert!(a.all("#whole-card").is_empty(), "{}", a.text());

    presses(&mut b, ALL);
    waits(&mut b, "the first one", |_| makers.has("codex.began"));
    assert!(b.says("#whole-card").contains("Sign in to Codex in your browser"), "{}", b.says("#whole-card"));
    assert!(b.all(".term").is_empty(), "the page stays in front");
    makers.yes("codex");
    waits(&mut b, "the second one", |_| makers.has("grok.began"));
    makers.yes("grok");
    waits(&mut b, "the end", |s| s.says("#whole-card").contains("Works here: 3"));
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
