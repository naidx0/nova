//! One service, one agent opened at the right: who can use it, what it can do, where it works, and the way to take it away.

use std::sync::Arc;

use serde_json::json;
use stencil_ui::Key;

use super::orchard::Orchard;
use super::tests::{allows, connected, connects, tells};
use crate::tests::Screen;

/// Two agents who can answer, one who is signed out, and a service that reads one thing and changes another.
fn orchard() -> (Screen, Arc<Orchard>, String) {
    let site = Orchard::open();
    let mut s = Screen::with(|data| {
        let one = |name: &str, label: &str, signed: bool| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": signed, "says_who": true});
        tells(
            data,
            "agents.json",
            &json!([one("claude", "Claude Code", true), one("codex", "Codex", true), one("devin", "Devin", false)]),
        );
        std::fs::create_dir_all(data.join("shop")).unwrap();
    });
    let shop = s.folder().join("shop").to_string_lossy().into_owned();
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(shop)));
    connected(&mut s);
    connects(&mut s, &site.link());
    allows(&mut s, 1);
    let row = format!("#server-{}", s.window.nova.desk.servers()[0].id);
    s.until("it works", |s| s.works(&row));
    (s, site, row)
}

/// The drawing of 93: who can use it by name, and beside one that cannot why, with the press that mends it.
#[test]
fn an_open_service_names_who_can_use_it_and_beside_one_that_cannot_what_mends_it() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.until("who can", |s| s.each(&format!("{open} .use-one")) == ["Pretend", "Claude Code", "Codex"]);
    let not = format!("{open} .use-not");
    assert_eq!(s.each(&format!("{not} b")), ["Devin"]);
    assert!(s.says(&not).contains("Not signed in"), "{}", s.says(&not));
    assert_eq!(s.says(&format!("{not} .act")), "Sign in");
    assert_eq!(s.each(&format!("{open} h3")), ["Agents", "What it can do", "Works in"]);
}

/// What it can do stands there in words, and not as its program writes them. What agents may not is said, and nothing else.
#[test]
fn an_open_service_says_what_it_can_do_and_what_of_it_is_closed() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    let tools = format!("{open} .tool-one");
    assert_eq!(s.each(&tools), ["Count", "PlantClosed"]);
    assert_eq!(s.says(&format!("{open} .tool-many")), "1 reads, 1 changes things");
    let id = s.window.nova.desk.servers()[0].id;
    s.press(&format!("#agents-may-{id}"));
    s.until("both are open", |s| s.each(&tools) == ["Count", "Plant"]);
    assert_eq!(s.says(&format!("{open} [role=\"radiogroup\"]")), "Only readChange things");
}

/// Where it works: each project by its name with its switch, and one for all of them.
#[test]
fn an_open_service_is_switched_by_project_and_as_a_whole() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    let lines = format!("{open} .use-in .connected-line");
    s.until("where", |s| s.each(&lines) == ["In use", "Shop"]);
    let id = s.window.nova.desk.servers()[0].id;
    s.press(&format!("#switch-{id}"));
    s.until("off as a whole", |s| s.each(&lines) == ["In use"]);
}

/// Since when, and when it was used last and by whom, as with a skill.
#[test]
fn an_open_service_says_when_it_was_used_last() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.until("that it was not", |s| s.says(&open).contains("Added today. Not used yet"));
    let server = s.window.nova.desk.servers()[0].id;
    s.press("#new-tab");
    s.say("tool find_tool {\"words\":\"count apples\"}\ntool use_tool {\"tool\":\"$found\",\"arguments\":{}}\nsay I counted");
    s.until("an agent used it", |s| s.says(".answer").contains("I counted"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.press("#connections");
    s.until("and says so", |s| s.says(&open).contains("Last used just now by Pretend"));
    assert!(s.window.nova.desk.server(server).is_some());
}

/// "Remove" stands there in sight, takes no question and has its way back.
#[test]
fn an_open_service_is_removed_with_one_press_and_comes_back_with_one() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.press(&format!("{open} [data-does=\"remove\"]"));
    s.until("it is gone, with its way back", |s| s.all(&row).is_empty() && !s.says(".need-just").is_empty());
    s.key(Key::Char('z'), Default::default());
    s.until("it is back", |s| !s.all(&row).is_empty() && s.all(".need-just").is_empty());
}

