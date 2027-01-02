//! What a tab holds that nobody looks at. The engine of these is a program of its own, so what is counted is the window alone.

use std::fmt::Write;
use std::process::{Child, Command, Stdio};
#[cfg(not(windows))]
use std::time::Duration;

use nova_desk::{HERE, Reach, View};
use nova_model::ThingId;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId};

use crate::files::Stage;
use crate::nova::{WALL, box_id, now};
use crate::talk::tests::page_png;
use crate::tests::Screen;
#[cfg(not(windows))]
use crate::tests::notes;

/// What is alive in the heap of this program, in bytes.
#[cfg(target_os = "linux")]
fn holds() -> usize {
    // SAFETY: it only counts.
    let it = unsafe { libc::mallinfo2() };
    it.uordblks + it.hblkhd
}

/// What is alive in the heap of this program, in bytes.
#[cfg(target_os = "macos")]
fn holds() -> usize {
    // SAFETY: it only counts.
    unsafe { libc::mstats() }.bytes_used
}

/// Not a test: this program again, as the engine of one.
#[test]
#[ignore = "a test starts it"]
fn an_engine_apart() {
    if let Some(data) = std::env::var_os("NOVA_ENGINE_AT") {
        let tools = ["--exact", "--ignored", "tests::the_tools_of_an_agent"].map(|word| format!("--first={word}"));
        let folder = data.to_string_lossy().into_owned();
        _ = nova_host::program([folder, "--pretend".into()].into_iter().chain(tools));
        std::process::exit(0);
    }
}

/// It ends with the test.
pub struct Engine(Child);

