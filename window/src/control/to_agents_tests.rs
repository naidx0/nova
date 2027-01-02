//! The ways that lead to the one page for agents: the list of models, the settings and the plans.

use stencil_icons::{IconHandle, IconSet};
use stencil_ui::{Key, Modifiers, NodeId};

use super::roster_tests::{page, plans, seven};
use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
/// What is set once for all agents, and stood in the settings.
const FOR_ALL: [&str; 4] = ["agents-may", "begins-with", "resumes", "renews"];

fn leads(s: &mut Screen, from: &str) {
    s.run(600.0);
    assert_eq!(s.all("#open-agents").len(), 1, "{from} leads to the page: {}", s.text());
    assert!(s.all(".models, .set, .pop:not(.closing)").is_empty(), "{from}: nothing lies over it");
}

fn there(s: &Screen, key: &str) -> bool {
    !s.all(&format!(".roster #{key}, .roster [id^='{key}-']")).is_empty()
}

#[test]
fn the_list_of_models_ends_with_the_way_to_the_page_for_agents() {
    let mut s = seven();
    for by_key in [false, true] {
        s.key(Key::Char('t'), Modifiers { primary: true, ..PLAIN });
        s.run(400.0);
        s.press(".pane.on .box .model");
        s.run(500.0);
        assert_eq!(s.says(".models-add"), "Add or manage agents");
        if by_key {
            s.key(Key::Up, PLAIN);
            while !s.window.ui.has_class(s.one(".models-add"), "on") {
                s.key(Key::Up, PLAIN);
            }
            s.key(Key::Enter, PLAIN);
        } else {
            s.press(".models-add");
        }
        leads(&mut s, "the list");
    }
}

#[test]
fn agents_in_the_settings_is_the_way_to_their_page_and_no_second_place() {
    let mut s = seven();
    s.press("#settings");
    s.run(400.0);
    assert_eq!(s.says("#to-agents-page"), "Agents");
    let arrow = |s: &mut Screen, id: &str| s.rect(s.one(&format!("{id} .ico:not(.set-mark)")))[0];
    assert_eq!(
        arrow(&mut s, "#to-agents-page"),
        arrow(&mut s, "#to-connections"),
        "both arrows stand at the same edge"
    );
    s.press("#to-agents-page");
    leads(&mut s, "the settings");
    for key in FOR_ALL {
        assert!(there(&s, key), "{key} stands at the end of the page: {}", s.says(".roster"));
    }
    // They come after every agent, once.
    let last = s.all(".roster-row").into_iter().map(|it| s.rect(it)[1]).fold(0.0, f32::max);
    for key in ["begins-with", "resumes", "renews"] {
        assert!(s.rect(s.one(&format!("#{key}")))[1] > last, "{key}");
    }
    let was = s.window.nova.desk.renews();
    let renews = s.one("#renews");
    s.window.ui.scroll_into_view(renews, stencil_ui::ScrollBlock::Center);
    s.run(100.0);
    s.press("#renews");
    s.run(200.0);
    assert_ne!(s.window.nova.desk.renews(), was);
    // What is left there is about sessions, and none of these.
    s.sheet("sessions");
    for key in FOR_ALL {
        assert!(s.all(&format!(".set-page #{key}, .set-page [id^='{key}-']")).is_empty(), "{key}");
    }
    assert!(!s.all(".set-page #import-sessions").is_empty() && !s.all(".set-page #names").is_empty());
}

#[test]
fn whoever_looks_for_a_setting_of_agents_is_led_to_it_on_their_page() {
    let mut s = seven();
    for (words, name, key) in [
        ("plan limit", "Resume automatically when a plan limit resets", "resumes"),
        ("update agents", "Update agents automatically", "renews"),
        ("permissions", "Agent permissions", "agents-may"),
    ] {
        s.press("#settings");
        s.run(400.0);
        s.press("#settings-find");
        s.types(words);
        s.run(400.0);
        let all = s.all(".settings-goes-there");
        let it = all.into_iter().find(|it| s.window.ui.text_content(*it) == name);
        let it = it.unwrap_or_else(|| panic!("{words}: {}", s.says(".settings-page")));
        s.press_with(it, stencil_ui::PointerButton::Primary);
        leads(&mut s, words);
        let on = s.window.ui.focused().unwrap();
        let id = s.window.ui.attr(on, "id").and_then(|it| it.text()).unwrap_or_default().to_string();
        assert!(id.starts_with(key), "{words}: the keyboard is on {id}");
        let ([_, y, _, h], [_, top, _, high]) = (s.rect(on), s.rect(s.one(".shop-side")));
        assert!(y >= top && y + h <= top + high, "{words}: {id} at {y}");
    }
}