/// Stripe as it is with a person who works with it, beside agents of whom one is signed out.
#[test]
#[ignore = "pictures"]
fn pictures_of_an_open_service() {
    use nova_desk::HERE;
    use nova_model::{Down, Row, ServerUses, TimesUsed, servers::Tool};
    let mut s = Screen::with(|data| {
        let one = |name: &str, label: &str, signed: bool| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": signed, "says_who": true});
        let all = [
            ("claude", "Claude Code", true),
            ("codex", "Codex", true),
            ("antigravity", "Antigravity", true),
            ("grok", "Grok Build", true),
            ("devin", "Devin", false),
            ("opencode", "OpenCode", true),
        ];
        tells(data, "agents.json", &json!(all.map(|it| one(it.0, it.1, it.2))));
        std::fs::write(data.join("absent"), "").unwrap();
    });
    for name in ["Shop", "Bakery"] {
        let work = s.folder().join(name);
        std::fs::create_dir_all(&work).unwrap();
        s.window.nova.act(|d| d.make_project(0, name, Some(work.to_string_lossy().into_owned())));
    }
    let now = s.window.nova.desk.now();
    let has = ["linear", "notion", "figma", "stripe", "sentry"];
    let mut all: Vec<_> =
        nova_desk::services::all().filter(|it| has.contains(&it.key)).filter_map(crate::plenty::server).collect();
    let tool = |name: &str, reads| Tool { name: name.into(), about: String::new(), reads };
    let stripe = all.iter_mut().find(|it| it.name == "stripe").unwrap();
    stripe.made = now - 28 * 86_400_000;
    for (n, name) in ["list_customers", "list_invoices", "list_payments", "read_balance"]
        .into_iter()
        .chain(["list_more"; 57])
        .enumerate()
    {
        stripe.tools.push(tool(&if n < 4 { format!("stripe_{name}") } else { format!("{name}_{n}") }, true));
    }
    for (n, name) in
        ["create_refund", "create_invoice", "cancel_subscription"].into_iter().chain(["change_more"; 24]).enumerate()
    {
        stripe.tools.push(tool(&if n < 3 { name.into() } else { format!("{name}_{n}") }, false));
    }
    let id = stripe.id;
    s.window
        .nova
        .act(|d| d.hear(HERE, Down::Rows { rev: 0, rows: all.into_iter().map(Row::Server).collect(), anew: false }));
    connected(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    s.opens(&format!("#server-{id}"));
    s.run(300.0);
    let last = now - 5 * 3_600_000;
    let uses = ServerUses {
        since: now - 60 * 86_400_000,
        uses: vec![(id, TimesUsed { times: 41, last, agent: "codex".into() })],
    };
    s.window.nova.act(|d| d.pretend_uses(0, uses));
    s.run(300.0);
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for size in [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)] {
            s.window.ui.set_viewport(size.0, size.1, 2.0);
            s.run(300.0);
            s.over_nothing();
            s.shots(&format!("service-{look}"), &[size], 500.0);
        }
    }
}

/// No word lies over another one, whichever way it is laid out.
fn apart(s: &mut Screen, open: &str) {
    let all: Vec<_> = s.all(&format!("{open} :is(h2, h3, p, b, button, .use-one, .tool-one, .connected-line)"));
    let ui = &mut s.window.ui;
    for (n, a) in all.iter().enumerate() {
        for b in &all[n + 1..] {
            let within = ui.query_all_in(*a, "*").unwrap().contains(b) || ui.query_all_in(*b, "*").unwrap().contains(a);
            let (x, y) = (ui.rect(*a).raw(), ui.rect(*b).raw());
            let over = x.x < y.x + y.w - 0.5 && y.x < x.x + x.w - 0.5 && x.y < y.y + y.h - 0.5 && y.y < x.y + x.h - 0.5;
            assert!(within || !over, "{:?} lies over {:?}", ui.text_content(*a), ui.text_content(*b));
        }
    }
}

#[test]
fn nothing_of_an_open_service_lies_over_the_rest() {
    let (mut s, _site, row) = orchard();
    let open = s.opens(&row);
    s.until("who can", |s| s.all(&format!("{open} .use-one")).len() == 3);
    for width in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(width, 900.0, 1.0);
        s.run(400.0);
        apart(&mut s, &open);
    }
}
