<<<<<<< the-base
//! The signs of computers and phones: one family, sharp at the size they have, and nothing else stands for a computer.

use nova_desk::Lines;
use nova_model::computer::Kind;
use nova_model::{Down, Host, HostId, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
use stencil_ui::ui;

use crate::start::Icon;
use crate::tests::Screen;

const SIDE: usize = 16;
type Seen = [[f32; SIDE]; SIDE];

/// How bright each point of these is, white on black, at the size of a row and on a screen without small points.
fn drawn(all: &[Icon]) -> Vec<Seen> {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    let doc = &mut s.window.ui;
    let body = doc.body();
    ui!(retain doc, body => <div style="position: fixed; left: 0; top: 0; width: 1000px; height: 40px; background: #000; color: #fff; z-index: 9999">
        for (n, it) in all.iter().copied().enumerate(), key = n { <div style={format!("position: absolute; left: {}px; top: 10px", 10 + n * 40)}><i:{it}/></div> }
    </div>);
    s.run(100.0);
    let image = s.image();
    let at = |n: usize, x: usize, y: usize| {
        f32::from(image.pixel((10 + n * 40 + x) as u32, (10 + y) as u32).rgb().0[0]) / 255.0
    };
    (0..all.len()).map(|n| std::array::from_fn(|y| std::array::from_fn(|x| at(n, x, y)))).collect()
}

/// A line that lies between two rows of points is half as bright in both: that many points of one stand in a row.
fn smeared(it: &Seen) -> usize {
    let half = |light: f32| (0.35..0.8).contains(&light);
    let longest = |at: &dyn Fn(usize) -> f32| {
        (0..SIDE).fold((0, 0), |(most, now), n| if half(at(n)) { (most.max(now + 1), now + 1) } else { (most, 0) }).0
    };
    (0..SIDE).map(|n| longest(&|x| it[n][x]).max(longest(&|y| it[y][n]))).max().unwrap()
}

fn signs() -> Vec<Icon> {
    Kind::ALL.into_iter().map(crate::marks::computer).chain([Icon::Phone]).collect()
}

#[test]
fn the_lines_of_a_computer_lie_on_whole_points_and_it_stands_in_the_middle() {
    let all = signs();
    for (icon, seen) in all.iter().zip(drawn(&all)) {
        let name = icon.name();
        assert!(smeared(&seen) < 4, "{name}: {} points of a line are half there", smeared(&seen));
        let lit = |on: &dyn Fn(usize, usize) -> f32| {
            let there: Vec<_> = (0..SIDE).filter(|a| (0..SIDE).any(|b| on(*a, b) > 0.35)).collect();
            (there[0], SIDE - 1 - there[there.len() - 1])
        };
        let ((left, right), (over, under)) = (lit(&|x, y| seen[y][x]), lit(&|y, x| seen[y][x]));
        assert_eq!(left, right, "{name}: as much room at both sides");
        assert!(over.abs_diff(under) <= 1, "{name}: {over} over it and {under} under it");
    }
    // It finds one that lies between them: a screen, which has the size of a computer and was drawn for a larger one.
    assert!(smeared(&drawn(&[Icon::Monitor])[0]) >= 4);
}

/// Where a file names a sign that is not chosen by what the computer says. A window or a screen that an agent sees is no
/// computer, so it has another one.
fn names_one(text: &str) -> Vec<&'static str> {
    let code = text.replace(char::is_whitespace, "");
    let named = [
        ("a computer's own", ["Macbook", "Desktop", "Imac", "Studio", "Mini", "Tower", "Server", "Laptop"].as_slice()),
        ("a screen's", ["Monitor"].as_slice()),
    ];
    let has = |it: &&str| {
        let ends = |after: &str| !after.starts_with(|it: char| it.is_alphanumeric());
        [format!("Icon::{it}"), format!("<i:{}", it.to_lowercase())]
            .iter()
            .any(|what| code.split(what.as_str()).skip(1).any(ends))
    };
    named.iter().filter(|(_, all)| all.iter().any(|it| has(&it))).map(|it| it.0).collect()
}

