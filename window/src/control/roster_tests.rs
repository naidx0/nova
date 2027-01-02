//! The one page for agents: a row for each, and under the one that was pressed all that one can do about it.

use nova_desk::HERE;
use nova_model::{AgentInfo, DoAccount, Down, Rights, health::Used};
use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::connected;
use crate::plenty::{is_in, signs_in};
use crate::tests::Screen;
use crate::usage::tests::plan;

/// All seven as they are: two can have several accounts, and two take the plans of others.
pub fn seven() -> Screen {
    seven_and(None)
}

/// And one more that this computer has.
fn seven_and(more: Option<Value>) -> Screen {
    let one = |name: &str, label: &str, models: &[&str], more: Value| {
        let models: Vec<_> = models.iter().map(|it| json!({"name": it, "efforts": ["low", "high"]})).collect();
        let mut it = json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models,
            "sign_in": format!("echo login {name}")});
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        it
    };
    let mut all = vec![
        one("claude", "Claude Code", &["Opus 5.6", "Sonnet 5.6"], json!({"accounts": true})),
        one("codex", "Codex", &["GPT-6.3 Astra"], json!({"accounts": true, "newer": "1.1.0"})),
        one("antigravity", "Antigravity", &["Gemini 4 Neon"], json!({"accounts": false})),
        one("grok", "Grok Build", &[], json!({"accounts": false, "signed_in": false})),
        one("devin", "Devin", &[], json!({"accounts": false, "version": null, "signed_in": null})),
        one(
            "omp",
            "OMP",
            &["openai-codex/gpt-6.2", "xai-oauth/grok-4.7"],
            json!({"accounts": false, "can": {"holds_auto": false, "signs_out": false}}),
        ),
        one(
            "opencode",
            "OpenCode",
            &["Big Pickle"],
            json!({"accounts": false, "signed_in": null, "works_without_sign_in": true, "says_who": false, "can": {"signs_out": false}}),
        ),
    ];
    all.extend(more);
    let mut s = Screen::with(|data| {
        for it in ["absent", "only-those"] {
            std::fs::write(data.join(it), "").unwrap();
        }
        std::fs::create_dir(data.join("accounts")).unwrap();
        std::fs::write(data.join("agents.json"), json!(all).to_string()).unwrap();
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.iter().all(|it| !it.silent())));
    for id in ["2", "3"] {
        signs_in(&mut s, "claude", id);
    }
    std::fs::remove_file(s.folder().join("accounts/claude-3/in")).unwrap();
    for (id, name) in [("", "Work"), ("2", "Studio"), ("3", "Old")] {
        let it = DoAccount::Name { agent: "claude".into(), account: id.into(), name: name.into() };
        s.window.nova.act(|d| d.do_account(0, it));
    }
    s.until("the last one is out", |s| is_in(s, "claude", "3") == Some(false));
    s.run(300.0);
    plans(&mut s);
    s
}

pub fn plans(s: &mut Screen) {
    let now = s.window.nova.desk.now();
    let all: Vec<Used> = vec![
        plan(now, "claude", "max", 34, 61),
        plan(now, "claude@2", "pro", 12, 40),
        plan(now, "codex", "pro", 3, 8),
        plan(now, "antigravity", "", 0, 20),
    ];
    s.window.nova.desk.hear(HERE, Down::Plans(all));
    s.run(300.0);
}

/// The page, as the model list and the first start lead there.
pub fn page(s: &mut Screen) {
    connected::all_agents(&mut s.window.nova);
    s.run(500.0);
    s.one("#open-agents");
}

/// Each agent that one has and that needs nobody, and what its row on that page says behind its name, wherever one is.
pub(super) fn lines(s: &Screen) -> Vec<(connected::Line, String)> {
    let nova = &s.window.nova;
    let page = nova.see::<super::Links>().0.borrow();
    let (have, _) = super::shop::agents(&nova.desk, &page);
    let rest = have.into_iter().filter(|row| !page.needs.contains(&super::At::Connected(*row)));
    let one = |row| {
        let it = connected::line(nova, &page, row);
        let beside = super::roster::beside(&nova.desk, &page, row, &it);
        (it, beside)
    };
    rest.map(one).collect()
}

/// How many of them there are.
pub fn many(s: &Screen) -> usize {
    lines(s).len()
}

/// The page Connections, and what the one for agents says of each.
pub fn with_agents(s: &Screen) -> String {
    let all = lines(s).into_iter().map(|(it, beside)| format!("\n{} {beside}", it.name)).collect::<String>();
    s.says(".shop-side") + &all
}

/// Opens it, or closes it.
fn press(s: &mut Screen, label: &str) {
    let it = row(s, label);
    s.press(&format!("#{it}"));
    s.run(400.0);
}