impl Drop for Engine {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

pub fn apart() -> (Screen, Engine) {
    let data = tempfile::tempdir().unwrap();
    let engine = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--ignored", "rest_tests::an_engine_apart"])
        .env("NOVA_ENGINE_AT", data.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let engine = Engine(engine);
    let mut s = Screen::on(data);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(500.0);
    (s, engine)
}

/// One turn of a day of work: files that were read, commands that say much, code, a table and a picture.
fn turn(talk: usize, n: usize, picture: &str) -> String {
    let mut all = String::new();
    for k in 0..6 {
        let out: String = (0..80 + 140 * k)
            .map(|line| format!("ok {line} till/{talk}/{n}/{k} takes the sum of the basket in 0.{line} ms\\n"))
            .collect();
        writeln!(all, "read src/part-{talk}-{n}-{k}.ts\nran npm test {talk} {n} {k} => {out}").unwrap();
    }
    let code: String = (0..40)
        .map(|k| format!("    let sum_{k} = total(&basket[{k}..], Some(\"part {talk} {n}\"))?; // line {k}\\n"))
        .collect();
    let rows: String =
        (0..12).map(|k| format!("| {talk}.{n}.{k} | takes a piece as soon as it is there | {k} ms |\\n")).collect();
    let words = format!(
        "The reader {talk}.{n} takes a piece as soon as it is there, and **never** waits, see `src/reader.rs`. "
    )
    .repeat(5);
    all + &format!(
        "read {picture}\nsay Part {talk}-{n}. {words}\\n\\n```rust\\n{code}```\\n\\n| Part | What | After |\\n|---|---|---:|\\n{rows}\\n![the shop]({picture})\\n\\n- {words}\\n\\n```pictures\\n{picture} | The shop\\n```\\n\\nThat is all."
    )
}

/// Its engine ends, and the window knows it.
pub fn goes_away(s: &mut Screen, engine: Engine) {
    drop(engine);
    let away = |s: &Screen| s.window.nova.desk.computer_at(HERE).is_some_and(|it| it.reach == Reach::Away);
    s.until("the engine is away", away);
}

/// A picture later. It goes as far as the scene, for the kit lets go of nothing that it has yet to draw.
fn draws(s: &mut Screen) {
    s.run(100.0);
    #[cfg(not(windows))]
    s.scene();
}

/// So many seconds go by, on the clock of the pictures and on that of the wall.
fn goes_by(s: &mut Screen, seconds: f64) {
    WALL.set(Some(now() + (seconds * 1_000.0) as i64));
    s.jump(seconds);
    draws(s);
}

/// What is alive once nothing is under way any more. A picture that somebody still read when five minutes went by in one step
/// came after them, whole, and stood there for its own four minutes: megabytes that no rule had let go yet. `posts`: how many
/// may say something while all rests, which the first call finds out.
#[cfg(not(windows))]
fn settled(s: &mut Screen, posts: &mut Option<usize>) -> usize {
    let (end, looks) = (std::time::Instant::now() + Duration::from_secs(20), if posts.is_some() { 10 } else { 30 });
    let (mut was, mut same) = ((0, 0), 0);
    while same < looks && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        draws(s);
        // Words that were set in letters are kept for the whole window, up to 2 MB, and of those half go at once when it is
        // full. Counted here that was up to 200,000 bytes for a talk, now more and now less.
        s.window.ui.fonts.forget_shapes();
        // A Mac keeps large pieces that were let go of for the next one who asks, and counts them.
        crate::weighs::gives_back();
        let is = (s.window.nova.posts(), holds());
        let rests = is.0 == was.0 && posts.is_none_or(|it| is.0 <= it) && is.1.abs_diff(was.1) < 10_000;
        (was, same) = (is, if rests { same + 1 } else { 0 });
    }
    println!("{} may say something, {} bytes, the same for {same} looks", was.0, was.1);
    posts.get_or_insert(was.0);
    was.1
}

/// So many sessions with so many turns each, all in tabs, and each was looked at. What the agent does lies in a file, or the
/// talk would hold the script too.
fn tabs(s: &mut Screen, from: usize, many: usize, turns: usize) -> Vec<ThingId> {
    let asks = |talk: usize, n: usize| format!("Look at part {n} of the till in the shop {talk}, please.");
    let mut plays = serde_json::Map::new();
    for (talk, n) in (from..from + many).flat_map(|talk| (0..turns).map(move |n| (talk, n))) {
        let picture = page_png(s, &format!("shop-{talk}-{n}.png"), [40 + 7 * n as u8, 90, 160 + talk as u8, 255]);
        plays.insert(asks(talk, n), turn(talk, n, &picture).into());
    }
    std::fs::write(s.folder().join("plays.json"), serde_json::to_vec(&plays).unwrap()).unwrap();
    (from..from + many)
        .map(|talk| {
            s.press("#new-tab");
            for n in 0..turns {
                s.does(InputEvent::Text(asks(talk, n)));
                s.for_an_agent();
                s.key(Key::Enter, Modifiers::default());
                s.until("a turn is over", |s| {
                    s.window.nova.desk.running().is_empty() && s.says(".answer").contains(&format!("Part {talk}-{n}. "))
                });
            }
            draws(s);
            // Only a test keeps what was asked.
            s.window.nova.asked.clear();
            s.window.nova.here().unwrap()
        })
        .collect()
}

/// `NOVA_PICTURES=<folder>` writes the numbers there.
#[cfg(not(windows))]
#[test]
#[ignore = "a measurement"]
fn what_twenty_tabs_hold() {
    let (mut s, _engine) = apart();
    let mut says = String::new();
    let mut note = |s: &mut Screen, what: &str| {
        let line = format!(
            "{what:44} {:7.2} MB, {} nodes, {} images\n",
            holds() as f64 / 1e6,
            s.window.ui.nodes.len(),
            s.window.ui.images.len()
        );
        eprint!("{line}");
        says += &line;
        if std::env::var("NOVA_STOPS").is_ok_and(|it| what.starts_with(&it)) {
            // For heaptrack: what is alive now is what it calls lost.
            unsafe { libc::_exit(0) };
        }
    };
    draws(&mut s);
    note(&mut s, "at its start");
    let warm = tabs(&mut s, 90, 1, 1);
    s.press("#new-tab");
    s.run(500.0);
    note(&mut s, "one short talk behind an empty tab");
    let all = tabs(&mut s, 0, std::env::var("NOVA_TABS").map_or(20, |it| it.parse().unwrap()), 8);
    note(&mut s, "twenty long ones, the last in front");
    s.press("#new-tab");
    draws(&mut s);
    note(&mut s, "an empty tab in front");
    goes_by(&mut s, 61.0);
    note(&mut s, "a minute later");
    goes_by(&mut s, 240.0);
    note(&mut s, "five minutes later");
    goes_by(&mut s, crate::lately::STAYS);
    note(&mut s, "a quarter of an hour later");
    notes("what-twenty-tabs-hold", &says);
}

/// A file as large as most are, and one that is much larger: that one takes as long to read as nobody waits for a picture, so
/// its words stay. `NOVA_PICTURES=<folder>` writes the numbers there.
#[cfg(not(windows))]
#[test]
fn a_file_that_nobody_looks_at_holds_little_more_than_its_words() {
    let (mut s, _engine) = apart();
    let mut says = String::new();
    let line = |n: usize| format!("export const price{n} = total({n}, \"a piece of the till\") // {n}\n");
    let row = |n: usize| format!("{n},Tea {n},12.50,Shop {n},2026-12-31,paid\n");
    let (folder, from) = (s.folder().to_owned(), tabs(&mut s, 0, 1, 1)[0]);
    // The first five only fill what is there once for all.
    let mut posts = None;
    let sizes = [("ts", 20_000), ("ts", 30_000), ("csv", 30_000), ("ts", 1_000_000), ("csv", 1_000_000)];
    for (end, large) in sizes {
        let (mut was, mut is, mut each) = (0, 0, vec![]);
        for n in 0..5 {
            let mut all = String::new();
            for at in 0.. {
                if all.len() > large {
                    break;
                }
                all += &if end == "ts" { line(at) } else { row(at) };
            }
            let path = folder.join(format!("file-{large}-{n}.{end}"));
            std::fs::write(&path, &all).unwrap();
            drop(all);
            assert!(crate::files::open(&mut s.window.nova, from, &path.to_string_lossy(), true));
            s.until("its rows", |s| !s.all(".file-rows > *").is_empty());
            s.press("#new-tab");
            settled(&mut s, &mut posts);
            goes_by(&mut s, 301.0);
            is = settled(&mut s, &mut posts);
            each.push(is);
            if n == 0 {
                was = is;
            }
        }
        let one = is.saturating_sub(was) / 4;
        if large > 20_000 {
            assert!(one < MOST.max(2 * large), "a .{end} of {large} bytes holds {one}: {each:?}");
        }
        writeln!(says, "a .{end} of {large} bytes behind another tab holds {one} bytes").unwrap();
    }
    eprint!("{says}");
    notes("what-a-file-behind-holds", &says);
}

/// How long the first picture takes of each of twenty talks to which one comes back, a moment after one left it and after
/// more than five minutes, and what the pictures of a talk that streams take while the twenty let go: its longest ones, and
/// those of the second in which it happens. Without the graphics card. `NOVA_PICTURES=<folder>` writes the numbers there.
#[cfg(not(windows))]
#[test]
#[ignore = "a measurement"]
fn what_the_way_back_takes() {
    let (mut s, _engine) = apart();
    let all = tabs(&mut s, 0, 20, 8);
    let took = |s: &mut Screen| {
        let from = std::time::Instant::now();
        s.frame();
        s.scene();
        from.elapsed().as_secs_f64() * 1_000.0
    };
    let mut says = String::new();
    let mut note = |what: &str, mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        let at = |part: usize| all[(all.len() * part / 100).min(all.len() - 1)];
        let line = format!("{what:40} middle {:6.2} ms, 95 of 100 {:6.2}, longest {:6.2}\n", at(50), at(95), at(100));
        eprint!("{line}");
        says += &line;
    };
    for (what, seconds) in [("back at once", 1.0), ("back after six minutes", 361.0), ("and once more", 361.0)] {
        s.press("#new-tab");
        s.run(300.0);
        goes_by(&mut s, seconds);
        let back = |talk: &ThingId| {
            s.window.nova.act(|d| d.go(View::Thing(*talk)));
            let first = took(&mut s);
            s.run(200.0);
            first
        };
        note(what, all.iter().map(back).collect());
    }
    // The twenty were left a moment ago.
    s.press("#new-tab");
    s.run(300.0);
    goes_by(&mut s, 294.0);
    s.say("stream 14");
    s.until("it writes", |s| !s.all(".answer").is_empty());
    let (mut others, mut then) = (vec![], vec![]);
    let (left, from) = (now(), std::time::Instant::now());
    while from.elapsed() < Duration::from_secs(12) {
        let begins = std::time::Instant::now();
        WALL.set(Some(left + from.elapsed().as_millis() as i64));
        let one = took(&mut s);
        let second = from.elapsed().as_secs_f64();
        if (3.0..8.0).contains(&second) {
            then.push(one)
        } else {
            others.push(one)
        }
        std::thread::sleep(Duration::from_micros(16_667).saturating_sub(begins.elapsed()));
    }
    note("a talk streams", others);
    note("and twenty let go meanwhile", then);
    notes("what-the-way-back-takes", &says);
}

