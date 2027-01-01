//! Somebody who has everything: ten agents and fourteen accounts of them, thirty models, four computers and twelve services,
//! with long names. Nothing is said twice, nothing is cut that has room, and each column has one edge.
//! `NOVA_PICTURES=<folder>`, run with `--ignored`.

use nova_desk::services::{self, Way};
use nova_desk::{HERE, InList};
use nova_model::health::{Span, Used};
use nova_model::servers::{Login, Reach, Works};
use nova_model::{DoAccount, Down, Kind, Pick, Row, Server, ServerId, Thing, ThingId, Workspace, WorkspaceId};
use serde_json::json;
use stencil_ui::{Key, Modifiers, NodeId};

use crate::crowd::elsewhere;
use crate::tests::Screen;

const SIZES: [(f32, f32); 3] = [(1440.0, 900.0), (860.0, 700.0), (480.0, 900.0)];
const WORK: &str = "Work at the harbour office";
/// Nobody is signed in to the last one.
const CLAUDE: [&str; 4] = [WORK, "Studio", "Lessons on Saturday", "Home"];
const CODEX: [&str; 2] = ["Work", "Home"];
const QWEN: &str = "OpenRouter / Qwen 4 Coder Instruct with a very long context";

fn agents() -> serde_json::Value {
    let all: [(&str, &str, &[&str]); 10] = [
        (
            "claude",
            "Claude Code",
            &["Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5", "Opus 5.5", "Opus 5", "Sonnet 5.5", "Haiku 4.5"],
        ),
        ("codex", "Codex", &["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna", "GPT-6.1 Sol"]),
        ("devin", "Devin", &["SWE-2", "SWE-2 Flash"]),
        ("antigravity", "Antigravity", &["Gemini 4 Neon", "Gemini 4 Carbon", "Gemini Helium"]),
        ("grok", "Grok Build", &["Grok 4.7", "Grok 4.6"]),
        ("copilot", "GitHub Copilot", &["Opus 5.6", "GPT-6.3 Astra"]),
        ("cursor", "Cursor", &["Composer 3", "Composer 2"]),
        ("opencode", "OpenCode", &[QWEN, "OpenRouter / Kimi K3", "OpenRouter / GLM 5"]),
        ("qwen", "Qwen Code", &["Qwen 4", "Qwen 4 Coder"]),
        ("droid", "Factory Droid", &["Droid Core"]),
    ];
    let one = |(name, label, models): (&str, &str, &[&str])| {
        let models: Vec<_> =
            models.iter().map(|it| json!({"name": it, "efforts": ["low", "medium", "high"]})).collect();
        let several = matches!(name, "claude" | "codex");
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": name != "cursor", "models": models,
            "accounts": several})
    };
    all.map(one).into()
}

fn signs_in(s: &mut Screen, agent: &str, id: &str) {
    let new = |s: &mut Screen| {
        let it = DoAccount::New { agent: agent.into(), account: id.into() };
        s.window.nova.act(|d| d.do_account(0, it));
    };
    new(s);
    let home = s.folder().join(format!("accounts/{agent}-{id}"));
    s.until("its folder", |_| home.exists());
    std::fs::write(home.join("in"), "").unwrap();
    new(s);
    s.until("signed in", |s| is_in(s, agent, id) == Some(true));
}

fn is_in(s: &Screen, agent: &str, id: &str) -> Option<bool> {
    s.window.nova.desk.accounts(0, agent)?.get(id)?.signed_in
}

pub fn server(service: &services::Service) -> Option<Server> {
    let Way::At(url) = service.way else { return None };
    Some(Server {
        id: ServerId::new(),
        rev: 1,
        name: service.key.into(),
        reach: Reach::Address(url.into()),
        keys: vec![],
        login: Some(Login::Saved),
        on: true,
        not_in: vec![],
        works: Works::Yes,
        tools: vec![],
        mail: None,
        agents: false,
        inbox: false,
        thinks: false,
        writes: service.key == "linear",
        presses: false,
        apart: false,
        brings: vec![],
        trying: None,
        loading: false,
        made: 1,
    })
}

