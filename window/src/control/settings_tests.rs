//! The settings, a little at a time: short pages, what is rare behind one line, and a field that finds all of it.

use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const PAGES: [&str; 5] = ["look", "agents", "browser", "notifications", "this-nova"];

fn opened() -> Screen {
    let mut s = Screen::new();
    s.until("who can answer", |s| s.window.nova.desk.setting("begins-with").is_some());
    s.press("#settings");
    s.run(400.0);
    s
}

fn page(s: &mut Screen, name: &str) {
    s.press(&format!("#list-{name}"));
    s.run(400.0);
}

/// What sets it, by its names for the code.
fn there(s: &Screen) -> Vec<&'static str> {
    let has = |it: &nova_desk::settings::Setting| {
        let first = it.all.first().map_or(String::new(), |one| format!(", .set-page #{}-{}", it.key, one.0));
        let may = if it.key == "agents-may" { ", .set-page .may-do" } else { "" };
        !s.all(&format!(".set-page #{}{first}{may}", it.key)).is_empty()
    };
    s.window.nova.desk.settings().iter().filter(|it| has(it)).map(|it| it.key).collect()
}

/// "Only show you a certain amount of what you need to see at once."
#[test]
fn each_setting_is_on_one_page_and_a_page_begins_with_a_few() {
    let mut s = opened();
    let mut found = vec![];
    for name in PAGES {
        page(&mut s, name);
        let few = there(&s);
        assert!(few.len() <= 5, "{name}: {few:?}");
        if !s.all("#settings-more").is_empty() {
            s.press("#settings-more");
            s.run(600.0);
        }
        let all = there(&s);
        assert!(few.iter().all(|it| all.contains(it)), "{name}: what was there stays");
        found.extend(all);
    }
    let mut all: Vec<_> = s.window.nova.desk.settings().iter().map(|it| it.key).collect();
    all.sort_unstable();
    found.sort_unstable();
    assert_eq!(found, all);
}

/// The one that a person looks for is there, and not a line that they have to open first.
#[test]
fn whoever_is_led_to_a_rare_setting_sees_it() {
    let mut s = opened();
    for (key, name) in [("visits", "browser"), ("help-learns", "look"), ("calls", "notifications")] {
        super::to_setting(&mut s.window.nova, key);
        s.run(600.0);
        assert_eq!(s.all(&format!("#list-{name}.on")).len(), 1, "{key}: {}", s.says(".set-page"));
        let it = s.one(&format!("#{key}"));
        assert_eq!(s.window.ui.focused(), Some(it), "{key}");
        let ([_, y, _, h], [_, top, _, high]) = (s.rect(it), s.rect(s.one(".centre-scroll")));
        assert!(y >= top && y + h <= top + high, "{key} at {y} in {top} {high}");
    }
    // In a narrow window its name is seen in the row above, too.
    s.window.ui.set_viewport(480.0, 700.0, 1.0);
    super::open(&mut s.window.nova, super::List::This);
    s.run(600.0);
    let [x, _, w, _] = s.rect(s.one("#list-this-nova.on"));
    assert!(x >= 0.0 && x + w <= 480.0, "at {x}, {w} wide");
    s.window.ui.set_viewport(1200.0, 800.0, 1.0);
    s.run(300.0);
    // The next page begins short again.
    page(&mut s, "browser");
    assert!(s.all("#visits").is_empty() && !s.all("#settings-more").is_empty());
}

#[test]
fn typing_finds_a_setting_and_it_can_be_pressed_there() {
    let mut s = opened();
    s.press("#settings-find");
    s.types("history");
    s.run(400.0);
    assert_eq!(there(&s), ["visits"]);
    let was = s.window.nova.desk.shows_visits();
    s.press("#visits");
    s.run(200.0);
    assert_ne!(s.window.nova.desk.shows_visits(), was);
    // Escape is for the words first, and then for the settings.
    s.press("#settings-find");
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(s.all("#visits").is_empty() && !s.all("#settings-find").is_empty());
    s.types("no such thing");
    s.run(400.0);
    assert_eq!(s.says(".settings-page"), "Nothing by that name");
    s.key(Key::Escape, PLAIN);
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(s.all("#settings-find").is_empty(), "the settings are shut");
}

/// What is no switch and no choice is found as well, by the page that has it.
#[test]
fn typing_finds_the_other_lines_too() {
    let mut s = opened();
    for (words, says, sees) in [
        ("folder", "Your work is kept in", "#show-work"),
        ("update", "Updates of Nova", "#nova-news"),
        ("shortcuts", "Keys", ".settings-keys"),
    ] {
        s.press("#settings-find");
        s.types(words);
        s.run(400.0);
        let row = s.all(".settings-goes-there").into_iter().find(|it| s.window.ui.text_content(*it).starts_with(says));
        s.press_with(
            row.unwrap_or_else(|| panic!("{words}: {}", s.says(".settings-page"))),
            stencil_ui::PointerButton::Primary,
        );
        s.run(600.0);
        assert!(s.window.nova.desk.over() == nova_desk::Over::Settings);
        let field = s.one("#settings-find");
        assert_eq!(s.window.ui.input_value(field), "", "{words}");
        assert!(!s.all(sees).is_empty(), "{words}: {}", s.says(".set-page"));
    }
}

#[test]
fn the_field_and_every_page_are_there_in_a_small_window() {
    let mut s = opened();
    s.window.ui.set_viewport(480.0, 700.0, 1.0);
    s.run(400.0);
    let [x, y, w, h] = s.rect(s.one("#settings-find"));
    assert!(x >= 0.0 && x + w <= 480.0 && y >= 0.0 && h > 0.0, "{x} {y} {w} {h}");
    // One sees that there are more of them than there is room for.
    let cut = s.all(".set-list").into_iter().any(|it| {
        let ([x, _, w, _], [left, _, room, _]) = (s.rect(it), s.rect(s.one(".set-lists")));
        x + 16.0 < left + room && x + w > left + room
    });
    assert!(cut, "the last name that shows ends before the row does");
    for name in PAGES {
        // The row of the pages goes on sideways.
        let there = s.one(&format!("#list-{name}"));
        s.window.ui.scroll_into_view(there, stencil_ui::ScrollBlock::Nearest);
        s.run(300.0);
        page(&mut s, name);
        let [x, _, w, _] = s.rect(s.one(&format!("#list-{name}")));
        assert!(x >= 0.0 && x + w <= 480.0, "{name} at {x}, {w} wide");
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_the_short_pages() {
    let mut s = opened();
    let shows = |s: &mut Screen, name: &str| {
        for (look, says) in [("night", "night"), ("black", "ultra-black")] {
            s.window.nova.act(|d| d.set("frame", look));
            s.shots(&format!("124-{name}-{says}"), &[(480.0, 800.0), (1440.0, 900.0)], 500.0);
        }
    };
    for name in PAGES {
        page(&mut s, name);
        shows(&mut s, name);
        if !s.all("#settings-more").is_empty() {
            s.press("#settings-more");
            shows(&mut s, &format!("{name}-more"));
        }
    }
    s.press("#settings-find");
    s.types("sign");
    shows(&mut s, "find");
}