/// All that one sees of the talk in front, but how long ago it was: what it says, where it stands and whether a picture is
/// there, and how many of those are tiny.
fn sees(s: &Screen) -> (Vec<String>, usize) {
    let ui = &s.window.ui;
    let (mut all, mut tiny, mut open) = (vec![], 0, vec![s.one(".talk")]);
    while let Some(node) = open.pop() {
        let it = ui.node(node);
        if it.is_text() || ui.has_class(node, "told") {
            continue;
        }
        let r = ui.rect_now(node).raw();
        if r.y < 900.0 && r.y + r.h > 0.0 && !ui.has_class(node, "talk-rows") {
            let words = it.children.iter().filter(|it| ui.node(**it).is_text()).map(|it| ui.text_content(*it));
            let stage = ui.painted::<Stage>(node);
            tiny += usize::from(stage.as_ref().is_some_and(|it| it.is_tiny));
            let look = crate::talk::sees::drawn(ui, node);
            tiny += usize::from(look.as_ref().is_some_and(|it| it.starts_with("a tiny ")));
            let picture = stage.is_some() || look.is_some();
            let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(f32::round);
            all.push(format!("{} at {x} {y}, {w} by {h}, a picture: {picture}", words.collect::<String>()));
        }
        open.extend(it.children.iter().rev());
    }
    (all, tiny)
}