fn everybody() -> Screen {
    everybody_and(|_| ())
}

/// The same, with what else lies there before Nova starts.
pub fn everybody_and(before: impl FnOnce(&std::path::Path)) -> Screen {
    let mut s = Screen::with(|data| {
        before(data);
        std::fs::create_dir(data.join("accounts")).unwrap();
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), agents().to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 9 && all.iter().all(|it| !it.silent()))
    });
    for (agent, names) in [("claude", &CLAUDE[..]), ("codex", &CODEX)] {
        for (n, name) in names.iter().enumerate() {
            let id = if n == 0 { String::new() } else { (n + 1).to_string() };
            if n > 0 {
                signs_in(&mut s, agent, &id);
            }
            if n == 3 {
                std::fs::remove_file(s.folder().join(format!("accounts/{agent}-{id}/in"))).unwrap();
            }
            let it = DoAccount::Name { agent: agent.into(), account: id, name: (*name).into() };
            s.window.nova.act(|d| d.do_account(0, it));
        }
    }
    s.until("the last one is out", |s| is_in(s, "claude", "4") == Some(false));
    let now = s.window.nova.desk.now();
    let mut space = Workspace::new(WorkspaceId::new(), "Harbour".into(), None, now);
    space.rev = 1;
    let used = [
        ("codex", "GPT-6.2 Sol"),
        ("opencode", QWEN),
        ("copilot", "Opus 5.6"),
        ("antigravity", "Gemini Helium"),
        ("grok", "Grok 4.6"),
    ];
    let thread = |(n, (agent, model)): (usize, &(&str, &str))| {
        let pick = Pick { agent: (*agent).into(), model: Some((*model).into()), effort: None };
        let ago = now - 60_000 * (n as i64 + 1);
        let mut it =
            Thing::new(ThingId::new(), space.id, Kind::Thread { pick: Some(pick) }, format!("Letter {n}"), ago);
        it.rev = 1;
        Row::Thing(it)
    };
    let mut rows = vec![Row::Workspace(space.clone())];
    rows.extend(used.iter().enumerate().map(thread));
    rows.extend(services::all().filter_map(server).take(12).map(Row::Server));
    s.window.nova.act(|d| {
        elsewhere(d, "studio", "Studio with the two large screens", false, 0..3, 3, now);
        elsewhere(d, "laptop", "Travel laptop of the whole family", true, 3..6, 3, now);
        elsewhere(d, "shop", "Shop", false, 6..9, 3, now);
        d.hear(HERE, Down::Rows { rev: 0, rows, anew: false });
    });
    s.run(200.0);
    s
}

/// What is used of six plans, three of one maker.
pub fn plans(s: &mut Screen) {
    let now = s.window.nova.desk.now();
    let span = |minutes, percent, hours: i64| Span {
        minutes: Some(minutes),
        model: String::new(),
        percent,
        until: Some(now + hours * 3_600_000 + 60_000),
    };
    let all = [
        ("claude", "max", 34, 61),
        ("claude@2", "pro", 92, 40),
        ("claude@3", "pro", 5, 12),
        ("codex", "plus", 12, 71),
        ("antigravity", "pro", 48, 20),
        ("grok", "", 3, 9),
    ];
    let all = all.map(|(agent, plan, day, week)| Used {
        agent: agent.into(),
        at: now,
        spans: vec![span(300, day, 3), span(10_080, week, 60)],
        plan: plan.into(),
        ..Used::default()
    });
    s.window.nova.act(|d| d.hear(HERE, Down::Plans(all.into())));
    s.run(200.0);
}

fn size(s: &mut Screen, (wide, high): (f32, f32)) {
    s.window.ui.set_viewport(wide, high, 1.0);
    s.run(400.0);
}

/// All of these begin at one edge, and there are so many.
fn one_edge(s: &mut Screen, what: &str, many: usize) {
    let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)[0]).collect();
    assert_eq!(all.len(), many, "{what}");
    assert!(all.iter().all(|it| (it - all[0]).abs() < 0.6), "{what}: {all:?}");
}