/// The id of the row of this name.
fn row(s: &Screen, label: &str) -> String {
    let all = s.all(".roster-name");
    let it = all.into_iter().find(|it| s.window.ui.text_content(*it).trim() == label);
    let it = it.unwrap_or_else(|| panic!("no {label} in {}", s.text()));
    let it = s.window.ui.closest(it, "button").unwrap();
    s.window.ui.attr(it, "id").unwrap().text().unwrap().into_owned()
}

fn part(s: &Screen, label: &str) -> String {
    format!("#open-{}", row(s, label))
}

fn end(s: &Screen, label: &str) -> String {
    s.says(&format!("#need-{} .roster-end", row(s, label)))
}

fn ready() -> Screen {
    let mut s = seven();
    page(&mut s);
    answered(&mut s);
    plans(&mut s);
    s
}

#[test]
fn each_agent_has_one_row_and_says_what_it_needs_or_what_is_left() {
    let s = ready();
    assert_eq!(s.says("#open-agents h2"), "Agents");
    let names = s.each(".roster-name");
    assert_eq!(names[..6], ["Claude Code", "Codex", "Antigravity", "Grok Build", "OMP", "OpenCode"]);
    // The account in use in grey, and of OMP whose plans it has.
    let whose = |label: &str| s.says(&format!("#{} .roster-whose", row(&s, label)));
    assert_eq!((whose("Claude Code"), whose("OMP")), ("Work".into(), "ChatGPT and SuperGrok".into()));
    // The stretch that is the nearest to its end, and when it resets.
    let left = end(&s, "Claude Code");
    assert!(left.starts_with("39% left") && left.contains("resets "), "{left}");
    assert_eq!(end(&s, "Grok Build"), "Sign in");
    assert_eq!(end(&s, "Codex"), "Update", "never both");
    assert_eq!(end(&s, "OpenCode"), "", "its free models need nobody");
    assert_eq!(s.all(".roster-part").len(), 0, "at rest none of them is open");
}

#[test]
fn a_press_unrolls_one_agent_under_its_row_and_the_rows_above_stand_still() {
    let mut s = ready();
    let at = |s: &mut Screen, label: &str| {
        let it = row(s, label);
        s.rect(s.one(&format!("#{it}")))[1]
    };
    let before = [at(&mut s, "Claude Code"), at(&mut s, "Codex"), at(&mut s, "Antigravity")];
    press(&mut s, "Antigravity");
    let open = part(&s, "Antigravity");
    assert_eq!([at(&mut s, "Claude Code"), at(&mut s, "Codex"), at(&mut s, "Antigravity")], before);
    let (part_at, below) = (s.rect(s.one(&open)), at(&mut s, "Grok Build"));
    assert!(part_at[1] > before[2] && below >= part_at[1] + part_at[3] - 1.0, "it stands between the two");
    assert!(s.says(&open).contains("One account at a time"), "{}", s.says(&open));
    press(&mut s, "Codex");
    assert_eq!(s.all(".roster-part").len(), 1, "one at a time");
    s.one(&part(&s, "Codex"));
    // Escape folds it first, and only then leaves the page.
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert!(s.all(".roster-part").is_empty() && !s.all("#open-agents").is_empty());
    press(&mut s, "Codex");
    s.press("#shop-shut");
    s.run(400.0);
    assert!(s.all("#open-agents").is_empty(), "the arrow leaves at once");
}

#[test]
fn several_accounts_stand_one_under_the_other_and_one_press_changes_which_is_used() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    let open = part(&s, "Claude Code");
    assert_eq!(s.each(&format!("{open} .seat b")), ["Work", "Studio", "Old"]);
    let says = s.each(&format!("{open} .seat"));
    assert!(says[0].contains("Max") && says[0].contains("39% left"), "{says:?}");
    assert!(says[1].contains("Pro") && says[1].contains("60% left"), "{says:?}");
    assert!(says[2].contains("Sign in"), "{says:?}");
    assert_eq!(s.all(&format!("{open} .seat [data-does=\"use\"]")).len(), 1, "only who is in and not in use");
    s.one(&format!("{open} [data-does=\"new-account\"]"));
    s.press(&format!("{open} [data-does=\"use\"]"));
    s.run(300.0);
    assert_eq!(s.window.nova.desk.accounts(0, "claude").unwrap().uses, "2");
    // So it is in the engine, also for the sessions that are open (`accounts::resolve`).
    assert!(s.text().contains("Studio is used from the next message on"), "{}", s.text());
}

#[test]
fn model_and_effort_open_the_list_of_the_box_where_one_pressed() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    let open = part(&s, "Claude Code");
    let was = crate::float::at_press_tests::presses(&mut s, &format!("{open} [data-does=\"model\"]"));
    s.run(400.0);
    assert!(!s.all(".models").is_empty(), "{}", s.text());
    crate::float::at_press_tests::stands_at(&mut s, &was);
}