/// However long it lay behind another tab: nothing of a talk comes later than its first picture, and nothing moves. Only its
/// pictures have fewer dots for a moment when that was more than five minutes.
#[test]
fn a_talk_that_one_comes_back_to_is_all_there_in_the_first_picture() {
    let (mut s, _engine) = apart();
    let all = tabs(&mut s, 0, 2, 3);
    // All that are in sight: with the first one alone, a second one that comes a moment later was taken for something that changed.
    let is_whole = |s: &Screen| {
        let in_sight = |it: &NodeId| {
            let it = s.window.ui.rect_now(*it).raw();
            it.h > 0.0 && it.y < 900.0 && it.y + it.h > 0.0
        };
        let all: Vec<_> = s.all(".talk .part-shot").into_iter().filter(in_sight).collect();
        !all.is_empty() && all.iter().all(|it| s.window.ui.painted::<Stage>(*it).is_some_and(|it| !it.is_tiny))
    };
    s.until("its pictures", is_whole);
    let comes_back = |s: &mut Screen, after: f64| {
        s.window.nova.act(|d| d.go(View::Thing(all[0])));
        s.run(300.0);
        goes_by(s, after);
        s.window.nova.act(|d| d.go(View::Thing(all[1])));
        s.frame();
    };
    comes_back(&mut s, 1.0);
    let (was, tiny) = sees(&s);
    let pictures = was.iter().filter(|it| it.ends_with("true")).count();
    assert!(was.len() > 100 && pictures > 0 && tiny == 0, "{} parts, {pictures} pictures, {tiny} tiny", was.len());
    for (after, all_tiny) in [(61.0, false), (301.0, true), (3_600.0, true)] {
        comes_back(&mut s, after);
        let (is, tiny) = sees(&s);
        let other: Vec<_> = is.iter().filter(|it| !was.contains(it)).collect();
        assert!(other.is_empty() && is.len() == was.len(), "after {after} s: {other:#?}");
        assert_eq!(tiny, if all_tiny { pictures } else { 0 }, "after {after} s");
        s.until("they are whole again", |s| sees(s).1 == 0);
        assert_eq!(sees(&s).0, was, "after {after} s, and a moment later");
    }
}