fn whole(s: &mut Screen, what: &str) {
    let all = s.all(what);
    assert!(!all.is_empty(), "{what}");
    for it in all {
        let (room, words) = (s.window.ui.box_size(it).w, s.window.ui.scroll_size(it).w);
        assert!(words <= room + 0.6, "{}: {words} in {room}", s.window.ui.text_content(it));
    }
}

fn reached_by_key(s: &mut Screen, what: &str) {
    for it in s.all(what) {
        s.window.ui.focus(it);
        assert_eq!(s.window.ui.focused(), Some(it), "{}", s.window.ui.text_content(it));
    }
}

fn connections(s: &mut Screen) {
    s.press("#connections");
    s.until("all of it", |s| s.all("[id^=\"program-\"]").len() == 10 && !s.all("#computer-3").is_empty());
    s.run(300.0);
}

fn kind(s: &Screen, name: &str) -> NodeId {
    s.one(&format!(".shop [role=\"group\"][aria-label=\"{name}\"]"))
}

#[test]
fn ten_agents_say_who_works_and_name_their_accounts_in_one_line() {
    let mut s = everybody();
    connections(&mut s);
    // With other computers of one's own the agents stand under where they work, and all of them are in the list.
    let says = s.each("[id^=\"program-\"]").join("\n");
    assert!(!says.contains("Signed in"), "the tick says it: {says}");
    // Who needs it stands on top with its button, and that says it. Whoever hears the page has it in the label.
    assert_eq!((says.matches("Not signed in").count(), s.all("[id^=\"need-program-\"]").len()), (0, 1), "{says}");
    let labels = s
        .all(".shop-line[id^=\"program-\"], .shop-need[id^=\"need-program-\"]")
        .into_iter()
        .filter_map(|it| s.window.ui.attr(it, "aria-label"));
    let labels: Vec<_> = labels.map(|it| it.text().unwrap().into_owned()).collect();
    assert_eq!(labels.iter().filter(|it| it.contains(", not signed in, needs you")).count(), 1, "{labels:?}");
    assert_eq!((says.matches("Claude Code").count(), says.matches("Codex").count()), (1, 1), "{says}");
    // The line has only what is unusual. Whose accounts they are is heard, and read where it is open.
    assert!(labels.iter().any(|it| it.contains(&format!("{WORK}, 3 more accounts, 1 signed out"))), "{labels:?}");
    assert!(labels.iter().any(|it| it.contains("Work, 1 more account")), "{labels:?}");
    let heard = s.window.ui.attr(s.one("#program-2"), "aria-label").unwrap().text().unwrap().into_owned();
    assert!(heard.contains(", signed in"), "who does not see the tick hears it: {heard}");
    for at in SIZES {
        size(&mut s, at);
        one_edge(&mut s, "[id^=\"program-\"] b", 10);
        one_edge(&mut s, ":is(.shop-line[id^=\"program-\"], .shop-need[id^=\"need-program-\"]) .shop-sign", 10);
        whole(&mut s, "[id^=\"program-\"] b");
    }
    size(&mut s, SIZES[0]);
    whole(&mut s, "[id^=\"program-\"] span");
    reached_by_key(&mut s, ".shop-line[id^=\"program-\"], [id^=\"need-program-\"] button");
}

