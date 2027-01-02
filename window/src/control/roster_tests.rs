//! The one page for agents: a row for each, and under the one that was pressed all that one can do about it.

use nova_desk::HERE;
use nova_model::{Account, Accounts, AgentInfo, Down, ModelInfo, health::Used};
use stencil_ui::{Key, Modifiers};

use super::connected;
use crate::tests::Screen;
use crate::usage::tests::{plan, said_agents};

fn account(id: &str, name: &str, signed_in: bool) -> Account {
    Account {
        id: id.into(),
        name: name.into(),
        signed_in: Some(signed_in),
        sign_in: format!("echo in-{id}"),
        sign_out: format!("echo out-{id}"),
    }
}

/// All seven as they are: two can have several accounts, and two take the plans of others.
pub fn seven(s: &mut Screen) {
    let one = |name: &str, label: &str, signed_in: Option<bool>| {
        let mut it = AgentInfo {
            name: name.into(),
            label: label.into(),
            version: Some("1.0.0".into()),
            signed_in,
            says_who: true,
            sign_in: format!("echo login {name}"),
            ..AgentInfo::default()
        };
        (it.can.holds_asks, it.can.holds_auto) = (name != "devin", name != "omp" && name != "devin");
        it.can.signs_out = !matches!(name, "omp" | "opencode");
        it
    };
    let model = |id: &str, name: &str| ModelInfo {
        id: id.into(),
        label: name.into(),
        efforts: vec!["low".into(), "high".into()],
        usual: None,
        is: None,
    };
    let several = |all: Vec<Account>| {
        Some(Accounts { all, uses: String::new(), next: account("9", "New account", false) })
    };
    let mut all = vec![
        one("claude", "Claude Code", Some(true)),
        one("codex", "Codex", Some(true)),
        one("antigravity", "Antigravity", Some(true)),
        one("grok", "Grok Build", Some(false)),
        one("devin", "Devin", None),
        one("omp", "OMP", Some(true)),
        one("opencode", "OpenCode", None),
    ];
    all[0].accounts = several(vec![account("", "Work", true), account("2", "Studio", true), account("3", "Old", false)]);
    all[0].models = vec![model("opus", "Opus 5.6"), model("sonnet", "Sonnet 5.6")];
    all[1].accounts = several(vec![account("", "Account 1", true)]);
    all[1].models = vec![model("astra", "GPT-6.3 Astra")];
    all[1].newer = "1.1.0".into();
    all[2].models = vec![model("neon", "Gemini 4 Neon")];
    (all[4].version, all[4].says_who) = (None, false);
    all[5].models = vec![model("openai-codex/gpt", "ChatGPT / GPT"), model("xai-oauth/grok", "Grok / Grok 4.7")];
    (all[6].works_without_sign_in, all[6].says_who) = (true, false);
    all[6].models = vec![model("opencode/free", "Big Pickle")];
    said_agents(s, all);
    plans(s);
}

pub fn plans(s: &mut Screen) {
    let now = s.window.nova.desk.now();
    let all: Vec<Used> = vec![
        plan(now, "claude", "max", 34, 61),
        plan(now, "claude@2", "pro", 12, 40),
        plan(now, "codex", "pro", 3, 8),
        plan(now, "antigravity", "Google AI Pro", 0, 20),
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
    let mut s = Screen::new();
    s.run(200.0);
    page(&mut s);
    seven(&mut s);
    s.run(300.0);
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
    assert_eq!((whose("Claude Code"), whose("OMP")), ("Work".into(), "ChatGPT and Grok".into()));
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
    assert_eq!(heads, ["Add agent"], "no other head");
    assert_eq!(end(&s, "Devin"), "Install");
    // Where one adds a provider, without opening anything.
    assert_eq!(s.each("[data-does=\"provider\"]"), ["Add provider", "Add provider"]);
    press(&mut s, "OMP");
    let open = part(&s, "OMP");
    assert_eq!(s.each(&format!("{open} .seat b")), ["ChatGPT", "Grok"]);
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
