//! At the limit of a plan the same press leads to another agent that is signed in. With real engines, and agents that only
//! pretend.

use serde_json::{Value, json};
use stencil_ui::PointerButton;

use super::names;
use crate::tests::Screen;

const WAY: &str = ".pane.on .talk-does [id^=\"other-account-\"]";
const AFTER: &str = ".pane.on .goes-on [id^=\"other-account-\"]";

fn agent(name: &str, label: &str, signed_in: bool, models: &[&str]) -> Value {
    let model = |name: &&str| json!({"name": name, "efforts": ["low", "medium", "high"], "usual": "medium"});
    let models: Vec<_> = models.iter().map(model).collect();
    let several = matches!(name, "claude" | "codex");
    json!({"name": name, "label": label, "version": "1", "signed_in": signed_in, "models": models, "accounts": several})
}

/// Those of the seven with these names. The first one answers in new sessions.
fn with(all: &[&str]) -> Screen {
    let one = |name: &&str| match *name {
        "claude" => agent(name, "Claude Code", true, &["Opus 5.6", "Sonnet 5.6"]),
        "codex" => agent(name, "Codex", true, &["GPT-6.2 Sol", "GPT-6.1 Terra", "broken"]),
        "antigravity" => agent(name, "Antigravity", true, &["Gemini 4 Neon"]),
        "grok" => agent(name, "Grok Build", false, &["Grok 4.7"]),
        "omp" => agent(name, "OMP", true, &["Kimi K3"]),
        "devin" => agent(name, "Devin", true, &["SWE-2"]),
        _ => agent(name, "OpenCode", true, &["Big Pickle"]),
    };
    let agents: Value = all.iter().map(one).collect();
    let book = iroh::address_lookup::memory::MemoryLookup::new();
    let mut s = crate::devices::tests::screen_with("Desk", &book, |data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), agents.to_string()).unwrap();
        std::fs::create_dir(data.join("accounts")).unwrap();
    });
    s.until("who is here", |s| s.window.nova.desk.agents_at(0).is_some_and(|it| it.len() > all.len()));
    s.window.nova.act(|d| d.begin_with(0, all[0]));
    s
}

fn plays(s: &Screen, all: &[(&str, &str)]) {
    let all: serde_json::Map<_, _> = all.iter().map(|(said, does)| ((*said).into(), json!(does))).collect();
    std::fs::write(s.folder().join("plays.json"), Value::Object(all).to_string()).unwrap();
}

/// A session with this model that says and does this, so that one has used it, and its plan is known.
fn used(s: &mut Screen, model: &str, does: &str) {
    s.press("#new-tab");
    s.run(200.0);
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.choose_model(thing));
    // On a busy machine an agent says its models later, and the open list takes them in.
    let at = |s: &Screen| s.window.nova.desk.choosing()?.all.iter().position(|it| it.name == model);
    s.until("its model is in the list", |s| at(s).is_some());
    let at = at(s).unwrap();
    s.window.nova.act(|d| {
        d.take_model(at);
        d.close_models();
    });
    s.say(does);
    s.until("it is done", |s| {
        // Before it has begun it is not busy either.
        let rests = |it| s.window.nova.desk.thing(it).is_some_and(|it| !it.busy());
        !s.all(".pane.on .answer").is_empty() && s.window.nova.here().is_some_and(rests)
    });
}

const ASKED: &str = "Put the new honey into the order form";
const MORE: &str = "And a photo of the jar";
const DONE: &str = "say The new honey is in the form.";

/// Two messages of a session wait for the plan of Claude Code.
fn waits(s: &mut Screen) {
    used(s, "Opus 5.6", "say Nine fields are ready.");
    plays(s, &[(ASKED, "limit 90"), (MORE, "limit 90")]);
    s.say(ASKED);
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    s.say(MORE);
    s.until("both", |s| s.says(".pane.on").contains(MORE));
    s.run(300.0);
}

fn speaks(s: &Screen) -> Vec<String> {
    s.each(".pane.on .row-speaks")
}

