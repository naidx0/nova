//! Every screen with an agent in it, with each of the six that people use most: what its program can do and nothing more, in its
//! own words and with its own mark. `NOVA_PICTURES=<folder>`, run with `--ignored`.

use nova_model::{Pick, Rights};
use serde_json::{Value, json};
use stencil_ui::PointerButton::Secondary;
use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const SIX: [&str; 6] = ["claude", "codex", "antigravity", "grok", "omp", "devin"];
const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };
const WIDE: (f32, f32) = (1100.0, 760.0);

/// As their drivers say it. Of Devin nobody knows yet, so it can as little as the protocol promises.
fn six(there: bool) -> Value {
    let one = |name: &str, label: &str, models: &[&str], cannot: &[&str], holds: bool| {
        let models: Vec<_> =
            models.iter().map(|it| json!({"name": it, "efforts": ["low", "medium", "high"]})).collect();
        let can: serde_json::Map<_, _> = cannot.iter().map(|it| ((*it).to_owned(), json!(false))).collect();
        let version = there.then_some("1.0.0");
        json!({"name": name, "label": label, "version": version, "signed_in": there, "models": models, "can": can,
            "holds": holds, "accounts": matches!(name, "claude" | "codex")})
    };
    json!([
        one("claude", "Claude Code", &["Opus 5.6", "Sonnet 5.6"], &[], true),
        one("codex", "Codex", &["GPT-6.3 Astra", "GPT-6.2 Sol"], &["take_back"], true),
        one(
            "antigravity",
            "Antigravity",
            &["Gemini 4 Neon", "Gemini 4 Argon"],
            &["steer", "take_back", "ask", "plan", "shorten"],
            false,
        ),
        one("grok", "Grok Build", &["Grok 4.7", "Grok 4.6"], &["take_back", "shorten"], true),
        one("omp", "OMP", &["Llama 5 Scout", "Qwen 4 Coder"], &[], true),
        one("devin", "Devin", &["SWE-2", "SWE-2 Flash"], &["steer", "take_back", "ask", "plan", "shorten"], false),
    ])
}

fn screen(there: bool) -> Screen {
    let s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), six(there).to_string()).unwrap();
    });
    let mut s = s;
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 5 && all.iter().all(|it| !it.silent()))
    });
    s.window.ui.set_viewport(WIDE.0, WIDE.1, 1.0);
    s
}

pub fn with(agent: &str) -> Screen {
    let mut s = screen(true);
    s.window.nova.act(|d| d.begin_with(0, agent));
    s.key(Key::Char('t'), CTRL);
    s.run(300.0);
    s
}

fn rests(s: &mut Screen) {
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(500.0);
}

#[test]
#[ignore = "pictures"]
fn pictures_of_the_six_at_work() {
    for agent in SIX {
        let mut s = with(agent);
        s.still(&format!("six-{agent}-1-box"));
        s.press(".model");
        s.run(400.0);
        s.still(&format!("six-{agent}-2-models"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);

        s.say("full 42\nused 300 34 108\nsay The rows are drawn twice. I look at both places.\nplan Read the till, Mend the rows, Run the tests\nhelp a asks Explore | Check the prices | Read all of them.\nhelp a behind\nrun cargo test\nwait");
        s.until("a helper", |s| s.says(".answer").contains("drawn twice"));
        s.run(600.0);
        s.types("say And the tea");
        s.run(300.0);
        s.still(&format!("six-{agent}-3-typed"));
        s.key(Key::Enter, Modifiers::default());
        s.run(3000.0);
        s.still(&format!("six-{agent}-4-works"));
        if let Some(it) = s.all("[id^=\"crew-\"]").first().copied() {
            s.press_with(it, stencil_ui::PointerButton::Primary);
            s.run(500.0);
            s.still(&format!("six-{agent}-5-helpers"));
        }
    }
}

#[test]
#[ignore = "pictures"]
fn pictures_of_what_the_six_ask_and_of_their_memory() {
    for agent in SIX {
        let mut s = with(agent);
        s.asks_first();
        s.say("full 42\nask rm -r old");
        s.until("a question", |s| !s.all(".question").is_empty());
        s.run(500.0);
        s.still(&format!("six-{agent}-6-asks"));
        let here = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.stop(here));
        rests(&mut s);
        if let Some(it) = s.all("[id^=\"says-context-\"], [id^=\"says-line-context-\"]").first().copied() {
            s.press_with(it, stencil_ui::PointerButton::Primary);
            s.run(500.0);
            s.still(&format!("six-{agent}-7-memory"));
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
        }
        s.types("/");
        s.run(800.0);
        s.still(&format!("six-{agent}-8-slash"));
        s.backspace();
        let line = s.one(".tab.on");
        s.press_with(line, Secondary);
        s.run(400.0);
        s.still(&format!("six-{agent}-9-menu"));
    }
}