#[test]
fn nothing_else_stands_for_a_computer() {
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // What is seen there: a window of a program, or the screen.
    let screens = [
        "marks.rs",
        "over/rights.rs",
        "over/sees.rs",
        "reach/mod.rs",
        "windows/view.rs",
        "windows/choose.rs",
        "pages/behind.rs",
        "control/now.rs",
        "talk/ask.rs",
        "talk/compose.rs",
        "talk/rows.rs",
        "talk/sees.rs",
        "talk/names.rs",
        // What it did in a program, as its row had it before.
        "talk/opened.rs",
    ];
    let (mut left, mut files, mut wrong) = (vec![from.clone()], 0, vec![]);
    while let Some(at) = left.pop() {
        if at.is_dir() {
            left.extend(std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()));
            continue;
        }
        let name = at.strip_prefix(&from).unwrap().to_string_lossy().replace('\\', "/");
        if !name.ends_with(".rs") || name.ends_with("tests.rs") || name.contains("/tests/") {
            continue;
        }
        files += 1;
        for what in names_one(&std::fs::read_to_string(&at).unwrap()) {
            if !(what == "a screen's" && screens.contains(&&*name) || name == "marks.rs") {
                wrong.push(format!("{name} has {what} sign"));
            }
        }
    }
    assert!(files > 100 && wrong.is_empty(), "{files} files: {wrong:?}");
    // It finds each of them, and not what is only called alike.
    assert_eq!(names_one("sign: Icon::Laptop,"), ["a computer's own"]);
    assert_eq!(names_one("<i:monitor/>"), ["a screen's"]);
    assert_eq!(names_one("Icon::ServiceMinimax <i:minimize/> Icon::Minimize"), [""; 0]);
    // Its drawings are ours, and those before them are gone.
    let icons = from.with_file_name("icons");
    assert!(signs().iter().all(|it| icons.join(format!("own/{}.svg", it.name())).is_file()));
    assert!(!icons.join("own/computer.svg").exists() && !icons.join("carbon/mobile.svg").exists());
}

/// One of each beside this one, each with a session.
fn each() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    let far = [
        ("DESKTOP-4Q7RT21", "windows", false),
        ("Mac Studio", "macos", false),
        ("Mac mini", "macos", false),
        ("iMac", "macos", false),
        ("Mac Pro", "macos", false),
        ("srv-01", "linux", false),
        ("Attic", "linux", true),
        // Its name says nothing, and it says itself what it is.
        ("Kitchen", "macos", false),
    ];
    s.window.nova.act(|d| {
        for (n, (name, system, laptop)) in far.into_iter().enumerate() {
            let road = format!("far{n}");
            d.link(&road);
            let made = (name == "Kitchen").then_some(Kind::Mini);
            let host =
                Host { id: HostId::new(), name: name.into(), system: system.into(), laptop, made, version: "1".into() };
            d.hear(&road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
            space.rev = 1;
            let kind = nova_model::Kind::Thread { pick: None };
            let mut it = Thing::new(ThingId::new(), space.id, kind, format!("On {name}"), now - n as i64 * 60_000);
            (it.rev, it.mark) = (1, nova_model::Mark::Seen);
            d.hear(&road, Down::Rows { rev: 1, rows: vec![Row::Workspace(space), Row::Thing(it)], anew: true });
        }
        d.show_lines(Lines::Two);
    });
    s.until("a session of each", |s| s.all(".list .session").len() == far.len());
    s.over_nothing();
    s.run(400.0);
    s
}

#[test]
fn a_session_has_the_sign_of_the_computer_that_it_is_on() {
    let s = each();
    let mut seen: Vec<_> = s
        .all(".list .session")
        .into_iter()
        .map(|row| {
            let id =
                s.window.nova.desk.things().find(|it| s.window.ui.text_content(row).contains(&it.name)).unwrap().id;
            let entry = s.window.nova.desk.entry(id).unwrap();
            (entry.on.to_owned(), entry.made)
        })
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    let is = [
        ("Attic", Kind::Macbook),
        ("DESKTOP-4Q7RT21", Kind::Desktop),
        ("Kitchen", Kind::Mini),
        ("Mac Pro", Kind::Tower),
        ("Mac Studio", Kind::Studio),
        ("Mac mini", Kind::Mini),
        ("iMac", Kind::Imac),
        ("srv-01", Kind::Server),
    ];
    assert_eq!(seen, is.map(|(name, kind)| (name.to_owned(), kind)));
}

