//! The settings, a little at a time: short pages, what is rare behind one line, and a field that finds all of it.

use stencil_ui::{Key, Modifiers};

use crate::tests::Screen;

const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const PAGES: [&str; 5] = ["appearance", "agents", "browser", "notifications", "computers"];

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
        let rare = |key: &&str| s.window.nova.desk.setting(key).is_some_and(|it| it.is_rare());
        assert!(!few.iter().any(rare), "{name}: nobody changed one of them yet: {few:?}");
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
    for (key, name) in [("visits", "browser"), ("help-learns", "appearance"), ("calls", "notifications")] {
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
    super::open(&mut s.window.nova, super::List::Computers);
    s.run(600.0);
    let [x, _, w, _] = s.rect(s.one("#list-computers.on"));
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
    // The arrows are for the words.
    s.key(Key::Left, PLAIN);
    s.key(Key::Right, PLAIN);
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

/// What a person changed they want to find again, and nothing moves under the pointer that changed it.
#[test]
fn a_rare_setting_that_was_changed_stands_at_once_the_next_time() {
    let mut s = opened();
    page(&mut s, "browser");
    assert!(!there(&s).contains(&"visits"));
    s.press("#settings-more");
    s.run(600.0);
    let more = s.rect(s.one("#settings-more"));
    s.press("#visits");
    s.run(400.0);
    assert_eq!(s.rect(s.one("#settings-more")), more, "it stays where it was pressed");
    page(&mut s, "appearance");
    page(&mut s, "browser");
    assert!(there(&s).contains(&"visits"), "{}", s.says(".settings-page"));
    assert!(!there(&s).contains(&"agents-pages"));
    s.press("#visits");
    page(&mut s, "appearance");
    page(&mut s, "browser");
    assert!(!there(&s).contains(&"visits"), "it is as it was at first");
}

/// Else one has to open each to find out.
#[test]
fn more_says_what_lies_in_it() {
    let mut s = opened();
    for (name, has) in [
        (
            "appearance",
            "names, old tabs and sessions, help while you write, the line under the box, the line at the bottom",
        ),
        ("agents", "other programs"),
        ("browser", "your history, where agents work, what they open"),
        ("computers", "no telemetry, tell us what broke"),
    ] {
        page(&mut s, name);
        let says = s.says("#settings-more");
        assert!(says.starts_with(&format!("More: {has}")), "{name}: {says}");
        s.press("#settings-more");
        s.run(600.0);
        assert_eq!(s.says("#settings-more"), "Less");
    }
}

#[test]
fn there_are_eight_pages_and_the_last_one_is_this_computer() {
    let mut s = opened();
    let names = s.each(".set-list-name");
    let this = if cfg!(target_os = "macos") { "This Mac" } else { "This PC" };
    assert_eq!(names, ["Set up", "Look", "Agents", "Browser", "Notifications", "Connections", "Keys", this]);
    page(&mut s, "computers");
    assert!(
        s.says(".settings-page").starts_with(concat!("Nova ", env!("CARGO_PKG_VERSION"))),
        "{}",
        s.says(".set-page")
    );
}

/// Not only ours.
#[test]
fn typing_finds_by_the_words_that_people_use() {
    let mut s = opened();
    for (words, says) in [
        ("dark", "Theme"),
        ("dark mode", "Theme"),
        ("background color", "Theme"),
        ("font size", "Size in percent"),
        ("zoom", "Size in percent"),
        ("bigger text", "Size in percent"),
        ("sidebar", "Slim list"),
        ("sound", "In other programs, say when something needs you"),
        ("mute", "In other programs, say when something needs you"),
        ("badge", "Number on the app icon"),
        ("password", "Agents use your sign-ins"),
        ("password", "Connections"),
        ("login", "Agents use your sign-ins"),
        ("cookies", "Agents use your sign-ins"),
        ("chrome", "Agents use"),
        ("search engine", "Search the web with"),
        ("permission", "What agents may do"),
        ("default model", "New sessions begin with"),
        ("autocomplete", "Tab finishes the word"),
        ("spell", "Put clear slips right"),
        ("delete", "Take Nova off this computer"),
        ("uninstall", "Take Nova off this computer"),
        ("privacy", "No telemetry"),
        ("bug", "Tell us what broke"),
        ("help", "Tell us what broke"),
        ("version", "Updates of Nova"),
        ("where are my files", "Your work is kept in"),
        ("shortcut", "Keys"),
        ("phone", "Connections"),
        ("gmail", "Connections"),
    ] {
        // What cannot be taken off here has no line, on its page either.
        if says.starts_with("Take Nova off") && !crate::setup::can_go() {
            continue;
        }
        s.press("#settings-find");
        s.instead(words);
        s.run(200.0);
        assert!(s.says(".settings-page").contains(says), "{words}: {}", s.says(".settings-page"));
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
