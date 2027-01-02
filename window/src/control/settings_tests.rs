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
    if PAGES.contains(&name) && s.all(&format!("#list-{name}")).is_empty() {
        s.press("#list-general");
        s.run(400.0);
    }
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
    for (key, name) in [("visits", "browser"), ("help-learns", "agents"), ("calls", "notifications")] {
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
        ("appearance", "the line under the box, the line at the bottom"),
        ("agents", "names, old tabs and sessions, help while you write, other programs"),
        ("browser", "where agents work, what they open, your history"),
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

/// "Should kind of have a dropdown in general and each separate part under it."
#[test]
fn general_folds_out_with_its_parts_under_it_and_stays_as_i_left_it() {
    const PARTS: [&str; 5] = ["Appearance", "Agents", "Browser", "Notifications", "Computers"];
    let mut s = opened();
    let names = |s: &Screen| s.each(".set-list-name");
    let open = |s: &Screen| {
        s.window.ui.attr(s.one("#list-general"), "aria-expanded").and_then(|it| it.text()).as_deref() == Some("true")
    };
    assert_eq!(names(&s), ["Set up", "General", "Connections", "Keys"]);
    assert!(!open(&s));
    s.press("#list-general");
    s.run(400.0);
    let all: Vec<_> = ["Set up", "General"].into_iter().chain(PARTS).chain(["Connections", "Keys"]).collect();
    assert_eq!(names(&s), all);
    assert!(open(&s) && s.says(".set-head h2") == "Appearance", "the first of them shows");
    // All signs are in one column, so what comes after the parts stands apart from them.
    let top = |s: &mut Screen, name: &str| s.rect(s.one(&format!("#list-{name}")))[1];
    let inside = top(&mut s, "computers") - top(&mut s, "notifications");
    assert!(s.rect(s.one("#to-connections"))[1] - top(&mut s, "computers") > inside + 8.0);
    s.press("#list-browser");
    s.run(200.0);
    s.press("#list-general");
    s.run(400.0);
    assert_eq!(names(&s).len(), 4);
    assert_eq!((s.says(".set-head h2"), s.all("#list-general.on").len()), ("Browser".into(), 1), "its page stays");
    // Folded, and so it is the next time, also for who opens the gear where a part of it shows.
    let mut s = s.again();
    s.press("#settings");
    s.run(400.0);
    assert_eq!(names(&s).len(), 4);
    // A way that leads into it opens it.
    super::to_setting(&mut s.window.nova, "calls");
    s.run(400.0);
    assert!(open(&s) && s.all("#list-notifications.on").len() == 1);
    let mut s = s.again();
    s.press("#settings");
    s.run(400.0);
    assert!(open(&s), "and that stays as well");
}

/// "We need to make sure everything is actually ordered correctly": what one changes often is on top, then what belongs
/// together, and what takes something away is last.
#[test]
fn the_lines_of_a_page_stand_in_the_right_order() {
    let mut s = opened();
    for (name, all) in [
        ("appearance", &["frame", "glass", "size", "lines", "slim"][..]),
        (
            "agents",
            &[
                "agents-may",
                "begins-with",
                "resumes",
                "renews",
                "names",
                "tidy-tabs",
                "tidy-sessions",
                "help-words",
                "help-slips",
                "help-next",
                "help-learns",
            ],
        ),
        (
            "browser",
            &["search-with", "bookmarks-bar", "agents-use", "sign-ins", "agents-pages", "agents-open", "visits"],
        ),
        ("notifications", &["calls", "calls-for-all", "number"]),
    ] {
        super::to_setting(&mut s.window.nova, all[0]);
        s.run(400.0);
        if !s.all("#settings-more").is_empty() {
            s.press("#settings-more");
            s.run(600.0);
        }
        let settings = s.window.nova.desk.settings();
        let mut found: Vec<_> = there(&s)
            .into_iter()
            .map(|key| {
                let first = settings
                    .iter()
                    .find(|it| it.key == key)
                    .unwrap()
                    .all
                    .first()
                    .map_or(String::new(), |one| format!(", .set-page #{key}-{}", one.0));
                let may = if key == "agents-may" { ", .set-page .may-do" } else { "" };
                let node = s.all(&format!(".set-page #{key}{first}{may}"))[0];
                (s.rect(node)[1] as i32, key)
            })
            .collect();
        found.sort_unstable();
        let found: Vec<_> = found
            .into_iter()
            .map(|it| it.1)
            .filter(|it| !it.starts_with("line-") && !it.starts_with("foot-") && *it != "brings")
            .collect();
        assert_eq!(found[..all.len().min(found.len())], *all, "{name}");
    }
}

/// "In their iOS apps, let you choose how much glass you want": two that have a name, and all between them by hand and by key.
/// What one pulls shows it at once, and it is so at the next start too.
#[test]
fn one_chooses_how_clear_the_glass_is_and_it_stays_so() {
    let mut s = opened();
    page(&mut s, "appearance");
    let now = |s: &Screen| s.window.nova.desk.setting("glass").map(|it| it.now);
    let own = |s: &Screen| {
        let style = &s.window.ui.node(s.window.ui.root()).style().computed;
        style.var_color("--opens-fill").unwrap().a()
    };
    assert_eq!(now(&s).as_deref(), Some("clear"));
    assert_eq!(s.each("[id^=glass-][role=radio]"), ["Clear", "Tinted"]);
    let clear = own(&s);
    s.press("#glass-tinted");
    s.run(300.0);
    let tinted = own(&s);
    assert!(now(&s).as_deref() == Some("tinted") && tinted > clear + 0.3, "{clear} to {tinted}");
    // By hand, and neither of the two is lit between them.
    let slide = s.one("#glass-slide");
    let [x, y, w, h] = s.rect(slide);
    // The middle of what one pulls goes from 22 behind its one end to 22 before the other.
    let at = |part: f32| (x + 22.0 + (w - 44.0) * part, y + h / 2.0);
    s.carries(at(0.7), at(0.4));
    assert_eq!(now(&s).as_deref(), Some("40% tinted"), "while it is in the hand");
    assert!((clear + 0.1..tinted).contains(&own(&s)), "{}", own(&s));
    s.pulls(at(0.4), at(0.5));
    assert_eq!(now(&s).as_deref(), Some("50% tinted"));
    assert!(s.all("[id^=glass-].on").is_empty());
    let says =
        |s: &Screen, what: &str| s.window.ui.attr(s.one("#glass-slide"), what).unwrap().text().unwrap().into_owned();
    assert_eq!((says(&s, "aria-valuenow"), says(&s, "aria-valuetext")), ("50".into(), "50% tinted".into()));
    // By key.
    s.window.ui.focus(slide);
    for (key, to) in [
        (Key::Right, "55% tinted"),
        (Key::Left, "50% tinted"),
        (Key::Home, "0% tinted"),
        (Key::Left, "0% tinted"),
        (Key::End, "100% tinted"),
        (Key::Right, "100% tinted"),
        (Key::PageDown, "80% tinted"),
    ] {
        s.key(key, PLAIN);
        s.run(50.0);
        assert_eq!(now(&s).as_deref(), Some(to), "{key:?}");
    }
    let was = own(&s);
    s.run(1000.0);
    let mut s = s.again();
    s.run(300.0);
    assert_eq!((now(&s).as_deref(), own(&s)), (Some("80% tinted"), was), "the next start");
    // In a small window all of it has a place.
    s.general();
    for wide in [480.0, 1440.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(500.0);
        let all = ["#glass-clear", "#glass-tinted", "#glass-slide"].map(|it| {
            let it = s.one(it);
            s.rect(it)
        });
        assert!(all.iter().all(|it| it[0] >= 0.0 && it[0] + it[2] <= wide && it[2] > 40.0), "{wide}: {all:?}");
        assert!(all.windows(2).all(|it| it[0][0] + it[0][2] <= it[1][0]), "{wide}, one row: {all:?}");
    }
}

/// Whoever takes the piece of glass has changed nothing yet, wherever on it they took it, and it stays under the hand. However
/// large everything is.
#[test]
fn a_press_on_the_piece_of_glass_changes_nothing_and_it_stays_under_the_hand() {
    let mut s = opened();
    page(&mut s, "appearance");
    s.window.ui.set_viewport(1440.0, 1000.0, 1.0);
    let now = |s: &Screen| s.window.nova.desk.setting("glass").map(|it| it.now).unwrap();
    for size in ["100", "150"] {
        s.window.nova.act(|d| _ = d.set("size", size));
        s.run(400.0);
        for to in ["clear", "tinted", "0% tinted", "100% tinted", "33% tinted"] {
            for part in [0.5, 0.15, 0.85] {
                s.window.nova.act(|d| _ = d.set("glass", to));
                s.run(100.0);
                let knob = s.one(".glass-knob");
                let [x, y, w, h] = s.rect(knob);
                let at = (x + w * part, y + h / 2.0);
                s.pulls(at, at);
                assert_eq!(now(&s), to, "{size}, pressed at {part}");
            }
        }
        // It goes as far as the hand does.
        s.window.nova.act(|d| _ = d.set("glass", "clear"));
        s.run(100.0);
        let knob = s.one(".glass-knob");
        let [x, y, w, h] = s.rect(knob);
        let from = (x + w * 0.8, y + h / 2.0);
        s.carries(from, (from.0 + w, from.1));
        let went = s.rect(knob)[0] - x;
        assert!((went - w).abs() < 1.5, "{size}: the hand went {w}, and it {went}");
        s.pulls(from, from);
        // Beside it, its middle comes to the hand, and at both ends of the way there is nothing further.
        let slide = s.one("#glass-slide");
        let [x, y, w, h] = s.rect(slide);
        for (part, to) in [(0.99, "100% tinted"), (0.01, "0% tinted"), (0.5, "50% tinted")] {
            let at = (x + w * part, y + h / 2.0);
            s.pulls(at, at);
            assert_eq!(now(&s), to, "{size}, pressed at {part} of the way");
        }
    }
}

/// "Why is there a rainbow spectrum on glass?" What the piece of glass lies on is grey from end to end, and one still sees at once how
/// clear it is: what lies there comes through it, less with each step, and nothing where it is solid.
#[test]
fn the_way_of_the_glass_is_grey_and_is_seen_through_the_piece_that_one_pulls() {
    let mut s = opened();
    page(&mut s, "appearance");
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        let all = ["0", "50", "100"].map(|to| {
            s.window.nova.act(|d| _ = d.set("glass", to));
            s.over_nothing();
            s.run(400.0);
            let (slide, knob) = (s.one("#glass-slide"), s.one(".glass-knob"));
            let (way, piece, image) = (s.rect(slide), s.rect(knob), s.image());
            // In the middle of its height, from 8 behind one end to 8 before the other.
            let row = |[x, y, w, h]: [f32; 4]| -> Vec<[u8; 3]> {
                let (from, to) = ((x + 8.0) as u32, (x + w - 8.0) as u32);
                (from..to).map(|x| image.pixel(x, (y + h / 2.0) as u32).rgb().0).collect()
            };
            for dot in row(way) {
                let (low, high) = (dot.iter().min().unwrap(), dot.iter().max().unwrap());
                assert!(high - low <= 2, "{look:?}, {to}: {dot:?} has a colour");
            }
            let light: Vec<_> = row(piece).iter().map(|it| it[1]).collect();
            light.iter().max().unwrap() - light.iter().min().unwrap()
        });
        assert!(all[0] >= 8 && all[0] > all[1] && all[1] > all[2] && all[2] <= 1, "{look:?}: {all:?} come through");
    }
}