/// How often somebody was told these words of the person.
fn told(s: &Screen, words: &str) -> usize {
    let log = std::fs::read_to_string(s.folder().join("pretend.log")).unwrap();
    log.lines().filter(|it| it.starts_with("say ") && it.contains(words)).count()
}

/// With one other agent the button names it, and the press does it. What waits goes there once, and one quiet line says who
/// speaks.
#[test]
fn what_waits_at_a_limit_goes_on_with_the_other_agent_at_one_press() {
    let mut s = with(&["claude", "codex"]);
    used(&mut s, "GPT-6.1 Terra", "used 300 38 108\nsay Good");
    waits(&mut s);
    assert_eq!(s.each(WAY), ["Continue with Codex"]);
    s.run(6_000.0);
    assert!(speaks(&s).is_empty() && s.each(WAY).len() == 1, "nobody pressed");
    let tip = s.window.ui.attr(s.one(WAY), "title").and_then(|it| it.text().map(|it| it.to_owned()));
    assert_eq!(tip.as_deref(), Some("62% left"));
    plays(&s, &[(ASKED, DONE), (MORE, "say The photo stands beside it.")]);
    s.press(WAY);
    s.until("both answers", |s| {
        let all = s.each(".pane.on .answer");
        all.len() == 3 && all[1].contains("in the form") && all[2].contains("photo stands")
    });
    s.run(500.0);
    assert_eq!(speaks(&s), ["GPT-6.1 Terra"], "the model that was used last with it, and one line");
    assert_eq!(
        [ASKED, MORE].map(|it| s.each(".pane.on .row-mine").iter().filter(|row| row.contains(it)).count()),
        [1, 1]
    );
    assert_eq!(
        [ASKED, MORE].map(|it| told(&s, it)),
        [2, 1],
        "once by the plan that is used up, and once by the new one"
    );
    assert!(!s.says(".pane.on").contains("Limit resets") && s.all(WAY).is_empty());
    let pick = s.window.nova.desk.pick_of(s.window.nova.here().unwrap()).unwrap();
    assert_eq!((&*pick.agent, pick.model.as_deref()), ("codex", Some("GPT-6.1 Terra")));
}

fn each(s: &Screen) -> bool {
    s.window.ui.attr(s.one("#each-time"), "aria-checked").is_some_and(|it| it.text().as_deref() == Some("true"))
}

const NOTE: &str = "Claude Code reached its plan limit. Codex continues.";

/// The line to tick stands beside the one press. From then on nobody has to press anything, and it is taken back behind the dots
/// of the plan.
#[test]
fn each_time_is_ticked_once_and_taken_back_in_usage() {
    let mut s = with(&["claude", "codex"]);
    used(&mut s, "GPT-6.1 Terra", "used 300 38 108\nsay Good");
    waits(&mut s);
    plays(&s, &[(ASKED, DONE), (MORE, "say The photo stands beside it.")]);
    s.press(".pane.on .talk-does [id^=\"goes-on-each-\"]");
    s.run(400.0);
    assert_eq!(
        (s.each(".agent-one b"), s.says("#each-time")),
        (vec!["Codex".into()], "Each time this plan reaches its limit".into())
    );
    assert!(!each(&s), "nobody chose it");
    s.press("#each-time");
    s.until("both answers", |s| s.each(".pane.on .answer").len() == 3);
    assert!(s.all(".accounts").is_empty() && speaks(&s) == ["GPT-6.1 Terra"], "that one was pressed");
    // Nobody presses anything now.
    s.press("#new-tab");
    s.run(200.0);
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    s.say("And how many lids");
    s.until("the line", |s| s.says(".pane.on").contains(NOTE));
    s.until("the answer", |s| !s.all(".pane.on .answer").is_empty());
    assert!(s.all(WAY).is_empty() && speaks(&s).is_empty(), "one line says it");
    let chosen = |s: &Screen| {
        let all = s.window.nova.desk.agents_at(0).unwrap();
        all.iter().find(|it| it.name == "claude").unwrap().then.clone().map(|it| (it.agent, it.model))
    };
    assert_eq!(chosen(&s), Some(("codex".into(), Some("GPT-6.1 Terra".into()))));
    s.window.nova.act(|d| d.look_again());
    s.run(600.0);
    assert_eq!(chosen(&s).map(|it| it.0).as_deref(), Some("codex"), "its engine keeps it");
    s.press("#usage");
    s.until("the page", |s| !s.all("[id^=\"beside-more-claude\"]").is_empty());
    s.press("[id^=\"beside-more-claude\"]");
    s.choose("When this plan reaches its limit");
    s.run(400.0);
    assert!(each(&s) && s.says(".agents-on .head") == "Each time, continue with");
    s.press("#each-time");
    s.run(300.0);
    assert!(!each(&s) && s.says(".agents-on .head") == "Continue with", "it stays open and says so");
    s.window.nova.act(|d| d.look_again());
    s.run(600.0);
    assert_eq!(chosen(&s), None);
}