/// An agent wants the prices in the person's Chrome. Its page stands beside its talk, and nobody was asked.
#[test]
#[ignore = "pictures"]
fn pictures_of_an_agent_that_uses_novas_browser() {
    for look in ["night", "ultra"] {
        let mut s = with("claude");
        let plays = json!({"What does the big box cost?":
            "say I look at the prices.\nreaches https://example.com/prices\nsay The big box costs 24 euros, with delivery."});
        std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
        s.window.nova.act(|d| {
            d.set("frame", look);
        });
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.say("What does the big box cost?");
        s.until("its words", |s| s.says(".pane").contains("24 euros"));
        rests(&mut s);
        assert!(s.all(".question").is_empty(), "nobody is asked");
        assert_eq!(
            s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Page { .. })).count(),
            1
        );
        for (wide, high) in [(1440.0, 900.0), (860.0, 700.0)] {
            s.still_at(&format!("browser-{look}-talk-{wide}"), wide, high);
        }
        assert!(!s.says(".pane").contains("ot allowed"), "nobody refused it: {}", s.says(".pane"));
        for (wide, high) in [(1440.0, 900.0), (860.0, 700.0)] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(300.0);
            crate::control::to_setting(&mut s.window.nova, "agents-use");
            s.run(500.0);
            s.still_at(&format!("browser-{look}-settings-{wide}"), wide, high);
        }
    }
}

/// What the person lets agents do counts for all of them, and two of them cannot be told.
#[test]
#[ignore = "pictures"]
fn pictures_of_the_six_that_are_held() {
    for agent in ["codex", "antigravity"] {
        let mut s = with(agent);
        s.window.nova.act(|d| d.let_agents(0, Rights::Asks));
        s.run(300.0);
        s.press(".model");
        s.run(400.0);
        s.still(&format!("six-{agent}-held-1-models"));
        s.key(Key::Escape, Modifiers::default());
        s.say("say Hello");
        s.until("an answer, or why there is none", |s| !s.all(".answer, .row-ended, .ended").is_empty());
        rests(&mut s);
        s.still(&format!("six-{agent}-held-2-sent"));
    }
}

#[test]
#[ignore = "pictures"]
fn pictures_of_the_places_with_all_six() {
    let mut s = with("grok");
    s.press("#settings");
    s.run(500.0);
    for (n, it) in s.all(".settings-kinds button, .set-nav button").into_iter().enumerate() {
        s.press_with(it, stencil_ui::PointerButton::Primary);
        s.run(400.0);
        s.still(&format!("six-all-settings-{n}"));
    }
    s.still("six-all-settings");
    s.key(Key::Escape, Modifiers::default());
    s.press("#connections");
    s.run(800.0);
    s.still("six-all-connections");
    s.key(Key::Escape, Modifiers::default());
    s.window.nova.act(|d| d.go(nova_desk::View::Usage));
    s.run(800.0);
    s.still("six-all-usage");

    let mut s = screen(false);
    s.run(600.0);
    s.still("six-none-box");
    s.window.nova.act(|d| d.go(nova_desk::View::Usage));
    s.run(800.0);
    s.still("six-none-usage");
    s.press("#nova-tile");
    s.run(800.0);
    s.still("six-none-nova");
}

#[test]
fn a_session_begins_with_the_one_of_the_six_that_was_chosen() {
    for agent in SIX {
        let s = with(agent);
        let here = s.window.nova.here().unwrap();
        assert_eq!(s.window.nova.desk.pick_of(here).map(|it: Pick| it.agent).as_deref(), Some(agent));
        let label = six(true).as_array().unwrap().iter().find(|it| it["name"] == agent).unwrap()["label"].clone();
        let ready = s.window.nova.desk.ready(here).unwrap();
        assert!(ready.starts_with(label.as_str().unwrap()), "who will answer is named first: {ready}");
    }
}
