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
    s.home();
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
    assert_eq!((s.says("#skills-add"), s.all("#shop-shut").len()), ("Add a skill".into(), 1));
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
        cell(s, "letters", ".skill-where") == "Not in Shop" && cell(s, "tables", ".skill-where") == "Not in Shop"
    });
    assert_eq!(cell(&s, "deploy", ".skill-where"), "", "only what does not work everywhere says where");
    s.press("[data-does=\"skills-away\"]");
    s.until("they are away", |s| names(s) == ["deploy"]);
    s.run(600.0);
    assert!(s.all(".shop-bar .centre-picked").is_empty(), "none is chosen any more");
    assert_eq!(s.window.nova.see::<super::Links>().0.borrow().skills.many(), 1);
    // They go from the list at once, and can come back as soon as the disk has it: until then it says "Removing".
    s.until("both can come back", |s| s.each(".skill-went").iter().filter(|it| it.contains("Bring back")).count() == 2);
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
    assert!(!s.all("#shop-add").is_empty(), "{}", s.says(".shop-side"));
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
    assert_eq!(s.window.nova.see::<super::Links>().0.borrow().skills.many(), 300);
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

/// Name, what for, words in each session, days since it came, times used, hours since the last one, by whom.
type Said = (&'static str, &'static str, u32, i64, u32, i64, &'static str);

/// Forty of somebody who has worked with them for a while. Two are large, four came before anybody counted, three were
/// never used.
const FORTY: [Said; 40] = [
    ("letters", "Answer a customer in a few friendly words", 24, 41, 118, 1, "claude"),
    ("deploy", "Bring the site online and look at it", 38, 64, 96, 3, "codex"),
    ("proofread", "Find mistakes and leave the tone as it is", 27, 120, 74, 20, "claude"),
    ("tests-first", "Write a test that fails, then mend it", 31, 88, 71, 2, "codex"),
    ("small-commits", "Cut a change into pieces one can read", 22, 88, 63, 5, "claude"),
    ("weekly", "What happened this week, in ten lines", 19, 33, 27, 52, "claude"),
    ("release-notes", "Say what is new so that a person wants to read it", 41, 57, 22, 76, "grok"),
    ("brand-voice", "How the shop speaks, with forty examples and what never to say", 412, 101, 58, 6, "claude"),
    ("house-style", "Every rule for pages, letters, prices and pictures of the shop", 386, 140, 49, 27, "antigravity"),
    ("tables", "Clean up a table and check sums", 18, 26, 17, 98, "codex"),
    ("stock-count", "Count what is left and say what to order", 33, 19, 14, 30, "claude"),
    ("labels", "Print labels for the jars, twelve on a page", 21, 73, 11, 190, "opencode"),
    ("accessibility", "Can everybody use this page, also with the keys alone", 44, 95, 31, 49, "claude"),
    ("empty-states", "What stands there when nothing is there", 17, 62, 9, 240, "claude"),
    ("plain-words", "Say it so that everybody understands it", 26, 110, 87, 4, "claude"),
    ("code-review", "Look for what breaks, not for what one would write otherwise", 52, 130, 65, 8, "codex"),
    ("bug-hunt", "Make it happen again first, then find out why", 47, 77, 36, 22, "codex"),
    ("sql-care", "Look at a plan before a query runs on the real data", 58, 45, 12, 122, "grok"),
    ("migrations", "Change a table without a minute of standstill", 63, 45, 7, 310, "codex"),
    ("invoice", "Write an invoice from an order and check the tax", 36, 21, 19, 26, "claude"),
    ("newsletter", "Four short pieces and one picture, on the first of the month", 48, 90, 6, 700, "claude"),
    ("photo-names", "Name pictures by what is on them", 14, 12, 8, 73, "antigravity"),
    ("interview", "Ask one thing at a time and write down the exact words", 29, 58, 5, 410, "claude"),
    ("meeting-notes", "Who does what until when", 16, 35, 24, 28, "claude"),
    ("translate", "German and English, with the words of the shop", 39, 66, 21, 47, "antigravity"),
    ("slides", "One thought on each, large, with the numbers under it", 45, 40, 4, 520, "claude"),
    ("budget", "What came in and what went out, by month", 28, 29, 3, 380, "codex"),
    ("price-check", "Look at five other shops and make one table", 32, 15, 6, 96, "grok"),
    ("recipes", "Scale a recipe and round so that one can weigh it", 25, 105, 10, 170, "opencode"),
    ("allergens", "List what is in it, by the law", 34, 105, 13, 145, "claude"),
    ("shop-window", "A page for one product with three pictures", 37, 52, 16, 60, "claude"),
    ("speed", "Find what makes a page slow and prove it", 43, 71, 15, 101, "codex"),
    ("log-reader", "Find the first thing that went wrong in a long log", 30, 38, 18, 53, "codex"),
    ("handover", "Write down where one stopped so that another goes on", 23, 48, 0, 0, ""),
    ("season-plan", "What to plant and sell in which week", 35, 9, 0, 0, ""),
    ("thank-you", "Two lines by hand, never the same twice", 15, 4, 0, 0, ""),
    ("old-prices", "How prices were rounded until 2024", 20, 400, 0, -1, ""),
    ("fax-order", "Fill in the form of the mill", 26, 390, 0, -1, ""),
    ("market-stall", "What to pack for Saturday", 18, 360, 0, -1, ""),
    ("oven-times", "How long, how hot, on which rack", 22, 350, 0, -1, ""),
];

/// For the owner: what somebody has who works with all of it, large, in two looks.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_forty_skills() {
    use nova_desk::HERE;
    use nova_model::{Down, Row};
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        FORTY.iter().for_each(|it| cookbook::put(data, it.0, it.1));
        let agents = [
            ("claude", "Claude Code"),
            ("codex", "Codex"),
            ("antigravity", "Antigravity"),
            ("grok", "Grok Build"),
            ("opencode", "OpenCode"),
        ];
        let agents = agents.map(
            |(name, label)| serde_json::json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true}),
        );
        std::fs::write(data.join("agents.json"), serde_json::Value::from(agents.to_vec()).to_string()).unwrap();
        std::fs::write(data.join("absent"), "").unwrap();
    });
    for name in ["Shop", "Bakery"] {
        let work = s.folder().join(name);
        std::fs::create_dir_all(&work).unwrap();
        s.window.nova.act(|d| d.make_project(0, name, Some(work.to_string_lossy().into_owned())));
    }
    let has = ["linear", "notion", "gmail", "figma", "stripe", "sentry"];
    let all = nova_desk::services::all().filter(|it| has.contains(&it.key)).filter_map(crate::plenty::server);
    let rows: Vec<_> = all.map(Row::Server).collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows, anew: false }));
    shows(&mut s);
    let now = s.window.nova.desk.now();
    let facts = |it: &Said| {
        let facts = super::skills::Facts {
            here: Some(now - it.3 * 86_400_000),
            files: 1 + it.2 / 60,
            adds: Some(it.2),
            reads: it.2 * 14,
            times: it.4,
            last: (it.4 > 0).then(|| (now - it.5 * 3_600_000, it.6.to_owned())),
            never: it.5 == 0,
            ..Default::default()
        };
        (it.0.to_owned(), facts)
    };
    super::links(&mut s.window.nova, |page, _| page.skills.pretends = FORTY.iter().map(facts).collect());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    // One of them works in one project only.
    for (name, off) in [("fax-order", "In Shop"), ("sql-care", "In Bakery"), ("stock-count", "In Bakery")] {
        s.window.ui.focus(s.window.ui.query_all("#find-skills").unwrap()[0]);
        s.instead(name);
        s.run(200.0);
        let it = s.part(row(&s, name), "[role=\"checkbox\"]");
        s.press_with(it, PointerButton::Primary);
        s.run(200.0);
        s.press("[data-does=\"skills-in\"]");
        s.choose(off);
        s.run(200.0);
        super::links(&mut s.window.nova, |page, _| page.skills.taken.clear());
        s.run(200.0);
    }
    s.window.ui.focus(s.window.ui.query_all("#find-skills").unwrap()[0]);
    s.key(Key::Escape, Modifiers::default());
    s.window.ui.blur();
    for look in ["night", "ultra"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        for size in [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(size.0, size.1, 2.0);
            s.run(300.0);
            s.over_nothing();
            s.shots(&format!("forty-{look}"), &[size], 500.0);
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    let it = row(&s, "plain-words");
    s.over(it);
    s.shots("forty-over", &[(1440.0, 900.0)], 300.0);
}

/// A computer on which two agents have skills that the others do not have, and one of them has a key in it.
fn apart() -> Screen {
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        cookbook::put(data, "deploy", "Bring the site online and look at it");
        for (place, name) in [(".claude/skills", "letters"), (".claude/skills", "pays"), (".codex/skills", "tables")] {
            let folder = data.join(place).join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let words = format!("---\nname: {name}\ndescription: About {name}\n---\n\nDo it.\n");
            std::fs::write(folder.join("SKILL.md"), words).unwrap();
        }
        let key = format!("ghp_{}", "a1B2c3D4".repeat(5));
        std::fs::write(data.join(".claude/skills/pays/notes.md"), key).unwrap();
    });
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let folder = Some(work.to_string_lossy().into_owned());
    s.window.nova.act(|d| d.make_project(0, "Shop", folder));
    s.press("#settings");
    s.press("#to-connections");
    s
}