#[test]
fn the_plans_have_one_way_to_the_page_and_no_list_of_their_own() {
    let mut s = seven();
    s.press("#usage");
    plans(&mut s);
    s.run(400.0);
    assert_eq!(s.says("#usage-agents"), "Add or manage agents");
    assert!(s.all(".usage-join").is_empty(), "who could be added stands on the page for agents");
    s.press("#usage-agents");
    leads(&mut s, "the plans");
    // An account that is signed out stood among the plans. Here one signs in to it as well.
    s.press("#program-0");
    s.run(500.0);
    let out = s.all("#open-program-0 .seat").into_iter().find(|it| s.window.ui.text_content(*it).starts_with("Old"));
    let press = s.part(out.unwrap_or_else(|| panic!("{}", s.says(".roster"))), "[data-does=sign-in]");
    s.press_with(press, stencil_ui::PointerButton::Primary);
    let terminal =
        |s: &Screen| s.window.nova.desk.things().any(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
    s.until("its sign-in", terminal);
    // The menu of an account there has it last but one: what takes something away stays the last.
    s.press("#usage");
    s.run(400.0);
    s.press("#plan-more-codex");
    s.run(300.0);
    s.choose("Manage agents");
    leads(&mut s, "the menu of an account");
}

/// The filled hexagon is Nova's own agent alone. All agents together have a sign of their own.
#[test]
fn all_agents_together_are_no_hexagon() {
    let sign = |s: &Screen, at: NodeId| {
        let ui = &s.window.ui;
        let root = ui.query_all_in(at, ".ico").unwrap().first().copied();
        let root = root.unwrap_or_else(|| panic!("no sign: {}", ui.text_content(at)));
        IconHandle { root }.current(ui).expect("a drawing of the set").name()
    };
    let mut s = seven();
    let mut seen = vec![];
    let mut looks = |s: &Screen, what: &str| seen.push((what.to_owned(), sign(s, s.one(what))));

    page(&mut s);
    looks(&s, "#open-agents .shop-of .shop-sign");
    s.home();
    looks(&s, "#to-agents .shop-sign");
    s.every();
    looks(&s, "#add-agent");
    crate::control::open(&mut s.window.nova, crate::control::List::Appearance);
    s.run(500.0);
    looks(&s, "#to-agents-page");
    s.key(Key::Escape, PLAIN);
    s.press("#usage");
    plans(&mut s);
    s.press("#plan-more-codex");
    s.run(300.0);
    let lines = s.all(".pop:not(.closing) [role=\"menuitem\"]");
    let last = lines.into_iter().find(|it| s.window.ui.text_content(*it).contains("Manage agents")).unwrap();
    seen.push(("Manage agents".into(), sign(&s, last)));

    for (what, drawn) in seen {
        assert_eq!(drawn, "agents", "{what}: one sign for all of them, and not the hexagon");
    }
    assert_eq!(crate::control::came::picture(nova_model::brain::Kind::Agent).name(), "agents");
}

#[test]
fn the_page_keeps_its_end_in_every_width() {
    let mut s = seven();
    page(&mut s);
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 1600.0, 1.0);
        s.run(400.0);
        let [x, _, w, _] = s.rect(s.one(".roster"));
        let all = s.all(".roster .settings-line, .roster .may-one");
        assert!(all.len() > 5, "{wide}: what is set for all agents stands there");
        for it in all {
            let [left, _, width, _] = s.rect(it);
            assert!(left >= x - 0.5 && left + width <= x + w + 0.5, "{wide}: {}", s.window.ui.text_content(it));
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_the_ways_to_the_page() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 1000.0), (480.0, 900.0)];
    let mut s = seven();
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", look));
        s.key(Key::Char('t'), Modifiers { primary: true, ..PLAIN });
        s.run(400.0);
        s.press(".pane.on .box .model");
        s.run(500.0);
        s.shots(&format!("to-agents-models-{look}"), &SIZES, 400.0);
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
        s.sheet("sessions");
        s.shots(&format!("to-agents-settings-{look}"), &SIZES, 400.0);
        s.key(Key::Escape, PLAIN);
        s.run(400.0);
        s.press("#usage");
        plans(&mut s);
        s.over_nothing();
        s.shots(&format!("to-agents-plans-{look}"), &SIZES, 400.0);
        page(&mut s);
        let last = s.one("#renews");
        s.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::End);
        s.over_nothing();
        s.shots(&format!("to-agents-end-{look}"), &SIZES, 400.0);
    }
}