#[test]
fn what_agents_lack_and_who_is_not_here_stands_at_the_end_of_the_page() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = ready();
    let heads = s.each("#open-agents h3");
    let for_all = ["Agent permissions", "All agents"];
    assert_eq!(heads, [&["Add agent", "Add provider"][..], &for_all].concat(), "no other head");
    assert_eq!(end(&s, "Devin"), "Install");
    // Where one adds a provider, without opening anything.
    assert_eq!(s.each("[data-does=\"provider\"]"), ["Add", "Add"]);
    let says = ["OMPWorks with many providers", "OpenCodeWorks with many providers"];
    assert_eq!(s.each(".roster-still"), says, "two names of agents alone leave one to guess");
    press(&mut s, "OMP");
    let open = part(&s, "OMP");
    assert_eq!(s.each(&format!("{open} .seat b")), ["ChatGPT", "SuperGrok"]);
    s.press(&format!("{open} [data-does=\"add-provider\"]"));
    s.run(300.0);
    let menu = s.each(".pop .mi");
    assert!(menu.iter().any(|it| it.contains("OpenRouter")), "{menu:?}");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    press(&mut s, "OpenCode");
    let open = part(&s, "OpenCode");
    s.press(&format!("{open} [data-does=\"add-provider\"]"));
    s.run(300.0);
    let first = crate::terminal::tests::first(&s);
    assert!(first.iter().any(|it| it.contains("login opencode")), "its own sign-in: {first:?}");
}

/// Who is signed out has "Remove" here. It stood behind its dots among the plans.
#[test]
fn whoever_is_signed_out_can_be_removed_here_too() {
    let mut s = ready();
    press(&mut s, "Grok Build");
    let open = part(&s, "Grok Build");
    assert_eq!(end(&s, "Grok Build"), "Sign in");
    assert!(s.each(&format!("{open} .roster-rest .act")).contains(&"Remove".into()), "{}", s.says(&open));
}

/// The folder of an agent, or of each of its accounts, stood behind the dots among the plans.
#[test]
fn the_folder_of_an_account_and_of_an_agent_opens_from_here() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    dots_of(&mut s, "Claude Code", "Studio");
    s.choose("Show in folder");
    let shows =
        |at: std::path::PathBuf| [format!("show {}", at.components().collect::<std::path::PathBuf>().display())];
    assert_eq!(s.window.nova.went, shows(s.folder().join("accounts/claude-2")));
    s.window.nova.went.clear();
    // One that has one sign-in keeps what it knows where its program does.
    let mut all = s.window.nova.desk.agents_at(0).unwrap().to_vec();
    all.iter_mut().find(|it| it.name == "antigravity").unwrap().kept = "/made-up/antigravity".into();
    crate::usage::tests::said_agents(&mut s, all);
    press(&mut s, "Antigravity");
    let open = part(&s, "Antigravity");
    s.press(&format!("{open} [data-does=more]"));
    s.choose("Show in folder");
    assert_eq!(s.window.nova.went, shows("/made-up/antigravity".into()));
}

/// The engine says this of one of them from now on, also when it is asked again.
fn changes(s: &mut Screen, agent: &str, more: &[(&str, &str)]) {
    let file = s.folder().join("agents.json");
    let mut told: Vec<Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let it = told.iter_mut().find(|it| it["name"] == agent).unwrap();
    more.iter().for_each(|(key, says)| it[*key] = json!(says));
    std::fs::write(&file, json!(told).to_string()).unwrap();
    let mut all = s.window.nova.desk.agents_at(0).unwrap().to_vec();
    let it = all.iter_mut().find(|it| it.name == agent).unwrap();
    for (key, says) in more {
        *(if *key == "stuck" { &mut it.stuck } else { &mut it.newer }) = (*says).into();
    }
    crate::usage::tests::said_agents(s, all);
}

/// As who goes by keys presses it.
fn by_key(s: &mut Screen, what: &str) {
    let it = s.one(what);
    s.window.ui.focus(it);
    s.run(50.0);
    s.key(Key::Enter, Modifiers::default());
}

/// What the part of this one says of each computer. It is open from then on.
fn computers(s: &mut Screen, label: &str) -> Vec<String> {
    let open = part(s, label);
    if s.all(&open).is_empty() {
        press(s, label);
    }
    s.each(&format!("{open} :is([aria-label=\"Computers\"], [aria-label=\"Version\"]) .seat"))
}

fn title(s: &Screen, it: NodeId) -> String {
    s.window.ui.attr(it, "title").and_then(|it| it.text().map(Into::into)).unwrap_or_default()
}

/// The plans that were asked for are here. What a test says of them stays from then on.
fn answered(s: &mut Screen) {
    s.until("the plans were said", |s| s.window.nova.desk.seats().plans.iter().all(|it| !it.asks));
}

/// The dots of this account of an agent whose part is open.
fn dots_of(s: &mut Screen, agent: &str, name: &str) {
    let seats = s.all(&format!("{} .seat", part(s, agent)));
    let it = seats.into_iter().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap();
    let dots = s.part(it, "[data-does=dots]");
    s.press_with(dots, PointerButton::Primary);
    s.run(300.0);
}

