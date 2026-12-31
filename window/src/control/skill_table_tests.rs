//! The skills as a table, with a real engine and real folders: what stands in it, in which order, how one finds and chooses,
//! and what one of them says when it is open.

use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::cookbook;
use crate::tests::Screen;

/// These skills in the home folder, and the page with their table in front.
fn table(skills: &[(&str, &str)]) -> Screen {
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        skills.iter().for_each(|(name, what)| cookbook::put(data, name, what));
    });
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let folder = Some(work.to_string_lossy().into_owned());
    s.window.nova.act(|d| d.make_project(0, "Shop", folder));
    shows(&mut s);
    s
}

fn shows(s: &mut Screen) {
    s.press("#settings");
    s.press("#to-connections");
    s.until("the skills", |s| !s.all("#skills").is_empty());
    s.press("#skills");
    s.until("what is known of them", |s| s.says(".skill").contains("Today"));
    s.over_nothing();
    s.run(300.0);
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".skill .skill-name")
}

fn row(s: &Screen, name: &str) -> NodeId {
    let is = |it: &NodeId| s.window.ui.text_content(s.part(*it, ".skill-name")) == name;
    s.all(".skill").into_iter().find(is).unwrap_or_else(|| panic!("no {name}: {}", s.says(".shop")))
}

fn cell(s: &Screen, name: &str, what: &str) -> String {
    let all = s.window.ui.query_all_in(row(s, name), what).unwrap();
    all.first().map(|it| s.window.ui.text_content(*it)).unwrap_or_default()
}

