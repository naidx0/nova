use nova_model::Rights;
use serde_json::json;
use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };

/// One that can be told both, one that can be told to ask only, and one that can be told nothing.
fn screen(told: bool) -> Screen {
    let one = |name: &str, label: &str, asks: bool, reads: bool| {
        json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "models": [format!("{label} One")],
            "can": {"holds_asks": asks && told, "holds_reads": reads && told}})
    };
    let all =
        json!([one("both", "Both", true, true), one("asks", "Asks", true, false), one("none", "None", false, false)]);
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        if !told {
            // The one that is always listed says nothing of it either.
            std::fs::write(data.join("free"), "").unwrap();
        }
        std::fs::write(data.join("agents.json"), all.to_string()).unwrap();
    });
    s.until("who is here", |s| {
        s.window.nova.desk.agents_at(0).is_some_and(|all| all.len() > 2 && all.iter().all(|it| !it.silent()))
    });
    s
}

const LINE: &str = ".pane.on .talk-held";

fn begins(s: &mut Screen, agent: &str, rights: Rights) {
    s.window.nova.act(|d| d.let_agents(0, rights));
    s.window.nova.act(|d| d.begin_with(0, agent));
    s.key(Key::Char('t'), CTRL);
    s.run(500.0);
}

#[test]
fn an_agent_that_cannot_be_held_says_so_before_one_sends() {
    let mut s = screen(true);
    for (agent, rights, says, way) in [
        ("both", Rights::All, "", ""),
        ("both", Rights::Asks, "", ""),
        ("both", Rights::Reads, "", ""),
        ("asks", Rights::All, "", ""),
        ("asks", Rights::Asks, "", ""),
        ("asks", Rights::Reads, "cannot be told to only read", "Let agents ask first"),
        ("none", Rights::All, "", ""),
        ("none", Rights::Asks, "cannot be told to ask first", "Let agents do everything"),
        ("none", Rights::Reads, "cannot be told to only read", "Let agents do everything"),
    ] {
        begins(&mut s, agent, rights);
        let line = if s.all(LINE).is_empty() { String::new() } else { s.says(LINE) };
        assert!(line.contains(says) && line.contains(way), "{agent} {rights:?}: {line}");
        assert_eq!(line.is_empty(), says.is_empty(), "{agent} {rights:?}: {line}");
        let ready = s.says(".pane.on .now-ready").to_lowercase();
        assert_eq!(
            ready.contains(agent),
            says.is_empty(),
            "who would not answer is not ready: {agent} {rights:?}: {ready}"
        );
    }
}

#[test]
fn both_ways_out_of_it_are_a_press_away() {
    let mut s = screen(true);
    begins(&mut s, "asks", Rights::Reads);
    s.still("held-line");
    s.window.ui.set_viewport(480.0, 800.0, 2.0);
    s.run(500.0);
    s.still("held-line-narrow");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(500.0);
    s.tap(".pane.on .talk-held [data-does=\"other\"]");
    s.run(500.0);
    let heads = s.each(".models-of");
    let rests = |name: &str| heads.iter().find(|it| it.starts_with(name)).unwrap().contains("cannot only read");
    assert_eq!((rests("Both"), rests("Asks"), rests("None")), (false, true, true), "{heads:?}");
    s.still("held-models");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);

    s.tap(".pane.on .talk-held [data-does=\"lets\"]");
    s.until("it can be told that", |s| s.all(LINE).is_empty());
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::Asks));
    let (_, back) = s.window.nova.way().expect("it counts for all of them, so it can be taken back");
    back(&mut s.window.nova);
    s.until("as it was", |s| !s.all(LINE).is_empty());
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::Reads));
}

/// An engine from before this was told says of nobody that they can. That is no reason to warn of all of them.
#[test]
fn an_older_engine_warns_of_nobody() {
    let mut s = screen(false);
    begins(&mut s, "both", Rights::Reads);
    assert!(s.all(LINE).is_empty(), "{}", s.says(LINE));
}