#[test]
fn an_account_gets_another_name_from_here() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    dots_of(&mut s, "Claude Code", "Studio");
    s.choose("Rename");
    s.run(400.0);
    assert_eq!(s.all("#account-name").len(), 1, "one writes at once");
    s.key(Key::Char('a'), Modifiers { primary: true, ..Modifiers::default() });
    s.types("Lessons");
    s.key(Key::Enter, Modifiers::default());
    let open = part(&s, "Claude Code");
    s.until("its new name", |s| s.says(&open).contains("Lessons") && !s.says(&open).contains("Studio"));
}

/// A sign-in can be worth nothing while its program still says that somebody is in.
#[test]
fn all_that_one_does_with_an_account_is_behind_its_dots() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    let offers = |s: &mut Screen, name: &str| {
        dots_of(s, "Claude Code", name);
        let all = s.each(".pop:not(.closing) [role=\"menuitem\"]");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        all
    };
    assert_eq!(offers(&mut s, "Studio"), ["Rename", "Show in folder", "Sign in again", "Sign out", "Remove account"]);
    assert_eq!(offers(&mut s, "Old"), ["Rename", "Show in folder", "Remove account"], "its row has \"Sign in\"");
}

/// It is gone at once, and one press brings it back.
#[test]
fn an_agent_that_is_removed_comes_back_with_one_press() {
    let mut s = ready();
    press(&mut s, "Antigravity");
    let open = part(&s, "Antigravity");
    s.press(&format!("{open} [data-does=remove]"));
    s.until("it can be undone", |s| s.window.nova.way().is_some());
    s.until("it stands with those to add", |s| end(s, "Antigravity") == "Add");
    let (_, undoes) = s.window.nova.way().unwrap();
    undoes(&mut s.window.nova);
    s.until("it is back", |s| end(s, "Antigravity") != "Add");
}

/// Another computer with these agents, each with its version and with a newer one where there is any.
fn beside(s: &mut Screen, link: &str, name: &str, agents: &[(&str, &str, Option<&str>, &str)]) {
    let one = |(name, label, version, newer): &(&str, &str, Option<&str>, &str)| there(name, label, *version, newer);
    beside_with(s, link, name, Some(agents.iter().map(one).collect()));
}

fn there(name: &str, label: &str, version: Option<&str>, newer: &str) -> AgentInfo {
    AgentInfo {
        name: name.into(),
        label: label.into(),
        version: version.map(Into::into),
        signed_in: Some(true),
        newer: newer.into(),
        ..AgentInfo::default()
    }
}

/// The same with all that it says of them. Nothing: it has not said yet whom it has.
fn beside_with(s: &mut Screen, link: &str, name: &str, agents: Option<Vec<AgentInfo>>) {
    use nova_desk::Out;
    use nova_model::{Get, Got, Up};
    let now = s.window.nova.desk.now();
    let d = &mut s.window.nova.desk;
    crate::crowd::elsewhere(d, link, name, false, 0..1, 1, now);
    let asks = |out: Out| match out {
        Out::Say { road, up: Up::Get { id, get: Get::Agents } } if road == link => Some(id),
        _ => None,
    };
    let ids: Vec<_> = d.take().into_iter().filter_map(asks).collect();
    for (id, all) in ids.into_iter().zip(agents.iter().cycle()) {
        d.hear(link, Down::Got { id, got: Ok(Got::Agents(all.clone())) });
    }
    s.run(300.0);
}

#[test]
fn each_computer_stands_in_the_part_with_its_version() {
    let mut s = ready();
    beside(&mut s, "desk", "Desk", &[("codex", "Codex", Some("0.9.0"), "1.1.0"), ("claude", "Claude Code", None, "")]);
    press(&mut s, "Codex");
    let open = part(&s, "Codex");
    let all = s.each(&format!("{open} [aria-label=\"Computers\"] .seat"));
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all[0].contains("1.0.0") && all[1].contains("Desk") && all[1].contains("0.9.0"), "{all:?}");
    press(&mut s, "Claude Code");
    let open = part(&s, "Claude Code");
    let says = s.says(&format!("{open} [aria-label=\"Computers\"]"));
    assert!(says.contains("Not installed") && says.contains("Install it in Nova on Desk"), "{says}");
}

/// The computers that were asked for the newer one of this agent since the last time.
fn renewed(s: &mut Screen, agent: &str) -> usize {
    use nova_model::{Get, Up};
    let is = |up: &Up| matches!(up, Up::Get { get: Get::Renew(it), .. } if it == agent);
    let many = s.window.nova.asked.iter().filter(|up| is(up)).count();
    s.window.nova.asked.clear();
    many
}