/// Of several others the person says with whom, and nothing is kept before.
#[test]
fn with_several_the_line_to_tick_asks_with_whom() {
    let mut s = with(&["claude", "codex", "devin"]);
    waits(&mut s);
    s.press(WAY);
    s.run(400.0);
    s.press("#each-time");
    s.run(400.0);
    let then = |s: &Screen| s.window.nova.desk.then(0, "claude").map(|it| it.agent.clone());
    assert_eq!((each(&s), s.says(".agents-on .head"), then(&s)), (true, "Each time, continue with".into(), None));
    assert!(speaks(&s).is_empty() && s.each(WAY).len() == 1, "it waits on");
    plays(&s, &[(ASKED, DONE), (MORE, "say The photo stands beside it.")]);
    s.press("#go-on-devin");
    s.until("it goes on", |s| speaks(s) == ["SWE-2"] && s.all(".accounts").is_empty());
    assert_eq!(then(&s).as_deref(), Some("devin"));
}

/// Several others: those that are signed in and have something left, each with its sign and what is left where Nova knows it.
#[test]
fn with_several_other_agents_the_menu_has_those_that_can_go_on() {
    let mut s = with(&["claude", "codex", "antigravity", "grok", "omp", "devin", "opencode"]);
    used(&mut s, "GPT-6.2 Sol", "used 300 38 108\nsay Good");
    used(&mut s, "Gemini 4 Neon", "used 300 100 108\nsay Good");
    waits(&mut s);
    assert_eq!(s.each(WAY), ["Switch agent"]);
    s.press(WAY);
    s.run(400.0);
    assert_eq!(s.each(".agent-one b"), ["Codex", "OMP", "Devin", "OpenCode"], "one is used up and one is signed out");
    assert_eq!(s.each(".agent-one .account-about"), ["62% left", "", "", ""]);
    assert_eq!(s.all(".agent-one .ico").len(), 4, "each has its sign");
    assert!(names(&s).is_empty(), "with one account nothing is said of accounts: {}", s.says(".accounts"));
    plays(&s, &[(ASKED, DONE), (MORE, "say The photo stands beside it.")]);
    s.press("#go-on-devin");
    s.until("it goes on", |s| speaks(s) == ["SWE-2"] && s.all(".accounts").is_empty());
    s.until("the end", |s| s.each(".pane.on .answer").len() == 3);
}

/// Claude Code has another account that is signed in.
fn two_accounts(s: &mut Screen) {
    let new = || nova_model::DoAccount::New { agent: "claude".into(), account: "2".into() };
    s.window.nova.act(|d| d.do_account(0, new()));
    let mark = s.folder().join("accounts/claude-2");
    s.until("its folder", |_| mark.exists());
    std::fs::write(mark.join("in"), "").unwrap();
    s.window.nova.act(|d| d.do_account(0, new()));
    s.until("signed in", |s| {
        s.window.nova.desk.accounts(0, "claude").and_then(|it| it.get("2")).is_some_and(|it| it.signed_in == Some(true))
    });
}

