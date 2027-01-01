//! Found by somebody who read the page Connections and did not build it. A red one here is a finding, not a mistake in the test.

use nova_desk::{HERE, services};
use nova_model::servers::{Login, Tool, Works};
use nova_model::{Down, Row, Server, ServerId};
use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers, PointerButton};

use super::tests::{connected, connects, tells};
use super::{cookbook, orchard::Orchard};
use crate::tests::Screen;

const KEY: &str = "k3y-42424242424242";

/// The seven, each as its computer tells of it, and one that was taken out of Nova.
fn seven(data: &std::path::Path) {
    let one = |name: &str, label: &str, signed: Value| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": signed, "says_who": true, "sign_in": "sleep 20"});
    let mut all = vec![
        one("claude", "Claude Code", true.into()),
        one("codex", "Codex", false.into()),
        one("antigravity", "Antigravity", false.into()),
        one("grok", "Grok Build", false.into()),
        one("omp", "OMP", false.into()),
        one("devin", "Devin", false.into()),
        one("opencode", "OpenCode", false.into()),
    ];
    all[6]["signed_in"] = Value::Null;
    all[6]["says_who"] = false.into();
    all[6]["works_without_sign_in"] = true.into();
    tells(data, "agents.json", &all.into());
    std::fs::write(data.join("absent"), "").unwrap();
}

fn service(key: &str, does: impl FnOnce(&mut Server)) -> Server {
    let one = services::all().find(|it| it.key == key).unwrap();
    let mut it = crate::plenty::server(one).unwrap();
    it.writes = false;
    it.tools = vec![Tool { name: "list_things".into(), about: String::new(), reads: true }];
    does(&mut it);
    it
}

fn has(s: &mut Screen, all: Vec<Server>) {
    let rows = all.into_iter().map(Row::Server).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    s.run(300.0);
}

fn page(wide: f32, all: Vec<Server>) -> Screen {
    let mut s = Screen::with(seven);
    has(&mut s, all);
    connected(&mut s);
    s.window.ui.set_viewport(wide, 900.0, 1.0);
    s.run(500.0);
    s
}

/// The left part, also where there is room for one of both only.
fn to(s: &mut Screen, id: ServerId) -> String {
    if s.window.ui.box_size(s.one(".shop")).w < 600.0 {
        s.press("#half-yours");
        s.run(300.0);
    }
    s.opens(&format!("#server-{id}"))
}

/// All that it can do changes things, and agents may only read: none of them can use anything of it.
#[test]
fn a_service_of_which_nothing_is_open_names_nobody_who_can_use_it() {
    let it = service("linear", |it| it.tools[0].reads = false);
    let id = it.id;
    assert_eq!(it.usable(), 0);
    let mut s = page(1440.0, vec![it]);
    let open = to(&mut s, id);
    assert_eq!(s.each(&format!("{open} .use-one")), Vec::<String>::new(), "{}", s.says(&open));
}

/// Each of the seven has the line that fits, and the press beside it does what it says, in a wide window and in a small one.
#[test]
fn each_of_the_seven_stands_where_it_belongs() {
    let it = service("linear", |_| ());
    let id = it.id;
    for wide in [1440.0, 480.0] {
        let mut s = page(wide, vec![it.clone()]);
        let open = to(&mut s, id);
        let can = s.each(&format!("{open} .use-one"));
        assert!(["Claude Code", "OpenCode"].iter().all(|it| can.contains(&(*it).to_owned())), "{can:?}");
        let not = s.each(&format!("{open} .use-not b"));
        assert_eq!(not, ["Codex", "Antigravity", "Grok Build", "OMP", "Devin"], "{wide}: {can:?}");
        let acts = s.each(&format!("{open} .use-not .act"));
        assert_eq!(acts, ["Sign in", "Sign in", "Sign in", "Choose", "Sign in"], "{wide}");
    }
}