/// "Better ways to update": one press at the row for all computers, one for a single computer, and one for everything.
#[test]
fn update_is_one_press_for_one_computer_for_one_agent_and_for_all() {
    let mut s = ready();
    // Only one of them has something newer, so nothing is said of all.
    assert!(s.all("#update-agents").is_empty());
    beside(
        &mut s,
        "desk",
        "Desk",
        &[("codex", "Codex", Some("0.9.0"), "1.1.0"), ("claude", "Claude Code", Some("0.8.0"), "1.0.0")],
    );
    let was: Vec<_> = s.all(".roster-row").into_iter().map(|it| s.rect(it)[1]).collect();
    assert_eq!((end(&s, "Codex"), end(&s, "Claude Code")), ("Update".into(), "Update".into()));
    assert_eq!(s.says("#update-agents"), "Update all");
    let codex = row(&s, "Codex");
    let title = s.window.ui.attr(s.one(&format!("#does-{codex}")), "title").and_then(|it| it.text()).unwrap();
    assert!(title.contains("Desk") && title.contains(" and "), "on which computers: {title}");

    renewed(&mut s, "codex");
    s.press(&format!("#does-{codex}"));
    s.run(200.0);
    assert_eq!(renewed(&mut s, "codex"), 2, "on both");

    press(&mut s, "Claude Code");
    let open = part(&s, "Claude Code");
    let all = s.all(&format!("{open} [data-does=renew]"));
    assert_eq!(all.len(), 1, "only where there is something newer: {}", s.says(&open));
    s.press_with(all[0], PointerButton::Primary);
    s.run(200.0);
    assert_eq!(renewed(&mut s, "claude"), 1, "on that one");
    press(&mut s, "Claude Code");

    s.press("#update-agents");
    s.run(200.0);
    assert!(renewed(&mut s, "claude") > 0, "and all of them with one press");
    let is: Vec<_> = s.all(".roster-row").into_iter().map(|it| s.rect(it)[1]).collect();
    assert_eq!(was, is, "no row moves for it");
}

/// What one of them cannot do is said there in one line, and never by a button that does nothing.
#[test]
fn what_an_agent_cannot_do_is_one_short_line_in_its_part() {
    let mut s = ready();
    for (label, says) in [
        ("Antigravity", "One account at a time"),
        ("OMP", "One account per provider"),
        ("OpenCode", "Sign out in OpenCode"),
        ("OpenCode", "Plan usage isn't available"),
    ] {
        if s.all(".roster-part").is_empty() || s.all(&part(&s, label)).is_empty() {
            press(&mut s, label);
        }
        let open = part(&s, label);
        assert!(s.says(&open).contains(says), "{label}: {}", s.says(&open));
    }
    press(&mut s, "Claude Code");
    let open = part(&s, "Claude Code");
    assert!(!s.says(&open).contains("at a time") && !s.says(&open).contains("available"), "{}", s.says(&open));
}

/// "Remove" reaches every computer, and says so where there are several.
#[test]
fn remove_says_that_it_is_for_all_computers_and_undo_leaves_out_what_was_out() {
    let mut s = ready();
    let removes = |s: &mut Screen| {
        press(s, "Antigravity");
        let it = s.one(&format!("{} [data-does=remove]", part(s, "Antigravity")));
        (it, title(s, it))
    };
    let (_, says) = removes(&mut s);
    assert_eq!(says, "", "with one computer there is nothing to add");
    press(&mut s, "Antigravity");
    // There the person had taken it out some other day.
    let out = AgentInfo { out: true, ..there("antigravity", "Antigravity", None, "") };
    beside_with(&mut s, "desk", "Desk", Some(vec![out, there("codex", "Codex", Some("1.0.0"), "")]));
    let (it, says) = removes(&mut s);
    assert_eq!(says, "From Nova on all computers");
    s.press_with(it, PointerButton::Primary);
    s.until("it can be undone", |s| s.window.nova.way().is_some());
    let said = "Antigravity removed on all computers. The app itself stays installed";
    assert_eq!(s.window.nova.note(), Some(said));
    s.until("it stands with those to add", |s| end(s, "Antigravity") == "Add");
    let (_, undoes) = s.window.nova.way().unwrap();
    undoes(&mut s.window.nova);
    s.until("it is back", |s| end(s, "Antigravity") != "Add");
    let all = computers(&mut s, "Antigravity");
    assert!(all[1].contains("Desk") && all[1].contains("Removed"), "it was out before this press: {all:?}");
}