/// One press on the card of another account, and the next message goes to that one. Nothing else has to be opened for it.
#[test]
fn a_press_on_the_card_of_another_account_uses_it_from_now_on() {
    let mut s = with(&["claude"]);
    two_accounts(&mut s);
    used(&mut s, "Opus 5.6", "used 300 40 108\nsay Ready.");
    s.window.nova.act(|d| d.do_account(0, nova_model::DoAccount::Use { agent: "claude".into(), account: "2".into() }));
    used(&mut s, "Opus 5.6", "used 300 20 108\nsay Ready.");
    s.press("#usage");
    s.until("both cards", |s| s.all("[id^=\"plan-more-claude\"]").len() == 2);
    let uses = |s: &Screen| s.window.nova.desk.accounts(0, "claude").unwrap().uses.clone();
    let line = |s: &mut Screen, what: &str| s.all(what).into_iter().map(|it| s.rect(it)[1]).collect::<Vec<_>>();
    let dots = ["[id=\"plan-more-claude\"]", "[id=\"plan-more-claude@2\"]"].map(|it| s.rect(s.one(it))[1]);
    let near = |a: f32, b: f32| (a - b).abs() < 14.0;
    let (use_it, check) = (line(&mut s, ".usage-use"), line(&mut s, ".usage-uses"));
    assert!(use_it.len() == 1 && check.len() == 1, "{use_it:?} {check:?}");
    assert!(near(use_it[0], dots[0]) && near(check[0], dots[1]), "{use_it:?} {check:?} {dots:?}");
    s.press("[id=\"use-claude\"]");
    s.until("it is in use", |s| uses(s).is_empty());
    s.run(600.0);
    let (use_it, check) = (line(&mut s, ".usage-use"), line(&mut s, ".usage-uses"));
    assert!(uses(&s).is_empty() && near(use_it[0], dots[1]) && near(check[0], dots[0]), "{use_it:?} {check:?}");
}

/// With another account as well both stand in one menu, first the accounts.
#[test]
fn the_other_agents_stand_under_the_accounts() {
    let mut s = with(&["claude", "codex"]);
    two_accounts(&mut s);
    waits(&mut s);
    assert_eq!(s.each(WAY), ["Switch account"]);
    s.press(WAY);
    s.run(400.0);
    assert_eq!(
        (names(&s), s.each(".agent-one b")),
        (vec!["Account 1".into(), "Account 2".into()], vec!["Codex".into()])
    );
    let [account, other] = ["#account-2", "#go-on-codex"].map(|it| s.rect(s.one(it))[1]);
    assert!(account < other, "{account} {other}");
    // Where nobody stands at a limit one chooses there who goes on each time.
    s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
    s.run(300.0);
    s.press("#settings");
    s.press("#to-connections");
    s.until("both agents", |s| s.all("[id^=\"program-\"]").len() == 2);
    let first = s.all("[id^=\"program-\"]")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("the button", |s| s.says(super::SWITCH) == "Switch account");
    s.press(super::SWITCH);
    s.run(300.0);
    assert_eq!((names(&s).len(), s.each(".agent-one b"), each(&s)), (2, vec!["Codex".into()], false));
}

/// A turn that met the limit in the middle of its work: the task goes on, and the way stands at the line of the limit.
#[test]
fn a_task_that_the_limit_cut_off_goes_on_with_the_other_agent() {
    let mut s = with(&["claude", "codex"]);
    used(&mut s, "Opus 5.6", "say Ready.");
    s.say("say The till charges twice\nlimit 60");
    s.until("the way on", |s| s.each(AFTER) == ["Continue with Codex"]);
    s.press(AFTER);
    s.until("it goes on", |s| speaks(s) == ["GPT-6.2 Sol"]);
    s.until("the end", |s| s.all(AFTER).is_empty() && !s.says(".pane.on").contains("limit reached"));
}