#[test]
fn thirty_models_begin_with_the_ones_i_use_and_each_stands_once() {
    let mut s = everybody();
    s.until("a model", |s| !s.all(".model").is_empty());
    s.press(".model");
    s.run(400.0);
    let c = s.window.nova.desk.choosing().unwrap().clone();
    let rows = c.rows();
    // On top the one in use and those used last, each with its program where another one has the same.
    let last: Vec<_> = rows.iter().filter_map(|it| if let InList::Last(i) = it { Some(*i) } else { None }).collect();
    assert_eq!((last.len(), c.chosen), (3, Some(last[0])), "{:?}", s.each(".model-row"));
    let twice: Vec<_> = last.iter().map(|i| c.title_alone(*i)).filter(|it| it.starts_with("Opus 5.6")).collect();
    assert_eq!(twice, ["Opus 5.6, Claude Code"], "another program has the same");
    // Then each program in one line with its account, and what the first of them offers.
    let lines = s.each(".models-provider");
    assert!(lines[0].contains("Claude Code") && lines[0].contains(WORK), "{lines:?}");
    assert!(lines[1].contains("Codex") && lines[1].contains("Work"), "{lines:?}");
    assert!(lines.iter().all(|it| !it.starts_with("Cursor") || it.contains("not signed in")), "{lines:?}");
    let all: Vec<_> = rows.iter().filter_map(|it| if let InList::Model(i) = it { Some(*i) } else { None }).collect();
    let once: std::collections::HashSet<_> = all.iter().collect();
    assert_eq!(once.len(), all.len());
    assert!(!all.is_empty() && all.iter().all(|i| c.all[*i].agent == "claude"), "only one is open");

    // With the keys from the first to the last, and none moves when another is chosen.
    let steps = rows.iter().filter(|it| !matches!(it, InList::Head(_)));
    let mut lit = vec![];
    for _ in steps.clone() {
        lit.push(s.window.nova.desk.choosing().unwrap().at().unwrap());
        s.key(Key::Down, Modifiers::default());
        s.run(16.0);
    }
    assert_eq!(lit.iter().collect::<Vec<_>>(), steps.collect::<Vec<_>>());
    s.window.nova.act(|d| d.take_model(all[2]));
    s.run(200.0);
    assert_eq!(s.window.nova.desk.choosing().unwrap().rows(), rows);

    for at in &SIZES[..2] {
        size(&mut s, *at);
        one_edge(&mut s, ".models-provider", lines.len());
        one_edge(&mut s, ".models-its .model-one", all.len());
    }
    s.types("qwen context");
    s.run(200.0);
    assert_eq!(s.each(".model-row").len(), 1, "{:?}", s.each(".model-row"));
}

#[test]
fn many_plans_have_one_number_each_and_one_name_for_each_maker() {
    let mut s = everybody();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    plans(&mut s);
    let numbers = "[id^=\"says-plan-\"]";
    let says: Vec<_> = s.each(numbers).iter().map(|it| it.trim().to_owned()).collect();
    assert_eq!(says, ["5 h48%", "Week61%", "Week71%", "Week9%"], "the fullest of each");
    let heard = s.window.ui.attr(s.one("#says-plan-claude"), "aria-label").unwrap().text().unwrap().into_owned();
    assert_eq!(heard, "Claude Code, 34% of 5 hours used, 61% of week used");
    for at in &SIZES[..2] {
        size(&mut s, *at);
        let foot = s.rect(s.one("#foot-says"));
        for it in s.all(numbers) {
            let [x, y, w, _] = s.rect(it);
            assert!((y - foot[1]).abs() < 1.0 && x >= foot[0] - 0.6 && x + w <= foot[0] + foot[2] + 0.6, "at {at:?}");
        }
    }

    size(&mut s, SIZES[0]);
    let number = s.one("#says-plan-claude");
    s.over(number);
    s.run(400.0);
    let card = s.each(".foot-card p");
    // The one in use with both of its stretches, and a line for each other one.
    assert_eq!(card.len(), 5, "{card:?}");
    assert_eq!(card[0], format!("Claude Code, {WORK}Max"));
    assert_eq!(card[3..], ["Studio5 h 92%", "Lessons on SaturdayWeek 12%"]);
    let [left, _, room, _] = s.rect(s.one(".foot-card"));
    for it in s.all(".foot-card p > *, .foot-card .foot-line") {
        let [x, _, w, _] = s.rect(it);
        let says = s.window.ui.text_content(it);
        assert!(x >= left && x + w <= left + room - 8.0, "{says:?} ends at {} in a card to {}", x + w, left + room);
    }
    s.over_nothing();

    s.press("#says-memory");
    s.press("#activity-plans");
    s.run(400.0);
    // The engine may have said meanwhile what it knows of them, which is nothing.
    plans(&mut s);
    let says = s.says("#activity");
    for name in ["Claude Code", "Codex", "Antigravity", "Grok Build"] {
        assert_eq!(says.matches(name).count(), 1, "{name} in {says}");
    }
    one_edge(&mut s, "#activity h3 > .foot-named", 6);
    one_edge(&mut s, "#activity .foot-meter", 12);
}