/// Numbers say how old they are, and who comes to the page asks for new ones as the page for usage does.
#[test]
fn old_numbers_are_asked_again_and_say_from_when_they_are() {
    use nova_model::{Get, Up};
    let asked = |s: &mut Screen| {
        let all = std::mem::take(&mut s.window.nova.asked);
        all.iter().filter(|up| matches!(up, Up::Get { get: Get::Plans, .. })).count()
    };
    let mut s = seven();
    let old = |s: &mut Screen, ms: i64| {
        let now = s.window.nova.desk.now();
        let mut all = vec![plan(now, "claude", "max", 34, 61), plan(now, "antigravity", "", 0, 20)];
        all[0].at = now - ms;
        all[0].no = "Claude Code didn't say it. Try again later.".into();
        s.window.nova.desk.hear(HERE, Down::Plans(all));
        s.run(300.0);
    };
    // The window asked when it began. Twelve minutes later what it heard is old.
    crate::nova::WALL.set(Some(crate::nova::now() + 12 * 60_000));
    asked(&mut s);
    page(&mut s);
    assert_eq!(asked(&mut s), 1, "they were old");
    answered(&mut s);
    s.press("#shop-shut");
    s.run(300.0);
    page(&mut s);
    assert_eq!(asked(&mut s), 0, "and were asked just now");

    old(&mut s, 12 * 60_000);
    assert!(end(&s, "Claude Code").starts_with("39% left"), "{}", end(&s, "Claude Code"));
    let figure = |s: &Screen, label: &str| title(s, s.one(&format!("#need-{} .roster-end > span", row(s, label))));
    assert!(figure(&s, "Claude Code").ends_with(", 12 min ago"), "{}", figure(&s, "Claude Code"));
    assert!(!figure(&s, "Antigravity").contains("ago"), "{}", figure(&s, "Antigravity"));
    press(&mut s, "Claude Code");
    let says = s.says(&part(&s, "Claude Code"));
    assert!(says.contains("Claude Code didn't say it. Try again later."), "why none came: {says}");
    press(&mut s, "Claude Code");
    old(&mut s, 26 * 3_600_000);
    assert_eq!(end(&s, "Claude Code"), "", "what was so yesterday is no number for today");
    crate::nova::WALL.set(None);
}

/// What may do more than the others is seen without a press.
#[test]
fn an_agent_that_may_do_more_shows_it_in_its_row_and_under_what_agents_may_do() {
    let mut s = ready();
    s.window.nova.act(|d| d.let_agents(0, Rights::Asks));
    s.window.nova.act(|d| _ = d.let_agent("antigravity", Some(Rights::All)));
    s.until("its row says it", |s| end(s, "Antigravity").starts_with("Bypass"));
    assert!(end(&s, "Antigravity").contains("80% left"), "{}", end(&s, "Antigravity"));
    s.window.nova.act(|d| _ = d.let_agent("codex", Some(Rights::All)));
    s.until("beside its press", |s| end(s, "Codex") == "BypassUpdate");
    assert!(!end(&s, "Claude Code").contains("Bypass"));
    assert_eq!(s.says(".may-do .may-differs"), "Codex: Bypass, Antigravity: Bypass");
    s.window.nova.act(|d| _ = d.let_agent("codex", None));
    s.until("as the others", |s| end(s, "Codex") == "Update");
    assert_eq!(s.says(".may-do .may-differs"), "Antigravity: Bypass");
}

/// An account that is not in use can go, signed in or not, and it says what stays.
#[test]
fn an_account_that_is_not_in_use_can_be_removed_and_says_what_stays() {
    let mut s = ready();
    press(&mut s, "Claude Code");
    for (name, id, stays) in [("Studio", "2", "You stay signed in"), ("Old", "3", "Its folder stays on this computer")]
    {
        dots_of(&mut s, "Claude Code", name);
        s.choose("Remove account");
        s.run(300.0);
        let sure = s.says(".pop:not(.closing)");
        assert!(sure.contains(&format!("Remove {name}")) && sure.contains(stays), "{sure}");
        s.choose(&format!("Remove {name}{stays}"));
        s.until("it is gone", |s| s.window.nova.desk.accounts(0, "claude").unwrap().get(id).is_none());
        assert!(s.folder().join(format!("accounts/claude-{id}")).is_dir(), "its folder stays");
    }
    assert!(s.folder().join("accounts/claude-2/in").exists(), "and so does its sign-in");
}

/// Whatever the press at its row is, the newer version has one of its own.
#[test]
fn an_agent_that_is_signed_out_can_be_updated_with_one_computer_too() {
    let mut s = ready();
    changes(&mut s, "grok", &[("newer", "1.1.0")]);
    assert_eq!(end(&s, "Grok Build"), "Sign in");
    let all = computers(&mut s, "Grok Build");
    assert!(all.len() == 1 && all[0].contains("1.1.0 available"), "{all:?}");
    renewed(&mut s, "grok");
    s.press(&format!("{} [data-does=renew]", part(&s, "Grok Build")));
    s.run(200.0);
    assert_eq!(renewed(&mut s, "grok"), 1);
}