/// A step that was opened, a question that nobody answered yet, and half an answer to it. The caret stands where it does
/// after every change of tabs.
#[test]
fn what_one_left_in_a_talk_is_there_an_hour_later() {
    let (mut s, _engine) = apart();
    let talk = tabs(&mut s, 0, 1, 1)[0];
    let trip = |s: &mut Screen, seconds: f64| {
        s.press("#new-tab");
        s.run(300.0);
        goes_by(s, seconds);
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        s.frame();
        let input = s.window.ui.node(s.one(&format!("#{}", box_id(talk)))).input();
        (sees(s).0, input.value().to_owned(), input.caret(), input.anchor())
    };
    // The steps of the newest turn stand open until one comes back.
    trip(&mut s, 1.0);
    s.wheel(".talk-scroll", -50_000.0);
    s.run(300.0);
    s.press(".took");
    s.run(400.0);
    let step = s.all(".told-does").into_iter().find(|it| s.window.ui.text_content(*it).contains("Run the tests"));
    s.press_with(step.unwrap(), stencil_ui::PointerButton::Primary);
    s.run(500.0);
    let opened = |s: &mut Screen| {
        s.wheel(".talk-scroll", -50_000.0);
        s.run(300.0);
        (s.says(".told-came"), s.all(".told-does").len())
    };
    let was = opened(&mut s);
    assert!(was.0.contains("ok 0 till/0/0/0") && was.0.contains("ok 79 till/0/0/0"), "{}", was.0);
    trip(&mut s, 3_600.0);
    assert_eq!(opened(&mut s), was, "what was opened");

    s.press(&format!("#{}", box_id(talk)));
    s.say("free Cash, Card");
    s.until("a question", |s| !s.all(".question").is_empty());
    s.press(&format!("#{}", box_id(talk)));
    s.run(300.0);
    s.types("Both, but the card first");
    s.run(300.0);
    let was = trip(&mut s, 1.0);
    assert_eq!((&*was.1, s.all(".question").len()), ("Both, but the card first", 1));
    for seconds in [301.0, 3_600.0] {
        assert_eq!(trip(&mut s, seconds), was, "after {seconds} s");
    }
}

/// The engine went while nobody looked: a step that one opens then says what is not here, and so does its copy. Nothing in
/// it is empty.
#[test]
fn a_step_whose_beginning_cannot_come_says_so() {
    let (mut s, engine) = apart();
    let all = tabs(&mut s, 0, 1, 1);
    s.press("#new-tab");
    s.run(300.0);
    goes_by(&mut s, 301.0);
    goes_away(&mut s, engine);
    s.window.nova.act(|d| d.go(View::Thing(all[0])));
    s.run(300.0);
    s.wheel(".talk", -50_000.0);
    s.run(300.0);
    s.press(".took");
    s.run(400.0);
    let is = |it: &_| s.window.ui.text_content(*it).contains("Run the tests");
    let step = s.all(".told-does").into_iter().find(is).unwrap_or_else(|| panic!("no step in {}", s.text()));
    s.press_with(step, stencil_ui::PointerButton::Primary);
    s.run(500.0);
    let came = s.says(".told-came");
    assert!(came.contains("more lines come when Nova's engine is back") && came.contains("ok 79 till/0/0/0"), "{came}");
    let copied = s.copies_all();
    assert!(copied.contains("79 more lines come when Nova's engine is back"), "{copied}");
}

