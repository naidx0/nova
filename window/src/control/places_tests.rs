//! 0.0.10 with two computers of one person, only for pictures to lay beside those of #727.

use iroh::address_lookup::memory::MemoryLookup;
use serde_json::json;
use stencil_ui::{InputEvent, Key, Modifiers};

use super::orchard::{Orchard, allow};
use super::tests::connected;
use crate::devices::tests::{screen_with, shown};
use crate::tests::Screen;
use nova_model::servers::Works;

/// What each computer says of its agents. `pretend` is on both.
fn agents(data: &std::path::Path, all: &[(&str, &str, Option<bool>)]) {
    let one = |(name, label, signed_in): &(&str, &str, Option<bool>)| {
        let version = signed_in.map(|_| "1.0.0");
        json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "says_who": true,
            "sign_in": "true"})
    };
    let all: Vec<_> = all.iter().map(one).collect();
    std::fs::write(data.join("agents.json"), json!(all).to_string()).unwrap();
}

fn connects(s: &mut Screen, link: &str) {
    connected(s);
    s.press("#connect");
    s.types(link);
    s.key(Key::Enter, Modifiers::default());
    s.until("the browser", |s| !s.window.nova.went.is_empty());
    allow(&s.window.nova.went[0]);
    s.until("it works", |s| s.window.nova.desk.servers().iter().any(|it| it.works == Works::Yes));
}

fn no(s: &mut Screen) {
    s.until("the question", |s| !s.all("#yes-no").is_empty());
    s.press("#yes-no");
    s.run(500.0);
}

/// The Desk with a service and with Codex signed in, and a new Laptop where Grok wants a sign-in and Codex is not.
/// `nobody`: no other agent works on the Laptop.
fn two(site: &Orchard, nobody: bool) -> (Screen, Screen) {
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("grok", "Grok Build", Some(false)), ("mine", "Mine", Some(true))];
    let laptop = [("codex", "Codex", None), ("grok", "Grok Build", Some(false))];
    let mut a = screen_with("Desk", &book, |data| agents(data, &desk));
    connects(&mut a, &site.link());
    let mut b = screen_with("Laptop", &book, |data| {
        agents(data, &laptop);
        if nobody {
            std::fs::write(data.join("absent"), "").unwrap();
        }
    });
    connected(&mut b);
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    (a, b)
}

/// With the link and the digits that the other one shows.
fn joins(b: &mut Screen, a: &mut Screen) {
    let (link, digits) = shown(a);
    b.window.ui.scroll_into_view(b.one("#join"), stencil_ui::ScrollBlock::Center);
    b.run(300.0);
    b.press("#join");
    b.does(InputEvent::Paste(link));
    b.run(64.0);
    b.types(&digits);
}