/// The one that is chosen cannot begin: all waits again where it waited, and one line says why.
#[test]
fn when_the_other_agent_cannot_begin_all_waits_again_and_one_line_says_why() {
    let mut s = with(&["claude", "codex"]);
    used(&mut s, "GPT-6.2 Sol", "say Good");
    waits(&mut s);
    let thing = s.window.nova.here().unwrap();
    // As if it had been signed out since.
    let broken = nova_model::Pick { agent: "codex".into(), model: Some("broken".into()), effort: None };
    s.window.nova.act(|d| d.pick(thing, broken));
    s.run(200.0);
    s.press(".pane.on .switch-now");
    s.until("why", |s| s.says(".pane.on .talk").contains("Codex couldn't start. Codex is not signed in."));
    s.until("it waits again", |s| s.says(".pane.on .talk-does").contains("Limit resets") && s.each(WAY).len() == 1);
    s.run(1_000.0);
    assert!(s.says(".pane.on .talk-does").contains("Limit resets") && speaks(&s).is_empty());
    assert!(s.says(".pane.on").contains(ASKED) && s.says(".pane.on").contains(MORE));
    assert_eq!(s.window.nova.desk.pick_of(thing).unwrap().agent, "claude");
    assert_eq!([ASKED, MORE].map(|it| told(&s, it)), [1, 0], "nobody asked the first one again");
}

/// Nobody else is there, or nobody else can: nothing is offered.
#[test]
fn without_another_agent_that_can_nothing_is_offered() {
    let mut s = with(&["claude", "grok"]);
    waits(&mut s);
    assert!(s.all(WAY).is_empty(), "{}", s.says(".pane.on .talk-does"));
}

/// The longest that can stand there, in a narrow window: the hour and the way are both whole.
#[test]
fn nothing_beside_the_way_is_cut_in_a_narrow_window() {
    for all in [&["claude", "antigravity"][..], &["claude", "codex", "devin"]] {
        let mut s = with(all);
        plays(&s, &[(ASKED, "limit 1600")]);
        used(&mut s, "Opus 5.6", "say Ready.");
        s.say(ASKED);
        s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
        s.shots(&format!("65-13-tomorrow-{}", all.len()), &[(480.0, 640.0)], 400.0);
        for wide in [480.0, 560.0, 860.0] {
            s.window.ui.set_viewport(wide, 800.0, 1.0);
            s.run(400.0);
            for what in [".pane.on .talk-says", WAY] {
                let it = s.one(what);
                assert!(s.window.ui.max_scroll(it).x < 1.0, "{wide}: {} is cut", s.says(what));
            }
            let last = s.rect(s.one(".pane.on .past-limit"));
            let pane = s.rect(s.one(".pane.on"));
            assert!(last[0] + last[2] <= pane[0] + pane[2] - 8.0, "{wide}: {last:?} {pane:?}");
        }
    }
}

/// The four looks, and in the first one also wide and narrow.
fn pictures_of(s: &mut Screen, name: &str) {
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| d.set("frame", look.key()));
        s.window.ui.set_viewport(860.0, 640.0, 2.0);
        s.run(400.0);
        s.still(&format!("65-{name}-{}-860", look.key()));
    }
    s.window.nova.act(|d| d.set("frame", nova_desk::Ground::ALL[0].key()));
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 640.0, 2.0);
        s.run(400.0);
        s.still(&format!("65-{name}-{}-{wide}", nova_desk::Ground::ALL[0].key()));
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
}