/// One that waits says so, and one that failed has a way to try again, on each computer.
#[test]
fn an_update_that_waits_or_failed_is_seen_in_the_row() {
    const FAILED: &str = "The update couldn't be downloaded. Nova tries again in an hour.";
    let waits = "Version 1.1.0 installs when no session is using this one.";
    let mut s = ready();
    let whose = |s: &Screen| s.says(&format!("#{} .roster-whose", row(s, "Codex")));
    changes(&mut s, "codex", &[("stuck", waits)]);
    assert_eq!((whose(&s), end(&s, "Codex").contains("Check again")), ("Updates when idle".into(), false));
    let all = computers(&mut s, "Codex");
    assert!(all[0].contains("Updates when idle"), "{all:?}");
    let says = s.says(&part(&s, "Codex"));
    assert!(says.contains(waits) && !says.contains("Check again") && !says.contains("Retry"), "{says}");
    press(&mut s, "Codex");

    changes(&mut s, "codex", &[("stuck", FAILED)]);
    assert_eq!((whose(&s), end(&s, "Codex")), ("Update failed".into(), "Retry".into()));
    renewed(&mut s, "codex");
    s.press(&format!("#does-{}", row(&s, "Codex")));
    s.run(200.0);
    assert_eq!(renewed(&mut s, "codex"), 1);

    changes(&mut s, "codex", &[("stuck", ""), ("newer", "")]);
    let failed = AgentInfo { stuck: FAILED.into(), ..there("codex", "Codex", Some("0.9.0"), "1.1.0") };
    beside_with(&mut s, "desk", "Desk", Some(vec![failed]));
    assert_eq!((whose(&s), end(&s, "Codex")), ("Update failed".into(), "Retry".into()), "on another one too");
    let all = computers(&mut s, "Codex");
    assert!(all[1].contains("Update failed") && all[1].contains("Retry"), "{all:?}");
    assert!(s.says(&part(&s, "Codex")).contains(FAILED), "{}", s.says(&part(&s, "Codex")));
    s.press(&format!("{} [data-does=retry]", part(&s, "Codex")));
    s.run(200.0);
    assert_eq!(renewed(&mut s, "codex"), 1, "there");
}

/// One press makes it the one for new sessions, and only then its model is chosen.
#[test]
fn whoever_is_not_the_one_for_new_sessions_has_one_press_that_makes_it_so() {
    let mut s = ready();
    press(&mut s, "Codex");
    let new = |s: &Screen| format!("{} [aria-label=\"New sessions\"]", part(s, "Codex"));
    assert_eq!(s.each(&format!("{} button", new(&s))), ["Use for new sessions"]);
    s.press(&format!("{} [data-does=usual]", new(&s)));
    s.until("its model can be chosen", |s| !s.all(&format!("{} [data-does=model]", new(s))).is_empty());
    assert_eq!(s.window.nova.desk.begins_with(0), Some("codex"));
    assert!(s.says(&new(&s)).ends_with("Used for new sessions"), "{}", s.says(&new(&s)));
    assert!(s.all(&format!("{} [data-does=usual]", new(&s))).is_empty());
}

/// "Not installed" is said only where a computer said so.
#[test]
fn a_computer_says_removed_checking_or_that_it_is_away_and_not_that_nothing_is_installed() {
    let mut s = ready();
    let out = AgentInfo { out: true, ..there("codex", "Codex", None, "") };
    beside_with(&mut s, "desk", "Desk", Some(vec![out]));
    beside_with(&mut s, "shed", "Shed", None);
    beside_with(&mut s, "attic", "Attic", Some(vec![there("codex", "Codex", Some("0.9.0"), "1.1.0")]));
    beside_with(&mut s, "barn", "Barn", Some(vec![there("codex", "Codex", None, "")]));
    s.window.nova.desk.hear("attic", Down::Bye { words: nova_model::AWAY.into() });
    s.run(300.0);
    let of = |all: &[String], name: &str| all.iter().find(|it| it.starts_with(name)).cloned().unwrap_or_default();
    let all = computers(&mut s, "Codex");
    assert_eq!(of(&all, "Desk"), "DeskRemovedAdd");
    assert_eq!(of(&all, "Shed"), "ShedChecking");
    assert_eq!(of(&all, "Attic"), "AtticOffline");
    assert_eq!(of(&all, "Barn"), "BarnNot installedInstall it in Nova on Barn");
    s.press(&format!("{} [data-does=back]", part(&s, "Codex")));
    s.run(200.0);
    let seats = s.each(&format!("{} [aria-label=\"Computers\"] .seat", part(&s, "Codex")));
    assert!(!of(&seats, "Desk").contains("Removed"), "{seats:?}");
}

/// Who goes by keys is at the row once what they pressed there is gone.
#[test]
fn the_keys_stay_at_the_row_when_what_was_pressed_goes() {
    let mut s = ready();
    let at = |s: &Screen| {
        let it = s.window.ui.focused()?;
        Some(s.window.ui.attr(it, "id")?.text()?.into_owned())
    };
    press(&mut s, "Claude Code");
    let (open, claude) = (part(&s, "Claude Code"), row(&s, "Claude Code"));
    by_key(&mut s, &format!("{open} [data-does=use]"));
    s.run(400.0);
    assert_eq!(at(&s), Some(claude.clone()), "after Use");
    let remove = s.one(&format!("{open} [data-does=remove]"));
    s.window.ui.focus(remove);
    s.run(50.0);
    s.key(Key::Escape, Modifiers::default());
    s.run(600.0);
    assert!(s.all(".roster-part").is_empty());
    assert_eq!(at(&s), Some(claude), "after Escape");
    press(&mut s, "Antigravity");
    let (open, it) = (part(&s, "Antigravity"), row(&s, "Antigravity"));
    by_key(&mut s, &format!("{open} [data-does=remove]"));
    s.until("it stands with those to add", |s| end(s, "Antigravity") == "Add");
    s.run(600.0);
    assert_eq!(at(&s), Some(it), "after Remove");
}