/// The four looks with one, two and four computers, a link that was pressed, what one sees right after pairing, and a first
/// page. The same text draws 0.0.10 on `naid/photos-0.0.10`, so it waits only for what both have.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_works_where() {
    let looks = |s: &mut Screen, name: &str| {
        for look in ["night", "black", "dusk", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.run(400.0);
            s.shots(&format!("works-{name}-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        }
    };
    let site = Orchard::open();
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("grok", "Grok Build", Some(false)), ("mine", "Mine", Some(true))];
    let mut a = screen_with("Desk", &book, |data| agents(data, &desk));
    connects(&mut a, &site.link());
    looks(&mut a, "one");
    let laptop = [("codex", "Codex", None), ("grok", "Grok Build", Some(false)), ("claude", "Claude Code", Some(true))];
    let mut b = screen_with("Laptop", &book, |data| agents(data, &laptop));
    connected(&mut b);
    joins(&mut b, &mut a);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
    looks(&mut b, "paired");
    no(&mut b);
    b.over_nothing();
    looks(&mut b, "two");
    let row = format!("#server-{}", b.window.nova.desk.servers()[0].id);
    b.press(&format!("{row} .entry"));
    b.run(500.0);
    b.shots("works-open", &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    b.press(&format!("{row} .entry"));
    // Two more, and the first goes away.
    let more = [("omp", "OMP", Some(true)), ("devin", "Devin", Some(false))];
    let mut others = vec![];
    for name in ["Attic", "A computer with quite a long name"] {
        let mut c = screen_with(name, &book, |data| agents(data, &more));
        joins(&mut b, &mut c);
        b.until("the next one", |s| s.window.nova.desk.own_computers().len() == 3 + others.len());
        no(&mut b);
        others.push(c);
    }
    let road = b
        .window
        .nova
        .desk
        .own_computers()
        .iter()
        .find_map(|(_, it)| (it.name == "Desk").then(|| it.road.unwrap().to_owned()));
    b.window.nova.act(|d| d.hear(&road.unwrap(), nova_model::Down::Bye { words: nova_model::AWAY.into() }));
    let first = b.all(".plugs h2")[0];
    b.window.ui.scroll_into_view(first, stencil_ui::ScrollBlock::Center);
    b.over_nothing();
    b.run(500.0);
    looks(&mut b, "four");

    let (mut a, mut b) = two(&site, true);
    no(&mut b);
    b.press("#settings-close");
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
    for look in ["night", "black"] {
        b.window.nova.act(|d| _ = d.set("frame", look));
        b.shots(&format!("works-first-{look}"), &[(860.0, 900.0), (1440.0, 900.0), (480.0, 480.0)], 500.0);
    }
    a.run(16.0);

    // What one sees once Allow is pressed.
    let (mut a, mut b) = two(&site, false);
    b.until("the question", |s| !s.all("#yes").is_empty());
    b.until("what the Desk has", |s| !s.window.nova.desk.servers().is_empty());
    b.run(1_000.0);
    b.press("#yes");
    b.until("no question any more", |s| s.all(".yes-title").is_empty());
    b.over_nothing();
    for look in ["night", "black"] {
        b.window.nova.act(|d| _ = d.set("frame", look));
        b.shots(&format!("works-allowed-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 500.0);
    }
    a.run(16.0);

    // Pressed in another program.
    let mut c = screen_with("Laptop", &book, |_| ());
    crate::setup::links(&mut c.window.nova, &[crate::devices::tests::link()]);
    c.run(300.0);
    for look in ["night", "black"] {
        c.window.nova.act(|d| _ = d.set("frame", look));
        c.shots(&format!("works-link-{look}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
    }
}

/// What "Sign in to all" and its card on the first page are laid beside: the same agents on the same two computers.
fn before_one_press(look: &str) {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let book = MemoryLookup::new();
    let desk = [("codex", "Codex", Some(true)), ("claude", "Claude Code", Some(true))];
    let mut a = screen_with("Desk", &book, |data| agents(data, &desk));
    let mut b = screen_with("Laptop", &book, |data| {
        let one = |(name, label, here): (&str, &str, bool)| {
            json!({"name": name, "label": label, "version": here.then_some("1"), "signed_in": here.then_some(false),
                "says_who": true, "sign_in": "echo Opening your browser; sleep 60"})
        };
        let all = [
            ("codex", "Codex", false),
            ("claude", "Claude Code", true),
            ("grok", "Grok Build", true),
            ("devin", "Devin", true),
        ];
        std::fs::write(data.join("agents.json"), json!(all.map(one)).to_string()).unwrap();
    });
    connected(&mut b);
    joins(&mut b, &mut a);
    no(&mut b);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    b.window.nova.act(|d| _ = d.set("frame", look));
    b.over_nothing();
    b.run(1_000.0);
    let sizes = [(860.0, 760.0), (1440.0, 900.0), (480.0, 480.0)];
    b.shots(&format!("all-list-{look}"), &sizes, 400.0);
    b.press("#settings-close");
    b.run(600.0);
    b.shots(&format!("all-card-{look}"), &sizes, 400.0);
    connected(&mut b);
    b.run(600.0);
    let rows = b.all(".plug-row");
    let row = rows.into_iter().find(|it| b.window.ui.text_content(*it).starts_with("Claude Code")).unwrap();
    let press = b.part(row, "[data-does=\"does\"]");
    b.window.ui.scroll_into_view(press, stencil_ui::ScrollBlock::Center);
    b.run(300.0);
    b.press_with(press, stencil_ui::PointerButton::Primary);
    b.until("its terminal", |s| !s.all(".term").is_empty());
    b.run(1_000.0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    b.shots(&format!("all-list-goes-{look}"), &sizes, 400.0);
    a.run(16.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_before_one_press_for_all_in_night() {
    before_one_press("night");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_before_one_press_for_all_in_ultra_black() {
    before_one_press("black");
}