fn title(s: &Screen, name: &str, what: &str) -> String {
    let it = s.part(row(s, name), what);
    s.window.ui.attr(it, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
}

const THREE: [(&str, &str); 3] = [
    ("letters", "Answer a customer in a few friendly words"),
    ("deploy", "Bring the site online and look at it"),
    ("tables", "Clean up a table and check sums"),
];

/// The owner of 76: name and what it is for, where it works, since when, how often it was used. Narrower there is less.
#[test]
fn the_table_of_skills_says_what_each_is_for_where_it_works_since_when_and_how_often_it_was_used() {
    let mut s = table(&THREE);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    let heads = |s: &Screen| s.each(".skill-heads button span");
    assert_eq!(heads(&s), ["Name", "Added", "Used", "Words each session"], "all work everywhere: no column says it");
    assert_eq!(names(&s), ["deploy", "letters", "tables"], "nobody used one yet, so by their names");
    assert_eq!(cell(&s, "letters", ".skill-what"), THREE[0].1);
    assert_eq!(cell(&s, "letters", ".of-added"), "Today");
    assert_eq!(cell(&s, "letters", ".of-adds"), "9", "the unit stands in the head");
    // It was here before anybody counted, and nobody knows what was then. The pointer says so, and not ten rows.
    assert_eq!(cell(&s, "letters", ".of-used"), "");
    assert_eq!(title(&s, "letters", ".of-used"), "Not counted before 0.0.12");
    // Numbers stand under each other, and under the end of what they are.
    for what in [".of-added", ".of-used", ".of-adds"] {
        let head = s.part(s.one(".skill-heads"), &format!("{what} button span"));
        let cell = s.part(row(&s, "letters"), what);
        let ends = [head, cell].map(|it| s.rect(it)).map(|it| it[0] + it[2]);
        assert!((ends[0] - ends[1]).abs() < 0.6, "{what}: {ends:?}");
    }
    // Two buttons do two things and say which.
    assert_eq!([s.says("#skills-add"), s.says("#shop-add")], ["Add a skill", "Connect something"]);
    // At 1200 there are as many, below that what is most asked for, and in half a window its name and when it was used.
    s.window.ui.set_viewport(1200.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(heads(&s).len(), 4);
    s.window.ui.set_viewport(860.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(heads(&s), ["Name", "Words each session", "Last used"]);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(heads(&s), ["Name", "Last used"]);
    assert_eq!(cell(&s, "letters", ".skill-what"), THREE[0].1, "what it is for stands under its name everywhere");
}

#[test]
fn a_skill_that_was_used_stands_first_and_says_how_often_when_and_by_whom() {
    let mut s = table(&THREE);
    s.press("#new-tab");
    s.say("skill tables\nsay Clean");
    s.until("it is done", |s| s.says(".answer").contains("Clean"));
    // One that comes now was never used, and that is known.
    cookbook::put(s.folder(), "weekly", "What happened this week");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("it was counted", |s| s.window.nova.desk.running().is_empty());
    shows(&mut s);
    s.until("the new one", |s| names(s).len() == 4);
    assert_eq!(names(&s), ["tables", "weekly", "deploy", "letters"]);
    assert_eq!(cell(&s, "tables", ".of-used"), "1");
    let says = title(&s, "tables", ".of-used");
    assert!(says.starts_with("Last used ") && says.ends_with(" by Pretend"), "{says}");
    assert_eq!(cell(&s, "weekly", ".of-used"), "Never");
    assert_eq!(cell(&s, "deploy", ".of-used"), "");
    // Turned round what is not known stays last: it is neither the most nor the least.
    s.press(".skill-heads .of-used button");
    assert_eq!(names(&s), ["weekly", "tables", "deploy", "letters"]);
    s.press(".skill-heads .of-used button");
    assert_eq!(names(&s), ["tables", "weekly", "deploy", "letters"]);
    s.window.ui.set_viewport(860.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(cell(&s, "tables", ".of-used"), "now");
}

/// A head sorts, and pressed once more it turns round. Whoever types finds by the name and by what it is for.
#[test]
fn a_head_sorts_the_skills_and_typing_finds_them() {
    let mut s = table(&THREE);
    s.press(".skill-heads .of-name button");
    assert_eq!(names(&s), ["deploy", "letters", "tables"]);
    let sorted = |s: &Screen| s.all(".skill-heads [aria-sort=\"ascending\"]").len();
    assert_eq!(sorted(&s), 1);
    s.press(".skill-heads .of-name button");
    assert_eq!((names(&s), sorted(&s)), (["tables", "letters", "deploy"].map(String::from).to_vec(), 0));
    s.press(".skill-heads .of-adds button");
    assert_eq!(names(&s)[2], "tables", "the longest first");
    s.key(Key::Char('/'), Modifiers::default());
    assert_eq!(s.window.ui.focused(), Some(s.one("#find-skills")), "a slash leads into the field of what one looks at");
    s.types("sums table");
    assert_eq!(names(&s), ["tables"], "every word counts, wherever it stands");
    s.instead("nothing like it");
    assert!(
        names(&s).is_empty() && s.says(".shop-side").contains("Nothing is called that"),
        "{}",
        s.says(".shop-side")
    );
    s.key(Key::Escape, Modifiers::default());
    assert_eq!((names(&s).len(), s.typed("#find-skills")), (3, ""));
}

/// The box is under the pointer. Several at once get one bar at the foot.
#[test]
fn several_skills_are_switched_and_put_away_at_once_and_come_back() {
    let mut s = table(&THREE);
    let takes = |s: &mut Screen, name: &str| {
        let it = row(s, name);
        let it = s.part(it, "[role=\"checkbox\"]");
        s.press_with(it, PointerButton::Primary);
        s.run(200.0);
    };
    assert!(s.all(".shop-bar .centre-picked").is_empty());
    takes(&mut s, "letters");
    takes(&mut s, "tables");
    let bar = s.says(".shop-bar");
    assert!(bar.contains("2 chosen") && bar.contains("17 words in each session"), "{bar}");
    s.press("[data-does=\"skills-in\"]");
    s.choose("In Shop");
    s.until("they are off there", |s| {
        cell(s, "letters", ".of-in") == "Not in Shop" && cell(s, "tables", ".of-in") == "Not in Shop"
    });
    assert_eq!(cell(&s, "deploy", ".of-in"), "", "only what does not work everywhere says where");
    s.press("[data-does=\"skills-away\"]");
    s.until("they are away", |s| names(s) == ["deploy"] && s.each(".need-chose") == ["Put away", "Put away"]);
    assert!(s.all(".shop-bar .centre-picked").is_empty(), "none is chosen any more");
    assert_eq!(s.says("#skills .shop-end"), "1");
    for _ in 0..2 {
        s.key(Key::Char('z'), Modifiers::default());
        s.run(300.0);
    }
    s.until("they are back", |s| names(s).len() == 3);
    // Esc lets go of what is chosen, and only then of the table.
    takes(&mut s, "deploy");
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    assert!(s.all(".shop-bar .centre-picked").is_empty() && names(&s).len() == 3);
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    assert!(s.says(".shop-side h2").contains("What do you work with?"), "{}", s.says(".shop-side"));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_table_of_skills() {
    let mut s = table(&[
        THREE[0],
        THREE[1],
        THREE[2],
        ("plain-words", "Say it so that everybody understands it"),
        ("proofread", "Find mistakes and leave the tone as it is"),
        ("tests-first", "Write a test that fails, then mend it"),
        ("weekly", "What happened this week, in ten lines"),
        ("stock-count", "Count what is left and say what to order"),
        (
            "accessibility",
            "Can everybody use this page, also with the keys alone and with a reader that says what stands there",
        ),
        ("empty-states", "What stands there when nothing is there"),
        ("labels", "Print labels for the jars, twelve on a page"),
        ("small-commits", "Cut a change into pieces one can read"),
    ]);
    s.press("#new-tab");
    s.say("skill tables\nskill labels\nsay Clean");
    s.until("it is done", |s| s.says(".answer").contains("Clean"));
    s.until("nobody works", |s| s.window.nova.desk.running().is_empty());
    shows(&mut s);
    let sizes = [(1440.0, 900.0), (1200.0, 900.0), (860.0, 900.0), (480.0, 800.0)];
    for dark in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", dark));
        s.over_nothing();
        s.shots(&format!("skills-{dark}"), &sizes, 400.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    for name in ["proofread", "weekly", "labels"] {
        let it = s.part(row(&s, name), "[role=\"checkbox\"]");
        s.press_with(it, PointerButton::Primary);
        s.run(200.0);
    }
    s.shots("skills-chosen", &sizes, 400.0);
    s.key(Key::Escape, Modifiers::default());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    let it = row(&s, "tables");
    s.press_with(s.part(it, ".skill-opens"), PointerButton::Primary);
    s.shots("skill-open", &sizes, 400.0);
}

/// 300 were 300 rows with all that is in them. Now only those in sight are there, and the keys reach each one.
#[test]
fn of_three_hundred_skills_only_those_in_sight_are_drawn_and_the_keys_reach_the_last() {
    let all: Vec<_> = (0..300).map(|n| (format!("skill-{n:03}"), format!("Something to know, number {n}"))).collect();
    let all: Vec<_> = all.iter().map(|(name, what)| (&**name, &**what)).collect();
    let mut s = table(&all);
    assert_eq!(s.says("#skills .shop-end"), "300");
    let drawn = names(&s).len();
    assert!((10..60).contains(&drawn), "{drawn}");
    s.key(Key::Down, Modifiers::default());
    assert_eq!(s.says(".skill.here .skill-name"), "skill-000", "the keys begin in what one looks at");
    s.key(Key::Up, Modifiers::default());
    for _ in 0..40 {
        s.key(Key::Down, Modifiers::default());
    }
    s.run(300.0);
    let here = s.one(".skill.here");
    let ([_, y, _, h], [_, top, _, high]) = (s.rect(here), s.rect(s.one(".shop-side")));
    assert_eq!(s.window.ui.text_content(s.part(here, ".skill-name")), "skill-040");
    assert!(y >= top && y + h <= top + high, "it is in sight: {y} in {top} and {high}");
    s.press("#find-skills");
    s.types("number 299");
    s.run(300.0);
    assert_eq!(names(&s), ["skill-299"]);
}

/// Opened it stands in the place of the table, with what is in it and what it costs, and the cross leads back.
#[test]
fn an_open_skill_says_what_is_in_it_what_it_costs_and_since_when() {
    let mut s = table(&THREE);
    let at = s.folder().join(".agents/skills/letters");
    std::fs::create_dir(at.join("scripts")).unwrap();
    std::fs::write(at.join("scripts/send.sh"), "").unwrap();
    std::fs::write(at.join("example.md"), "Dear customer").unwrap();
    s.leaves();
    shows(&mut s);
    let it = row(&s, "letters");
    s.press_with(s.part(it, ".skill-opens"), PointerButton::Primary);
    s.run(400.0);
    assert!(s.all(".skill-heads").is_empty() && s.all(".skill").is_empty(), "in the place of the table");
    let says = s.says(".shop-open");
    assert_eq!(s.says(".shop-open h2"), "letters");
    for it in [
        THREE[0].1,
        "example.md",
        "scripts",
        "3 files",
        "Each session reads",
        "9 words",
        "When it is used",
        "Added",
        "Today",
    ] {
        assert!(says.contains(it), "{it} in {says}");
    }
    assert!(!s.all(".shop-open [role=\"switch\"]").is_empty(), "where it works is switched here");
    s.press("#shop-shut");
    assert_eq!(names(&s).len(), 3, "back in the table");
    assert_eq!(s.says(".skill.here .skill-name"), "letters", "where one was");
}