/// One line says what it is for, so nobody waits for the box to change.
#[test]
fn it_says_what_the_glass_is_for() {
    let mut s = opened();
    page(&mut s, "appearance");
    let says = |s: &mut Screen| s.sees(".settings-line:has(.glass-row) .settings-about");
    assert_eq!(says(&mut s), ["For menus and pop-ups, not the chat box"]);
    s.window.ui.set_reduced_transparency(true);
    s.run(300.0);
    assert_eq!(says(&mut s), ["This screen shows no glass"]);
}

/// Under the piece of glass lie its way, and never a page. So it shows how the glass is set also while one is open.
#[test]
fn the_piece_of_glass_shows_how_it_is_set_also_beside_a_web_page() {
    let mut s = opened();
    page(&mut s, "appearance");
    let body = s.window.ui.body();
    let mut own = |to: &str, web: bool| {
        s.window.nova.act(|d| _ = d.set("glass", to));
        s.run(100.0);
        s.window.ui.toggle_class(body, "over-web", web);
        s.run(100.0);
        let knob = s.one(".glass-knob");
        s.window.ui.node(knob).style().computed.color(stencil_ui::css::Property::BackgroundColor).a()
    };
    let all = ["0", "clear", "50", "tinted", "100"].map(|to| (own(to, false), own(to, true)));
    assert!(all.iter().all(|it| it.0 == it.1) && all.windows(2).all(|it| it[0].1 < it[1].1), "{all:?}");
}