/// Smaller its lines would lie between the points of a screen without small ones.
#[test]
fn beside_words_the_sign_of_a_computer_has_the_size_that_it_is_drawn_for() {
    let mut s = each();
    let mut wrong = vec![];
    let mut look = |s: &mut Screen, what: &str| {
        let all = s.all(what);
        assert!(!all.is_empty(), "{what} is there");
        for [_, _, w, h] in all.into_iter().map(|it| s.rect(it)) {
            if (w, h) != (SIDE as f32, SIDE as f32) {
                wrong.push(format!("{what}: {w} by {h}"));
            }
        }
    };
    look(&mut s, ".list .far .ico");
    look(&mut s, ".word-computer .ico");
    let row = s.all(".list .session")[0];
    s.over(row);
    s.run(1200.0);
    look(&mut s, "#about .about-sign .ico");
    s.press_with(row, stencil_ui::PointerButton::Primary);
    s.run(900.0);
    look(&mut s, ".foot-under-box .says-computers .ico");
    crate::control::open(&mut s.window.nova, crate::control::List::Connected);
    s.run(900.0);
    look(&mut s, ".centre-scroll .plug-computer .ico");
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// One chooses a computer by its sign and its word. The whole name is there for who rests on it.
#[test]
fn where_one_chooses_a_computer_each_has_its_sign_and_its_word() {
    let mut s = each();
    assert_eq!(s.says(".box .word-computer"), "MacBook");
    let title = |s: &Screen, it| s.window.ui.attr(it, "title").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(title(&s, s.one(".box .word-computer")).as_deref(), Some("MacBook Pro"));
    s.press("[id^=computer-]");
    s.run(600.0);
    let line = ".pop:not(.closing) .mi";
    let words = ["MacBook", "Desktop", "Studio", "Mini", "iMac", "Mac", "Server", "Attic", "Kitchen", "Add a computer"];
    assert_eq!(s.each(line), words);
    let lines = s.all(line);
    assert_eq!(title(&s, lines[1]).as_deref(), Some("DESKTOP-4Q7RT21"));
    let signs: Vec<_> = s.all(&format!("{line} > .mi-lead .ico")).into_iter().map(|it| s.rect(it)).collect();
    assert_eq!(signs.len(), lines.len());
    assert!(signs.iter().all(|it| it[0] == signs[0][0] && it[2..] == [SIDE as f32; 2]), "one column: {signs:?}");
    // The tick of the chosen one ends its line, and nothing else has one.
    let ticks: Vec<_> = s.all(".pop:not(.closing) .sub .ico");
    assert_eq!(ticks.iter().map(|it| s.window.ui.closest(*it, ".mi")).collect::<Vec<_>>(), [Some(lines[0])]);
    let ([x, _, w, _], [from, _, wide, _]) = (s.rect(ticks[0]), s.rect(lines[0]));
    assert!((from + wide - 14.0..=from + wide).contains(&(x + w)), "{x} and {w} in {from} and {wide}");
    let chosen: Vec<_> = s.all(".pop:not(.closing) [role=menuitemradio][aria-checked=true]");
    assert_eq!(chosen, [lines[0]], "who hears it is told, too");
}

/// `NOVA_PICTURES=<folder>`: at both kinds of screens, in the list, the box, its menu and the settings.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_signs_of_computers() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    for scale in [1.0, 2.0] {
        let mut s = each();
        s.window.ui.set_viewport(1440.0, 900.0, scale);
        s.run(400.0);
        s.picture(&folder.join(format!("list-{scale}.png")));
        s.press("[id^=computer-]");
        s.run(600.0);
        s.picture(&folder.join(format!("menu-{scale}.png")));
        s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        s.run(400.0);
        crate::control::open(&mut s.window.nova, crate::control::List::Connected);
        s.run(900.0);
        s.picture(&folder.join(format!("settings-{scale}.png")));
        s.wheel(".centre-scroll", 12000.0);
        s.run(600.0);
        s.picture(&folder.join(format!("settings-end-{scale}.png")));
    }
}
||||||| b5c282f18e
=======
//! The signs of computers and phones: one family, sharp at the size they have, and nothing else stands for a computer.