/// A turn that changed a file in thirty lines, and one that goes on and ran a command last.
fn changes(s: &mut Screen) -> ThingId {
    let lines = |of: &str| (0..30).map(|n| format!("let {of}_{n} = {n};\\n")).collect::<String>();
    s.press("#new-tab");
    s.say(&format!("edit src/pay.ts {}\nsay It is changed.", lines("sum")));
    s.until("a turn is over", |s| {
        s.window.nova.desk.running().is_empty() && s.says(".answer").contains("It is changed.")
    });
    s.say(&format!("ran npm run lint => {}\nrun npm test => {}\nhold", lines("lint"), lines("ok")));
    s.until("it ran", |s| s.says(".told-says").contains("ok_29 "));
    // The pictures of a test go faster than the clock at the wall, and by that one it has to have run for a moment.
    crate::nova::WALL.set(Some(crate::nova::now() + 2_000));
    s.window.nova.here().unwrap()
}

/// How many lines changed and the open place under the newest step stand there though nobody pressed their rows.
#[test]
fn what_a_turn_shows_without_a_press_is_there_in_the_first_picture() {
    let (mut s, _engine) = apart();
    let talk = changes(&mut s);
    s.press(".took");
    s.run(1_000.0);
    let shows = |s: &Screen| (s.says(".told-does .lines"), s.says(".told-says"));
    let was = shows(&s);
    assert!(was.0.contains("30") && was.1.contains("ok_29 "), "{was:?}");
    s.press("#new-tab");
    s.run(300.0);
    goes_by(&mut s, 301.0);
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.frame();
    assert_eq!(shows(&s), was);
}

/// The engine went while the turn was shut: opened, it says what is not here, under its file and in its copy.
#[test]
fn a_changed_file_whose_lines_cannot_come_says_so() {
    let (mut s, engine) = apart();
    let talk = changes(&mut s);
    s.press("#new-tab");
    s.run(300.0);
    goes_by(&mut s, 301.0);
    goes_away(&mut s, engine);
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.run(300.0);
    s.press(".took");
    s.run(500.0);
    let says = "29 more lines come when Nova's engine is back";
    // What changed in it is one press away (#755, number 182).
    let step = s.all(".told-does").into_iter().find(|it| s.window.ui.text_content(*it).contains("pay.ts")).unwrap();
    s.press_with(step, stencil_ui::PointerButton::Primary);
    s.run(500.0);
    let file = s.says(".told-came");
    assert!(file.contains(says) && file.contains("sum_29 "), "{file}");
    let copied = s.copies_all();
    assert!(copied.contains(says), "{copied}");
    // The turn that was opened pushed the end away, and then the round button that leads there lies over the middle of the lines.
    s.wheel(".talk-scroll", 50_000.0);
    s.run(600.0);
    // So does a step of the turn that goes on, once it is opened. It is one of the last three, so it has its line (#755, number 182).
    let is = |it: &_| s.window.ui.text_content(*it).contains("lint");
    let step = s.all(".told-does").into_iter().find(is).unwrap_or_else(|| panic!("no step in {}", s.text()));
    s.press_with(step, stencil_ui::PointerButton::Primary);
    s.run(500.0);
    let came = s.each(".told-now.told-open .told-came").pop().unwrap_or_default();
    s.shot("lines-that-come-later");
    assert!(came.contains("29 more lines come when Nova's engine is back"), "{came}");
}

/// So much one tab may hold that nobody looked at for five minutes.
#[cfg(not(windows))]
const MOST: usize = 300_000;

#[cfg(not(windows))]
#[test]
fn a_talk_that_nobody_looked_at_for_five_minutes_holds_next_to_nothing() {
    let (mut s, _engine) = apart();
    let mut posts = None;
    let mut rests = |from: usize, many: usize| {
        tabs(&mut s, from, many, 8);
        s.press("#new-tab");
        let at_once = settled(&mut s, &mut posts);
        goes_by(&mut s, 301.0);
        [at_once, settled(&mut s, &mut posts)]
    };
    // The first ones also fill what is there once for all, like the pictures that are kept for the whole window. After eight
    // talks that still went on: of the next eight each held 266,000 bytes, and of the eight after those 210,000.
    let [_, was, is] = [(0, 8), (8, 8), (16, 8)].map(|(from, many)| rests(from, many));
    let [at_once, later] = [0, 1].map(|n| is[n].saturating_sub(was[n]) / 8);
    println!("each talk holds {at_once} bytes at once, and {later} after five minutes");
    assert!(later < MOST, "each talk holds {later} bytes after five minutes, and {at_once} before");
}
