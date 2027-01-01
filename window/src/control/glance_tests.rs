//! Connections as one follows it at once, with some of everything: six agents, twelve services, two computers, and three that
//! need the person.

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::{HERE, services};
use nova_model::servers::{Login, Reach, Tool, Works};
use nova_model::{Down, Row, Server};
use serde_json::json;

use super::places_tests::{joins, no};
use super::tests::{connected, tells};
use crate::devices::tests::{TurnsOff, screen_and_engine, screen_with};
use crate::tests::Screen;

const DAY: i64 = 86_400_000;

/// What a computer says of its agents: signed in, signed out, or not there at all. And no pretended one beside them.
fn agents(data: &std::path::Path, all: &[(&str, &str, Option<bool>)]) {
    let one = |(name, label, signed_in): &(&str, &str, Option<bool>)| json!({"name": name, "label": label, "version": signed_in.map(|_| "1.0.0"), "signed_in": signed_in, "says_who": true, "sign_in": "sleep 20"});
    std::fs::write(data.join("absent"), "").unwrap();
    std::fs::write(data.join("only-those"), "").unwrap();
    tells(data, "agents.json", &json!(all.iter().map(one).collect::<Vec<_>>()));
}

pub fn service(key: &str) -> Server {
    let mut it = crate::plenty::server(services::all().find(|it| it.key == key).unwrap()).unwrap();
    it.tools = vec![Tool { name: "list_things".into(), about: String::new(), reads: true }];
    it.writes = false;
    it
}

/// Its sign-in is over.
pub fn expired(key: &str) -> Server {
    Server {
        login: Some(Login::Expired),
        works: Works::No("Sign in again to use this service.".into()),
        ..service(key)
    }
}

fn mailbox(address: &str) -> Server {
    let args = ["mcp", "mailbox", address, "imap.example.com", "smtp.example.com"].map(String::from).to_vec();
    let reach = Reach::Program { command: "nova".into(), args };
    Server { name: address.into(), reach, login: None, mail: Some(true), ..service("notion") }
}

pub fn has(s: &mut Screen, all: Vec<Server>) {
    let rows = all.into_iter().map(Row::Server).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(300.0);
}

fn was_at(s: &mut Screen, address: &str) {
    let now = s.window.nova.desk.now();
    for ago in [4, 2, 0] {
        crate::pages::was_then(&mut s.window.nova, address, now - ago * DAY);
    }
}

/// The Laptop of somebody who has some of everything, with the Desk beside it. The second and the third have to stay.
pub fn plenty() -> (Screen, Screen, TurnsOff) {
    let book = MemoryLookup::new();
    let desk = [("omp", "OMP", Some(true)), ("codex", "Codex", Some(true))];
    let (mut a, engine) = screen_and_engine("Desk", &book, |data| agents(data, &desk));
    let mut b = screen_with("Laptop", &book, |data| {
        let all = [
            ("claude", "Claude Code", Some(true)),
            ("codex", "Codex", Some(true)),
            ("antigravity", "Antigravity", Some(false)),
            ("grok", "Grok Build", Some(false)),
            ("omp", "OMP", None),
            ("devin", "Devin", None),
        ];
        agents(data, &all);
        tells(data, "gh.json", &json!({"does": "well", "data": {}}));
        for name in ["deploy", "stock"] {
            super::cookbook::put(data, name, "What it is for");
        }
        let folder = data.join(".claude/skills/letters");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("SKILL.md"), super::cookbook::skill("letters", "How we write to customers"))
            .unwrap();
    });
    let shop = b.folder().join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    b.window.nova.act(|d| d.make_project(0, "Shop", Some(shop.to_string_lossy().into_owned())));
    connected(&mut b);
    joins(&mut b, &mut a);
    b.until("the other computer", |s| s.window.nova.desk.own_computers().len() == 2);
    no(&mut b);
    has(
        &mut b,
        vec![service("notion"), service("stripe"), service("supabase"), expired("linear"), mailbox("ada@example.com")],
    );
    for site in ["figma.com", "sentry.io"] {
        was_at(&mut b, &format!("https://{site}/somewhere"));
    }
    // What would help is asked when one comes to the page.
    b.press("#new-tab");
    b.run(300.0);
    b.press("#connections");
    b.until("what the Desk has", |s| s.text().contains("OMP"));
    b.until("GitHub", |s| s.text().contains("GitHub"));
    b.over_nothing();
    b.run(1_500.0);
    (b, a, engine)
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: with some of everything, in two looks and three widths.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_connections_at_a_glance() {
    let (mut s, _desk, _engine) = plenty();
    for look in ["night", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("glance-{look}-{wide}"));
        }
    }
}