use nova_desk::Lines;
use nova_model::computer::Kind;
use nova_model::{Down, Host, HostId, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
use stencil_ui::ui;

use crate::start::Icon;
use crate::tests::Screen;

const SIDE: usize = 16;
type Seen = [[f32; SIDE]; SIDE];

/// How bright each point of these is, white on black, at the size of a row and on a screen without small points.
fn drawn(all: &[Icon]) -> Vec<Seen> {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    let doc = &mut s.window.ui;
    let body = doc.body();
    ui!(retain doc, body => <div style="position: fixed; left: 0; top: 0; width: 1000px; height: 40px; background: #000; color: #fff; z-index: 9999">
        for (n, it) in all.iter().copied().enumerate(), key = n { <div style={format!("position: absolute; left: {}px; top: 10px", 10 + n * 40)}><i:{it}/></div> }
    </div>);
    s.run(100.0);
    let image = s.image();
    let at = |n: usize, x: usize, y: usize| {
        f32::from(image.pixel((10 + n * 40 + x) as u32, (10 + y) as u32).rgb().0[0]) / 255.0
    };
    (0..all.len()).map(|n| std::array::from_fn(|y| std::array::from_fn(|x| at(n, x, y)))).collect()
}

/// A line that lies between two rows of points is half as bright in both: that many points of one stand in a row.
fn smeared(it: &Seen) -> usize {
    let half = |light: f32| (0.35..0.8).contains(&light);
    let longest = |at: &dyn Fn(usize) -> f32| {
        (0..SIDE).fold((0, 0), |(most, now), n| if half(at(n)) { (most.max(now + 1), now + 1) } else { (most, 0) }).0
    };
    (0..SIDE).map(|n| longest(&|x| it[n][x]).max(longest(&|y| it[y][n]))).max().unwrap()
}

fn signs() -> Vec<Icon> {
    Kind::ALL.into_iter().map(crate::marks::computer).chain([Icon::Phone]).collect()
}

#[test]
fn the_lines_of_a_computer_lie_on_whole_points_and_it_stands_in_the_middle() {
    let all = signs();
    for (icon, seen) in all.iter().zip(drawn(&all)) {
        let name = icon.name();
        assert!(smeared(&seen) < 4, "{name}: {} points of a line are half there", smeared(&seen));
        let lit = |on: &dyn Fn(usize, usize) -> f32| {
            let there: Vec<_> = (0..SIDE).filter(|a| (0..SIDE).any(|b| on(*a, b) > 0.35)).collect();
            (there[0], SIDE - 1 - there[there.len() - 1])
        };
        let ((left, right), (over, under)) = (lit(&|x, y| seen[y][x]), lit(&|y, x| seen[y][x]));
        assert_eq!(left, right, "{name}: as much room at both sides");
        assert!(over.abs_diff(under) <= 1, "{name}: {over} over it and {under} under it");
    }
    // It finds one that lies between them: a screen, which has the size of a computer and was drawn for a larger one.
    assert!(smeared(&drawn(&[Icon::Monitor])[0]) >= 4);
}

/// Where a file names a sign that is not chosen by what the computer says. A window or a screen that an agent sees is no
/// computer, so it has another one.
fn names_one(text: &str) -> Vec<&'static str> {
    let code = text.replace(char::is_whitespace, "");
    let named = [
        ("a computer's own", ["Macbook", "Desktop", "Imac", "Studio", "Mini", "Tower", "Server", "Laptop"].as_slice()),
        ("a screen's", ["Monitor"].as_slice()),
    ];
    let has = |it: &&str| {
        let ends = |after: &str| !after.starts_with(|it: char| it.is_alphanumeric());
        [format!("Icon::{it}"), format!("<i:{}", it.to_lowercase())]
            .iter()
            .any(|what| code.split(what.as_str()).skip(1).any(ends))
    };
    named.iter().filter(|(_, all)| all.iter().any(|it| has(&it))).map(|it| it.0).collect()
}

#[test]
fn nothing_else_stands_for_a_computer() {
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // What is seen there: a window of a program, or the screen.
    let screens = [
        "marks.rs",
        "over/rights.rs",
        "over/sees.rs",
        "reach/mod.rs",
        "windows/view.rs",
        "windows/choose.rs",
        "pages/behind.rs",
        "control/now.rs",
        "talk/ask.rs",
        "talk/compose.rs",
        "talk/rows.rs",
        "talk/sees.rs",
        "talk/names.rs",
    ];
    let (mut left, mut files, mut wrong) = (vec![from.clone()], 0, vec![]);
    while let Some(at) = left.pop() {
        if at.is_dir() {
            left.extend(std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()));
            continue;
        }
        let name = at.strip_prefix(&from).unwrap().to_string_lossy().replace('\\', "/");
        if !name.ends_with(".rs") || name.ends_with("tests.rs") || name.contains("/tests/") {
            continue;
        }
        files += 1;
        for what in names_one(&std::fs::read_to_string(&at).unwrap()) {
            if !(what == "a screen's" && screens.contains(&&*name) || name == "marks.rs") {
                wrong.push(format!("{name} has {what} sign"));
            }
        }
    }
    assert!(files > 100 && wrong.is_empty(), "{files} files: {wrong:?}");
    // It finds each of them, and not what is only called alike.
    assert_eq!(names_one("sign: Icon::Laptop,"), ["a computer's own"]);
    assert_eq!(names_one("<i:monitor/>"), ["a screen's"]);
    assert_eq!(names_one("Icon::ServiceMinimax <i:minimize/> Icon::Minimize"), [""; 0]);
    // Its drawings are ours, and those before them are gone.
    let icons = from.with_file_name("icons");
    assert!(signs().iter().all(|it| icons.join(format!("own/{}.svg", it.name())).is_file()));
    assert!(!icons.join("own/computer.svg").exists() && !icons.join("carbon/mobile.svg").exists());
}

