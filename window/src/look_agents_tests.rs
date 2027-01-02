//! 201: one page for agents. What one does most with them, and where one had to go for it before.

use nova_model::{
    DoAccount,
    health::{Span, Used},
};

use super::*;
use crate::control::connected;

/// All seven: one has two accounts, one uses the plans of two others, one is signed out and one is not here.
fn seven() -> Screen {
    seven_where("")
}

/// `stuck`: why the newer one of Codex did not come.
fn seven_where(stuck: &str) -> Screen {
    let one = |name: &str, label: &str, models: &[&str], more: Value| {
        let models: Vec<_> = models.iter().map(|it| json!({"name": it, "efforts": ["low", "high"]})).collect();
        let mut it = json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": models,
            "accounts": false, "sign_in": format!("echo login {name}")});
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        it
    };
    let plans = ["openai-codex/gpt-6.2", "xai-oauth/grok-4.7"];
    let free =
        json!({"signed_in": null, "works_without_sign_in": true, "says_who": false, "can": {"signs_out": false}});
    let all = json!([
        one("claude", "Claude Code", &["Opus 5.6", "Sonnet 5.6"], json!({"accounts": true})),
        one("codex", "Codex", &["GPT-6.2 Sol"], json!({"accounts": true, "newer": "1.1.0", "stuck": stuck})),
        one("antigravity", "Antigravity", &["Gemini 4 Neon"], json!({})),
        one("grok", "Grok Build", &[], json!({"signed_in": false})),
        one("omp", "OMP", &plans, json!({"can": {"holds_auto": false, "signs_out": false}})),
        one("opencode", "OpenCode", &["Big Pickle"], free),
        one("devin", "Devin", &[], json!({"version": null, "signed_in": null})),
    ]);
    let mut s = Screen::with(|data| {
        for it in ["absent", "only-those"] {
            std::fs::write(data.join(it), "").unwrap();
        }
        std::fs::create_dir(data.join("accounts")).unwrap();
        agents(data, &all);
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|all| all.iter().all(|it| !it.silent())));
    let does = |s: &mut Screen, it| s.window.nova.act(|d| d.do_account(0, it));
    let new = || DoAccount::New { agent: "claude".into(), account: "2".into() };
    does(&mut s, new());
    let home = s.folder().join("accounts/claude-2");
    s.until("its folder", |_| home.exists());
    std::fs::write(home.join("in"), "").unwrap();
    does(&mut s, new());
    s.until("signed in", |s| {
        let all = s.window.nova.desk.accounts(0, "claude");
        all.and_then(|it| it.get("2")).is_some_and(|it| it.signed_in == Some(true))
    });
    for (id, name) in [("", "Work"), ("2", "Studio")] {
        does(&mut s, DoAccount::Name { agent: "claude".into(), account: id.into(), name: name.into() });
    }
    s.run(300.0);
    used(&mut s);
    s
}

fn used(s: &mut Screen) {
    let now = s.window.nova.desk.now();
    let span = |minutes, percent, left: i64| Span {
        minutes: Some(minutes),
        model: String::new(),
        percent,
        until: Some(now + left * MINUTE),
    };
    let plan = |agent: &str, plan: &str, day, week| Used {
        agent: agent.into(),
        at: now,
        spans: vec![span(300, day, 180), span(10_080, week, 3_600)],
        plan: plan.into(),
        ..Used::default()
    };
    let all = vec![
        plan("claude", "max", 34, 61),
        plan("claude@2", "pro", 12, 40),
        plan("codex", "pro", 3, 8),
        plan("antigravity", "", 0, 20),
    ];
    s.window.nova.desk.hear(HERE, Down::Plans(all));
    s.run(300.0);
}