/// What is newest, then each computer, this one first, and the way to add one. Then what is about this one alone, and what takes
/// Nova away is the last of all.
#[test]
fn computers_says_which_one_this_is_and_leads_to_the_others() {
    let mut s = opened();
    let here = nova_desk::connected::here(&s.window.nova.desk).map(|at| s.window.nova.desk.nick(at)).unwrap();
    page(&mut s, "computers");
    s.press("#settings-more");
    s.run(600.0);
    let text = s.says(".settings-page");
    let mut last = 0;
    for says in [
        "What is new",
        &*here,
        env!("CARGO_PKG_VERSION"),
        "Add another computer",
        "This computer",
        "Your work is kept in",
        "No telemetry",
        "Tell us what broke",
    ] {
        let at = text[last..].find(says).unwrap_or_else(|| panic!("{says} after {last} in {text}"));
        last += at;
    }
    s.press("#other-computers");
    s.run(400.0);
    assert_eq!(s.all(".shop").len(), 1, "the page of the connections");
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
    s.press("#list-general");
    s.run(400.0);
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

/// The arrows go from one page to the next as they stand there. Connections is a page of its own beside them.
#[test]
fn the_arrows_go_through_the_pages_in_the_order_in_which_they_stand() {
    let mut s = opened();
    s.press("#list-general");
    s.run(400.0);
    s.press("#list-set-up");
    s.run(400.0);
    let pages: Vec<_> =
        s.each(".set-list-name").into_iter().filter(|it| !["General", "Connections"].contains(&&**it)).collect();
    let mut seen = vec![s.says(".set-list.on .set-list-name")];
    for _ in 1..pages.len() {
        s.key(Key::Right, PLAIN);
        s.run(300.0);
        seen.push(s.says(".set-list.on .set-list-name"));
    }
    assert_eq!(seen, pages);
}

/// Whoever pressed a switch that they found by typing is still in what they looked for.
#[test]
fn escape_leaves_what_was_looked_for_first_wherever_the_keys_are() {
    let mut s = opened();
    s.press("#settings-find");
    s.types("history");
    s.run(400.0);
    s.press("#visits");
    s.run(300.0);
    s.key(Key::Escape, PLAIN);
    s.run(600.0);
    assert!(!s.all("#settings-find").is_empty(), "the settings stay");
    assert_eq!(s.window.ui.input_value(s.one("#settings-find")), "");
}

/// By key the way goes on where it led.
#[test]
fn a_way_that_was_found_keeps_the_keys() {
    let mut s = opened();
    let mut lost = vec![];
    for words in ["shortcuts", "folder", "phone", "set up"] {
        s.press("#settings-find");
        s.instead(words);
        s.run(300.0);
        s.key(Key::Enter, PLAIN);
        s.run(300.0);
        s.key(Key::Enter, PLAIN);
        s.run(600.0);
        let on = s.window.ui.focused().filter(|it| s.window.ui.matches(*it, ".centre.set *, .shop, .shop *"));
        if on.is_none() {
            lost.push((words, s.says(".set-head h2")));
        }
        // The other computers are on the page of the connections.
        if s.all("#settings-find").is_empty() {
            s.press("#settings");
            s.run(400.0);
        }
    }
    assert!(lost.is_empty(), "nobody has the keys: {lost:?}");
}

/// "For appearance, agents, sidebar, see if we can add icons, right?" Each line has one, and folding moves none to the side.
#[test]
fn every_line_at_the_left_has_its_sign_and_all_of_them_stand_in_one_column() {
    let mut s = opened();
    let stands = |s: &mut Screen| {
        let lines = s.all(".set-list").len();
        let signs: Vec<_> = s.all(".set-list > .set-mark").into_iter().map(|it| s.rect(it)).collect();
        let names: Vec<_> = s.all(".set-list-name").into_iter().map(|it| s.rect(it)).collect();
        assert_eq!((signs.len(), names.len()), (lines, lines), "one before each");
        assert!(signs.iter().all(|it| it[2] == 16.0 && it[3] == 16.0), "{signs:?}");
        let (sign, name) = (signs[0][0], names[0][0]);
        assert!(signs.iter().all(|it| it[0] == sign) && names.iter().all(|it| it[0] == name), "{signs:?} {names:?}");
        (lines, sign, name)
    };
    let folded = stands(&mut s);
    s.press("#list-general");
    s.run(600.0);
    let open = stands(&mut s);
    assert_eq!((folded.0 + 5, folded.1, folded.2), open);
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(400.0);
    assert_eq!(s.all(".set-list > .set-mark").len(), open.0, "also where they stand beside each other");
}

/// What a page was called until now is what somebody types who looks for it.
#[test]
fn typing_finds_by_the_names_that_were_there_before() {
    let mut s = opened();
    s.until("Nova is there, which names them", |s| s.window.nova.desk.setting("names").is_some());
    let mut none = vec![];
    for words in ["general", "this nova", "this mac", "while you write", "names", "sign ins", "sign-ins"] {
        s.press("#settings-find");
        s.instead(words);
        s.run(200.0);
        let says = s.says(".settings-page");
        if says == "Nothing by that name" {
            none.push(words);
        }
    }
    assert!(none.is_empty(), "{none:?}");
}