/// "Choose" beside OMP asks what it is to use, and that stands at the press.
#[test]
fn the_choice_of_omp_comes_where_it_was_pressed() {
    let it = service("linear", |_| ());
    let id = it.id;
    let mut wrong = vec![];
    for wide in [1440.0, 860.0, 480.0] {
        let mut s = page(wide, vec![it.clone()]);
        let open = to(&mut s, id);
        let act = s.all(&format!("{open} .use-not .act"))[3];
        assert_eq!(s.window.ui.text_content(act), "Choose");
        s.press_with(act, PointerButton::Primary);
        s.run(500.0);
        let at = s.rect(act);
        let menu = s.all(".pop:not(.closing)");
        let Some(menu) = menu.first().copied() else {
            wrong.push(format!("{wide}: nothing comes"));
            continue;
        };
        let is = s.rect(menu);
        let near = is[0] < at[0] + at[2] + 20.0 && is[0] + is[2] > at[0] - 20.0;
        if !near || is[2] == 0.0 {
            wrong.push(format!("{wide}: pressed at {at:?}, it stands at {is:?}"));
        }
        s.still(&format!("omp-choose-{wide}"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A sign-in from the line of an agent in an open service begins one, and the page says so.
#[test]
fn a_sign_in_beside_an_agent_in_a_service_begins_one() {
    let it = service("linear", |_| ());
    let id = it.id;
    for n in [0, 1, 2, 4] {
        let mut s = page(1440.0, vec![it.clone()]);
        let open = to(&mut s, id);
        let act = s.all(&format!("{open} .use-not .act"))[n];
        s.press_with(act, PointerButton::Primary);
        s.until("its terminal", |s| {
            !s.all(".terminal, .term, [class*=\"terminal\"]").is_empty() || s.text().contains("sleep 20")
        });
        s.run(1_000.0);
        s.still(&format!("signs-in-{n}"));
        let line = s.says(&format!("{open} .use-by"));
        assert!(
            s.window.nova.desk.front() != nova_desk::View::Connections
                || line.contains("in your browser")
                || line.contains("terminal"),
            "{n}: nothing says that it goes on: {line}"
        );
    }
}

/// Every way in which a service does not work says it in words, with one press, and names no agent that could use it.
#[test]
fn a_service_that_fails_says_why_once_and_what_helps() {
    let all: Vec<(&str, Server)> = vec![
        (
            "Not signed in",
            service("linear", |it| (it.login, it.works) = (Some(Login::Needed), Works::No("Sign in first".into()))),
        ),
        (
            "Sign-in expired",
            service("notion", |it| (it.login, it.works) = (Some(Login::Expired), Works::No("Sign in again".into()))),
        ),
        ("It did not answer in 30 s", service("stripe", |it| it.works = Works::No("It did not answer in 30 s".into()))),
        ("Off", service("sentry", |it| it.on = false)),
    ];
    for wide in [1440.0, 480.0] {
        let mut s = page(wide, all.iter().map(|it| it.1.clone()).collect());
        for (why, it) in &all {
            let open = to(&mut s, it.id);
            let says = s.says(&open);
            assert_eq!(says.to_lowercase().matches(&why.to_lowercase()).count(), 1, "{wide}, {}: {says}", it.name);
            assert!(s.all(&format!("{open} .use-one")).is_empty(), "{wide}, {}: {says}", it.name);
            let act = s.all(&format!("{open} .shop-is [data-does=\"does\"]"));
            assert_eq!(act.len(), usize::from(it.on), "{wide}, {}: {says}", it.name);
            s.still(&format!("fails-{}-{wide}", it.name));
        }
    }
}

/// A long reason is whole where the service is open.
#[test]
fn a_long_reason_can_be_read_whole() {
    let why = format!("Its program ended: {}", "cannot find the module that it needs ".repeat(8).trim());
    let it = service("linear", |it| it.works = Works::No(why.clone()));
    let id = it.id;
    for wide in [1440.0, 480.0] {
        let mut s = page(wide, vec![it.clone()]);
        let open = to(&mut s, id);
        let p = s.one(&format!("{open} .shop-is p"));
        assert!(s.window.ui.text_content(p).contains("needs cannot"));
        let side = s.rect(s.one(".shop-side"));
        for it in s.all(&format!("{open} .shop-is > *")) {
            let at = s.rect(it);
            assert!(
                at[0] >= side[0] && at[0] + at[2] <= side[0] + side[2] + 0.5 && at[2] > 40.0,
                "{wide}: {at:?} {side:?}"
            );
        }
        s.still(&format!("long-reason-{wide}"));
    }
}

fn whole(s: &Screen) -> String {
    let mut all = String::new();
    for it in s.all("*") {
        for name in ["title", "aria-label", "id", "placeholder", "href"] {
            if let Some(it) = s.window.ui.attr(it, name).and_then(|it| Some(it.text()?.into_owned())) {
                all += &format!("{it}\n");
            }
        }
    }
    all + &s.text()
}

/// A key in a link, as some services give them out. It is in no word, no name for who hears it, no copy, no log.
#[test]
fn a_key_in_a_link_is_shown_copied_and_logged_nowhere() {
    let site = Orchard::open();
    let mut s = Screen::new();
    connected(&mut s);
    for link in [format!("{}?api_key={KEY}", site.link()), format!("http://127.0.0.1:9/mcp?token={KEY}")] {
        connects(&mut s, &link);
        s.run(1_500.0);
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            s.run(50.0);
        }
        let field = s.all("#connect").first().map(|_| s.typed("#connect").to_owned()).unwrap_or_default();
        eprintln!("the field says {field:?}");
        let all = whole(&s);
        assert!(!all.contains(KEY), "after {}: {all}", link.replace(KEY, "..."));
    }
    let ids: Vec<_> = s.window.nova.desk.servers().iter().map(|it| it.id).collect();
    for id in ids {
        let open = to(&mut s, id);
        let all = whole(&s);
        assert!(!all.contains(KEY), "open: {}", s.says(&open));
    }
    super::connected::checks(&mut s.window.nova);
    s.run(1_500.0);
    super::connected::copies(&mut s.window.nova);
    s.run(100.0);
    let copied = s.clipboard().unwrap_or_default();
    assert!(!copied.is_empty() && !copied.contains(KEY), "{copied}");
    assert!(!s.log().contains(KEY));
    for it in std::fs::read_dir(s.folder()).unwrap().flatten() {
        let name = it.file_name().to_string_lossy().into_owned();
        if it.path().is_file() && !name.starts_with("nova.db") && !name.contains("key") {
            // On Windows nobody but the engine reads what it has locked. The same file is read on the other systems.
            let has = match std::fs::read(it.path()) {
                Err(why) if cfg!(windows) && why.raw_os_error() == Some(33) => continue,
                has => has.unwrap(),
            };
            assert!(!String::from_utf8_lossy(&has).contains(KEY), "{name}");
        }
    }
}

/// What one chose and then no longer sees, because one looks for something else, is still chosen. The bar says so before
/// "Remove" takes it along.
#[test]
fn the_bar_says_how_many_chosen_skills_a_search_hides() {
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        for name in ["deploy", "letters", "tables"] {
            cookbook::put(data, name, "What it is for");
        }
    });
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned())));
    s.press("#settings");
    s.press("#to-connections");
    s.until("the skills", |s| !s.all("#skills").is_empty());
    s.press("#skills");
    s.until("what is known of them", |s| s.says(".skill").contains("Today"));
    let row = |s: &Screen, name: &str| {
        let all = s.all(".skill");
        all.into_iter().find(|it| s.window.ui.text_content(s.part(*it, ".skill-name")) == name).unwrap()
    };
    for name in ["deploy", "letters"] {
        let at = row(&s, name);
        s.over(at);
        s.run(200.0);
        let at = s.part(at, ".mail-box");
        s.press_with(at, PointerButton::Primary);
    }
    s.press("#find-skills");
    s.types("letters");
    s.run(300.0);
    assert_eq!(s.each(".skill .skill-name"), ["letters"]);
    assert!(s.says(".centre-picked").starts_with("2 selected, 1 not visible"), "{}", s.says(".centre-picked"));
    s.press("#find-skills");
    s.takes_all();
    s.backspace();
    s.run(500.0);
    assert!(!s.says(".centre-picked").contains("not visible"), "{}", s.says(".centre-picked"));
}