/// With quiet words: nothing of a real session stands in it.
fn quiet(s: &mut Screen) {
    let first = "How many fields does the order have";
    plays(
        s,
        &[
            ("Count the jars", "used 300 38 108\nsay Forty jars, and twelve lids are missing."),
            (first, "say Nine. The honey is the last one."),
            (ASKED, "limit 90"),
            (MORE, "limit 90"),
        ],
    );
    used(s, "GPT-6.1 Terra", "Count the jars");
    used(s, "Opus 5.6", first);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_way_to_another_agent() {
    let mut s = with(&["claude", "codex"]);
    quiet(&mut s);
    s.say(ASKED);
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    pictures_of(&mut s, "1-waits");
    if !s.all(".pane.on .past-more").is_empty() {
        s.press(".pane.on .past-more");
        pictures_of(&mut s, "2-each-time");
        s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        s.run(300.0);
        plays(&s, &[(ASKED, "say The new honey is in the form, under the ninth field.")]);
        s.press(WAY);
        s.until("the answer", |s| s.each(".pane.on .answer").len() == 2);
        pictures_of(&mut s, "3-went-on");
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_several_other_agents() {
    let mut s = with(&["claude", "codex", "antigravity", "grok", "omp", "devin", "opencode"]);
    quiet(&mut s);
    s.say(ASKED);
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    pictures_of(&mut s, "4-several");
    if !s.all(WAY).is_empty() {
        s.press(WAY);
        pictures_of(&mut s, "5-several-open");
        s.press("#each-time");
        pictures_of(&mut s, "6-several-each-time");
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_accounts_and_other_agents() {
    let mut s = with(&["claude", "codex"]);
    let new = || nova_model::DoAccount::New { agent: "claude".into(), account: "2".into() };
    s.window.nova.act(|d| d.do_account(0, new()));
    let mark = s.folder().join("accounts/claude-2");
    s.until("its folder", |_| mark.exists());
    std::fs::write(mark.join("in"), "").unwrap();
    s.window.nova.act(|d| d.do_account(0, new()));
    s.until("signed in", |s| {
        s.window.nova.desk.accounts(0, "claude").and_then(|it| it.get("2")).is_some_and(|it| it.signed_in == Some(true))
    });
    quiet(&mut s);
    let all = [("Count the lids", "used 300 40 108\nsay Twelve."), ("Count the labels", "used 300 12 108\nsay Fifty.")];
    plays(&s, &all);
    used(&mut s, "Opus 5.6", all[0].0);
    s.window.nova.act(|d| d.do_account(0, nova_model::DoAccount::Use { agent: "claude".into(), account: "2".into() }));
    used(&mut s, "Opus 5.6", all[1].0);
    s.press("#usage");
    s.until("both cards", |s| s.all("[id^=\"plan-more-claude\"]").len() == 2);
    pictures_of(&mut s, "7-usage");
    // Another size of the window shuts a menu.
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| d.set("frame", look.key()));
        s.window.ui.set_viewport(860.0, 900.0, 2.0);
        s.run(400.0);
        s.press("[id=\"plan-more-claude@2\"]");
        s.run(400.0);
        s.still(&format!("65-8-usage-dots-{}-860", look.key()));
        s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        s.run(300.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    plays(&s, &[(ASKED, "limit 90")]);
    s.press("#new-tab");
    s.run(200.0);
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    s.say(ASKED);
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    s.press(WAY);
    pictures_of(&mut s, "9-accounts-open");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_comes_by_itself() {
    let mut s = with(&["claude", "codex"]);
    quiet(&mut s);
    // It meets the limit in the middle of its work, and stands there.
    let till = "Why does the till charge twice";
    plays(&s, &[(till, "say It sends the sum once more when the line breaks.\nlimit 60")]);
    s.say(till);
    s.until("its limit", |s| s.says(".pane.on").contains("limit reached") || !s.all(".pane.on .goes-on").is_empty());
    pictures_of(&mut s, "10-cut-off");
    if s.all("[id^=\"goes-on-each-\"]").is_empty() {
        return;
    }
    plays(
        &s,
        &[
            (ASKED, "say The new honey is in the form, under the ninth field."),
            (nova_model::TAKES_OVER, "say It is sent once now, however often the line breaks."),
        ],
    );
    s.press("[id^=\"goes-on-each-\"]");
    s.run(300.0);
    s.press("#each-time");
    s.until("it goes on", |s| speaks(s).len() == 1);
    s.press("#new-tab");
    s.run(200.0);
    s.window.nova.act(|d| d.begin_with(0, "claude"));
    s.say(ASKED);
    s.until("the answer", |s| !s.all(".pane.on .answer").is_empty());
    pictures_of(&mut s, "11-by-itself");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_one_that_cannot_begin() {
    let mut s = with(&["claude", "codex"]);
    quiet(&mut s);
    s.say(ASKED);
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    let thing = s.window.nova.here().unwrap();
    let broken = nova_model::Pick { agent: "codex".into(), model: Some("broken".into()), effort: None };
    s.window.nova.act(|d| d.pick(thing, broken));
    s.run(200.0);
    s.press(".pane.on .switch-now");
    s.until("why", |s| s.says(".pane.on .talk").contains("couldn't start."));
    s.until("it waits again", |s| s.says(".pane.on .talk-does").contains("Limit resets"));
    pictures_of(&mut s, "12-cannot-begin");
}