/// One of each beside this one, each with a session.
fn each() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    let now = s.window.nova.desk.now();
    let far = [
        ("DESKTOP-4Q7RT21", "windows", false),
        ("Mac Studio", "macos", false),
        ("Mac mini", "macos", false),
        ("iMac", "macos", false),
        ("Mac Pro", "macos", false),
        ("srv-01", "linux", false),
        ("Attic", "linux", true),
        // Its name says nothing, and it says itself what it is.
        ("Kitchen", "macos", false),
    ];
    s.window.nova.act(|d| {
        for (n, (name, system, laptop)) in far.into_iter().enumerate() {
            let road = format!("far{n}");
            d.link(&road);
            let made = (name == "Kitchen").then_some(Kind::Mini);
            let host =
                Host { id: HostId::new(), name: name.into(), system: system.into(), laptop, made, version: "1".into() };
            d.hear(&road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
            let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
            space.rev = 1;
            let kind = nova_model::Kind::Thread { pick: None };
            let mut it = Thing::new(ThingId::new(), space.id, kind, format!("On {name}"), now - n as i64 * 60_000);
            (it.rev, it.mark) = (1, nova_model::Mark::Seen);
            d.hear(&road, Down::Rows { rev: 1, rows: vec![Row::Workspace(space), Row::Thing(it)], anew: true });
        }
        d.show_lines(Lines::Two);
    });
    s.until("a session of each", |s| s.all(".list .session").len() == far.len());
    s.over_nothing();
    s.run(400.0);
    s
}

#[test]
fn a_session_has_the_sign_of_the_computer_that_it_is_on() {
    let s = each();
    let mut seen: Vec<_> = s
        .all(".list .session")
        .into_iter()
        .map(|row| {
            let id =
                s.window.nova.desk.things().find(|it| s.window.ui.text_content(row).contains(&it.name)).unwrap().id;
            let entry = s.window.nova.desk.entry(id).unwrap();
            (entry.on.to_owned(), entry.made)
        })
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    let is = [
        ("Attic", Kind::Macbook),
        ("DESKTOP-4Q7RT21", Kind::Desktop),
        ("Kitchen", Kind::Mini),
        ("Mac Pro", Kind::Tower),
        ("Mac Studio", Kind::Studio),
        ("Mac mini", Kind::Mini),
        ("iMac", Kind::Imac),
        ("srv-01", Kind::Server),
    ];
    assert_eq!(seen, is.map(|(name, kind)| (name.to_owned(), kind)));
}

/// `NOVA_PICTURES=<folder>`: at both kinds of screens, in the list, the box, its menu and the settings.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_signs_of_computers() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    for scale in [1.0, 2.0] {
        let mut s = each();
        s.window.ui.set_viewport(1440.0, 900.0, scale);
        s.run(400.0);
        s.picture(&folder.join(format!("list-{scale}.png")));
        s.window.ui.add_sheet("larger", ".far .ico { width: 16px; height: 16px; }");
        s.run(200.0);
        s.picture(&folder.join(format!("list-larger-{scale}.png")));
        s.window.ui.add_sheet("larger", "");
        s.run(200.0);
        s.press("[id^=computer-]");
        s.run(600.0);
        s.picture(&folder.join(format!("menu-{scale}.png")));
        s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
        s.run(400.0);
        crate::control::open(&mut s.window.nova, crate::control::List::Connected);
        s.run(900.0);
        s.picture(&folder.join(format!("settings-{scale}.png")));
        s.wheel(".centre-scroll", 12000.0);
        s.run(600.0);
        s.picture(&folder.join(format!("settings-end-{scale}.png")));
    }
}
>>>>>>> as-it-was