/// However one came, those to add are there, and back is where one came from.
#[test]
fn add_agent_is_there_however_one_came_and_back_leads_there() {
    let mut s = seven();
    super::open(&mut s.window.nova, super::List::Connected);
    super::shop::shows(&mut s.window.nova, super::At::Connected(nova_desk::connected::Row::Agent(0)));
    s.run(500.0);
    assert_eq!(s.each("#open-agents h3").first().map(|it| &**it), Some("Add agent"));
    s.press("#shop-shut");
    s.run(300.0);
    assert_eq!(s.says(".shop h2"), "Connections");
    s.press("#shop-add");
    s.run(300.0);
    by_key(&mut s, "#add-agent");
    s.run(500.0);
    s.one("#open-agents");
    s.press("#shop-shut");
    s.run(300.0);
    assert_eq!(s.says(".shop h2"), "Add");
    // From elsewhere the way back is the list.
    page(&mut s);
    s.press("#shop-shut");
    s.run(300.0);
    assert_eq!(s.says(".shop h2"), "Connections");
}

/// Its program knows no way to sign out, so nothing led to its sign-in any more.
#[test]
fn github_copilot_can_sign_in_again_from_here() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let copilot = json!({"name": "copilot", "label": "GitHub Copilot", "version": "1.0.0", "signed_in": true,
        "models": [], "accounts": false, "sign_in": "echo login copilot", "can": {"signs_out": false}});
    let mut s = seven_and(Some(copilot));
    page(&mut s);
    press(&mut s, "GitHub Copilot");
    let open = part(&s, "GitHub Copilot");
    s.press(&format!("{open} .seat [data-does=dots]"));
    s.run(300.0);
    s.choose("Sign in again");
    s.run(300.0);
    let first = crate::terminal::tests::first(&s);
    assert!(first.iter().any(|it| it.contains("login copilot")), "{first:?}");
}

/// With one computer its name says nothing.
#[test]
fn update_names_the_computer_only_where_there_are_several() {
    let mut s = ready();
    let hint = |s: &Screen| title(s, s.one(&format!("#does-{}", row(s, "Codex"))));
    assert_eq!(hint(&s), "");
    beside(&mut s, "desk", "Desk", &[("codex", "Codex", Some("1.1.0"), "")]);
    assert!(hint(&s).starts_with("On "), "{}", hint(&s));
}

/// A figure that comes late finds its room: nothing of the page moves for it.
#[test]
fn a_figure_that_comes_late_moves_nothing() {
    let mut s = ready();
    s.window.nova.desk.hear(HERE, Down::Plans(vec![]));
    s.run(300.0);
    press(&mut s, "Claude Code");
    let lie = |s: &mut Screen| {
        let all = s.all(".roster-name, .seat b, .roster-label, .roster h3");
        all.into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[1]]).collect::<Vec<_>>()
    };
    let before = lie(&mut s);
    plans(&mut s);
    assert!(s.text().contains("39% left"));
    assert_eq!(lie(&mut s), before);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_page_for_agents() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 1000.0), (480.0, 900.0)];
    let mut s = ready();
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", look));
        s.press("#shop-shut");
        s.over_nothing();
        s.shots(&format!("agents-way-{look}"), &SIZES, 400.0);
        page(&mut s);
        s.over_nothing();
        s.shots(&format!("agents-rest-{look}"), &SIZES, 400.0);
        for label in ["Claude Code", "Codex", "Antigravity", "OMP", "OpenCode", "Devin", "Grok Build"] {
            press(&mut s, label);
            s.over_nothing();
            s.shots(&format!("agents-{}-{look}", label.to_lowercase().replace(' ', "-")), &SIZES, 400.0);
        }
        press(&mut s, "Grok Build");
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_updates_on_two_computers() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 1000.0), (480.0, 900.0)];
    let mut s = ready();
    let desk = [("codex", "Codex", Some("0.9.0"), "1.1.0"), ("claude", "Claude Code", Some("0.8.0"), "1.0.0")];
    beside(&mut s, "desk", "Desk", &desk);
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", look));
        s.over_nothing();
        s.shots(&format!("updates-rest-{look}"), &SIZES, 400.0);
        press(&mut s, "Codex");
        s.over_nothing();
        s.shots(&format!("updates-open-{look}"), &SIZES, 400.0);
        press(&mut s, "Codex");
    }
}