#[test]
fn twelve_services_and_four_computers_say_only_what_is_unusual() {
    let mut s = everybody();
    connections(&mut s);
    let says = s.says(".shop");
    assert!(!says.contains("Awake"), "the tick says it: {says}");
    assert_eq!(says.matches("Agents may change things").count(), 1, "{says}");
    assert_eq!(says.matches("Linear").count(), 1, "what one has is not offered once more: {says}");
    let computers = "#this-computer b, [id^=\"computer-\"] b";
    for at in SIZES {
        size(&mut s, at);
        one_edge(&mut s, "[id^=\"server-\"] b", 12);
        one_edge(&mut s, "[id^=\"server-\"] .shop-sign", 12);
        one_edge(&mut s, computers, 4);
        whole(&mut s, "[id^=\"server-\"] b");
        let [left, _, room, _] = s.rect(s.one(".shop-yours"));
        let [other, _, side, _] = s.rect(s.one(".shop-side"));
        for it in s.all(".shop-line, .shop-need, .shop-need .act") {
            let [x, _, w, _] = s.rect(it);
            let (left, room) = if s.window.ui.matches(it, ".shop-side *") { (other, side) } else { (left, room) };
            assert!(x >= left && x + w <= left + room, "at {at:?}: {}", s.window.ui.text_content(it));
        }
    }
    // A name that is longer than the left side ends softly there, and is whole where that computer is open.
    size(&mut s, SIZES[0]);
    s.opens("#computer-1");
    assert_eq!(s.says(".shop-of h2"), "Studio with the two large screens");
    whole(&mut s, ".shop-of h2");
    reached_by_key(&mut s, "[id^=\"server-\"], #this-computer, [id^=\"computer-\"]");
}

/// Brings the first of these to the upper edge of what scrolls.
fn to(s: &mut Screen, what: &str) {
    let it = s.all(what)[0];
    s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Start);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_ten_agents() {
    let mut s = everybody();
    connections(&mut s);
    for at in SIZES {
        size(&mut s, at);
        to(&mut s, ".shop [aria-label=\"Agents\"], .plugs [aria-label=\"Works here\"]");
        s.shots("plenty-agents", &[at], 400.0);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_thirty_models() {
    let mut s = everybody();
    s.until("a model", |s| !s.all(".model").is_empty());
    for at in SIZES {
        size(&mut s, at);
        s.press(".model");
        s.shots("plenty-models", &[at], 600.0);
        s.types("qwen");
        s.shots("plenty-models-found", &[at], 400.0);
        s.window.nova.shut();
        s.run(300.0);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_many_plans_at_the_foot() {
    let mut s = everybody();
    s.until("the computer was looked at", |s| !s.all("#says-memory").is_empty());
    for at in SIZES {
        size(&mut s, at);
        plans(&mut s);
        let number = s.one("#says-plan-claude");
        s.over(number);
        s.shots("plenty-plan-card", &[at], 600.0);
        s.over_nothing();
        s.press("#says-plan-claude");
        s.shots("plenty-plan-sheet", &[at], 600.0);
        s.window.nova.shut();
        s.run(300.0);
    }
    // In the narrow window the memory has no room at the foot, so it is opened in the wide one.
    size(&mut s, SIZES[0]);
    s.press("#says-memory");
    for tab in ["plans", "memory", "disk"] {
        s.press(&format!("#activity-{tab}"));
        s.shots(&format!("plenty-sheet-{tab}"), &SIZES, 900.0);
        size(&mut s, SIZES[0]);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_twelve_services_and_four_computers() {
    let mut s = everybody();
    connections(&mut s);
    for at in SIZES {
        size(&mut s, at);
        for (name, of) in [("services", "Services"), ("computers", "Computers")] {
            to(&mut s, &format!(".shop [aria-label=\"{of}\"]"));
            s.shots(&format!("plenty-{name}"), &[at], 400.0);
        }
    }
}