/// Skills that lie only where one agent keeps its own come to all with one press, and one that stays says why.
#[test]
fn skills_that_only_one_agent_has_come_over_with_one_press() {
    let mut s = apart();
    s.until("what only some agents have", |s| s.says("#next-skills").contains("Skills of Claude Code and Codex"));
    let what = s.one("#next-skills .shop-what");
    let gets = s.window.ui.attr(what, "title").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(gets.as_deref(), Some("All agents would have letters, pays and tables"));
    assert_eq!(s.says("#skills-over"), "Import");
    shows_skills(&mut s);
    assert_eq!(names(&s), ["deploy"], "nothing came by itself");
    s.press("#skills-over");
    s.until("they are here", |s| names(s) == ["letters", "tables", "deploy"]);
    s.until("one stays, and why", |s| s.says(".skills-ends").contains("pays did not come. A key is in it"));
    assert!(s.all("#skills-over").is_empty(), "nothing more to bring");
}

/// "Not now" stood beside all that the page offers, and not beside the skills: they stood there for ever for whoever does
/// not want them. The table of the skills still has them.
#[test]
fn skills_that_one_does_not_want_over_are_not_offered_again() {
    let mut s = apart();
    s.until("what only some agents have", |s| !s.all("#next-skills").is_empty());
    s.press("#next-not-skills");
    s.run(300.0);
    // Nothing moves up under the pointer.
    assert!(s.says(".shop-next").contains("Not offered again"), "{}", s.says(".shop-side"));
    assert!(s.all("#skills-over").is_empty());
    s.over_nothing();
    s.run(300.0);
    assert!(s.all(".shop-next").is_empty(), "{}", s.says(".shop-next"));
    let mut s = s.again();
    s.press("#settings");
    s.press("#to-connections");
    shows_skills(&mut s);
    s.until("the table has them", |s| !s.all("#skills-over").is_empty());
    s.home();
    assert!(s.all(".shop-next").is_empty(), "{}", s.says(".shop-next"));
}