/// Another computer, where two of them are older than they could be. `out`: and there Claude Code was taken out of Nova.
fn beside(s: &mut Screen, out: bool) {
    use nova_desk::Out;
    use nova_model::{AgentInfo, Get, Got, Up};
    let now = s.window.nova.desk.now();
    let d = &mut s.window.nova.desk;
    crate::crowd::elsewhere(d, "desk", "Desk", false, 0..1, 1, now);
    let asks = |out: Out| match out {
        Out::Say { road, up: Up::Get { id, get: Get::Agents } } if road == "desk" => Some(id),
        _ => None,
    };
    let ids: Vec<_> = d.take().into_iter().filter_map(asks).collect();
    let one = |(name, label, version, newer): (&str, &str, &str, &str)| AgentInfo {
        name: name.into(),
        label: label.into(),
        version: Some(version.into()).filter(|_| !(out && name == "claude")),
        out: out && name == "claude",
        signed_in: Some(true),
        newer: newer.into(),
        ..AgentInfo::default()
    };
    let all = [("codex", "Codex", "0.9.0", "1.1.0"), ("claude", "Claude Code", "0.8.0", "1.0.0")];
    for id in ids {
        d.hear("desk", Down::Got { id, got: Ok(Got::Agents(all.map(one).into())) });
    }
    s.run(300.0);
}

/// Out of the way of every row: on the free piece beside the tabs.
fn aside(it: &mut Look) {
    let (x, y, pointer) = (it.wide / 2.0, 3.0, Pointer::default());
    it.s.does(InputEvent::PointerMove { x, y, pointer, mods: PLAIN });
    it.s.run(200.0);
}

/// The page to which the model list leads. Before, a narrow window had the agents one has behind "Yours".
fn page(it: &mut Look) {
    // By the pointer, or what was pressed last has its ring.
    it.press(&["#connections"]);
    connected::all_agents(&mut it.s.window.nova);
    it.s.run(700.0);
    used(&mut it.s);
}

/// The row of this agent there.
fn opens(it: &mut Look, label: &str) {
    page(it);
    it.press(&["#half-yours"]);
    let all = it.s.all("[id^=\"program-\"]");
    let row = all.into_iter().find(|row| it.s.window.ui.text_content(*row).contains(label)).expect("its row");
    it.s.press_with(row, PointerButton::Primary);
    it.s.run(700.0);
    aside(it);
}

#[test]
#[ignore = "pictures to look at"]
fn one_page_for_agents() {
    each_of(&["night"], "201-agents", seven, |it| {
        page(it);
        it.press(&["#half-yours"]);
        aside(it);
        it.shot("1-all");
        opens(it, "Claude Code");
        it.shot("2-two-accounts");
        if it.s.all(".seat").is_empty() {
            // Before, the other account was behind the dots of its plan.
            it.press(&["#usage"]);
            used(&mut it.s);
            assert!(it.press(&["#plan-more-claude"]));
            it.s.choose("Switch account");
            aside(it);
            it.shot("2-two-accounts-in-usage");
        }
        opens(it, "OMP");
        it.shot("3-two-providers");
    });
    each_of(&["night"], "201-agents", seven, |it| {
        page(it);
        // Before, those that could be added had a page of their own. Now they stand at the end of this one.
        if !it.s.all("[data-does=provider]").is_empty() {
            it.to(&["[data-does=provider]"]);
        }
        aside(it);
        it.shot("4-add-an-agent");
    });
    let two = || {
        let mut s = seven();
        beside(&mut s, false);
        s
    };
    each_of(&["night"], "201-agents", two, |it| {
        page(it);
        it.press(&["#half-yours"]);
        aside(it);
        it.shot("5-updates");
        opens(it, "Codex");
        it.shot("6-updates-of-one");
    });
    let odd = || {
        let mut s = seven_where("The update couldn't be downloaded. Nova tries again in an hour.");
        beside(&mut s, true);
        s.window.nova.act(|d| d.let_agents(0, nova_model::Rights::Asks));
        s.window.nova.act(|d| _ = d.let_agent("antigravity", Some(nova_model::Rights::All)));
        s.run(300.0);
        s
    };
    each_of(&["night"], "201-agents", odd, |it| {
        page(it);
        it.press(&["#half-yours"]);
        aside(it);
        it.shot("7-failed-and-bypass");
        if !it.s.all(".may-differs").is_empty() {
            it.to(&[".may-differs"]);
            aside(it);
            it.shot("7-failed-and-bypass-below");
        }
        opens(it, "Codex");
        it.shot("8-failed-open");
        opens(it, "Claude Code");
        it.shot("9-removed-on-another");
    });
}
