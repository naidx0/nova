//! The one page for agents: a row for each, and under the one that was pressed all that one can do about it.

use nova_desk::HERE;
use nova_model::{DoAccount, Down, health::Used};
use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers};

use super::connected;
use crate::plenty::{is_in, signs_in};
use crate::tests::Screen;
use crate::usage::tests::plan;

/// All seven as they are: two can have several accounts, and two take the plans of others.
pub fn seven() -> Screen {
    let one = |name: &str, label: &str, models: &[&str], more: Value| {
        let models: Vec<_> = models.iter().map(|it| json!({"name": it, "efforts": ["low", "high"]})).collect();
        let mut it = json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models,
            "sign_in": format!("echo login {name}")});
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        it
    };
    let all = [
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

/// The dots of this account of an agent whose part is open.
fn dots_of(s: &mut Screen, agent: &str, name: &str) {
    let seats = s.all(&format!("{} .seat", part(s, agent)));
    let it = seats.into_iter().find(|it| s.window.ui.text_content(*it).contains(name)).unwrap();
    let dots = s.part(it, "[data-does=dots]");
    s.press_with(dots, stencil_ui::PointerButton::Primary);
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
    assert_eq!(offers(&mut s, "Studio"), ["Rename", "Show in folder", "Sign in again", "Sign out"]);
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
    use nova_desk::Out;
    use nova_model::{AgentInfo, Get, Got, Up};
    let now = s.window.nova.desk.now();
    let d = &mut s.window.nova.desk;
    crate::crowd::elsewhere(d, link, name, false, 0..1, 1, now);
    let asks = |out: Out| match out {
        Out::Say { road, up: Up::Get { id, get: Get::Agents } } if road == link => Some(id),
        _ => None,
    };
    let ids: Vec<_> = d.take().into_iter().filter_map(asks).collect();
    let one = |(name, label, version, newer): &(&str, &str, Option<&str>, &str)| AgentInfo {
        name: (*name).into(),
        label: (*label).into(),
        version: version.map(Into::into),
        signed_in: Some(true),
        newer: (*newer).into(),
        ..AgentInfo::default()
    };
    for id in ids {
        d.hear(link, Down::Got { id, got: Ok(Got::Agents(agents.iter().map(one).collect())) });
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
    s.press_with(all[0], stencil_ui::PointerButton::Primary);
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