/// One that cannot come said so on the first page for ever, and nothing there took it away.
#[test]
fn a_skill_that_cannot_come_is_told_once_and_not_for_ever() {
    let mut s = apart();
    s.until("what only some agents have", |s| !s.all("#skills-over").is_empty());
    s.press("#skills-over");
    s.until("one stays, and why", |s| s.says(".shop-next").contains("pays did not come. A key is in it"));
    s.press("#next-not-skills");
    s.over_nothing();
    s.run(300.0);
    assert!(s.all(".shop-next").is_empty(), "{}", s.says(".shop-next"));
    shows_skills(&mut s);
    assert!(s.says(".skills-ends").contains("pays did not come. A key is in it"), "the table still says it");
}

fn shows_skills(s: &mut Screen) {
    // What could come over can be known before what is here.
    s.home();
    s.until("the skills", |s| !s.all("#skills").is_empty());
    s.press("#skills");
    s.until("the table", |s| !names(s).is_empty());
    s.run(300.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_skills_that_only_one_agent_has() {
    let mut s = apart();
    s.until("what only some agents have", |s| !s.all("#skills-over").is_empty());
    s.over_nothing();
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 800.0)];
    s.shots("own-shop", &sizes, 400.0);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    shows_skills(&mut s);
    s.over_nothing();
    s.shots("own-table", &sizes, 400.0);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    s.press("#skills-over");
    s.until("they are here", |s| names(s).len() == 3);
    s.over_nothing();
    s.shots("own-after", &sizes, 400.0);
}
