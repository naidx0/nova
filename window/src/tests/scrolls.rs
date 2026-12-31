//! What it takes to go through a long talk while agents write: for each way of scrolling, how long a picture is worked on from
//! what the hand did until it is drawn, how many of them come too late for a screen of 60 a second, and how even they come.

use std::time::{Duration, Instant};

use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, ScrollPhase};
use stencil_window::perf::thread_cpu_ms;

use super::{Screen, notes};
use crate::talk::tests::page_png;

const APART: f64 = 1000.0 / 60.0;

/// One turn of a day of work: words, steps, a long piece of code, a table, a picture.
fn turn(n: usize, steps: usize, picture: &str) -> String {
    let steps: String = (0..steps)
        .map(|k| format!("read src/part-{n}/till-{k}.ts\nran npm test {n} {k} => ok, {k} of {k}\n"))
        .collect();
    let code: String = (0..60)
        .map(|k| format!("    let sum_{k} = total(&basket[{k}..], Some(\"part {n}\"))?; // what line {k} comes to\\n"))
        .collect();
    let rows: String =
        (0..20).map(|k| format!("| part {n}.{k} | takes a piece as soon as it is there | {k}.{n} ms |\\n")).collect();
    let words =
        "The reader takes a piece as soon as it is there, and **never** waits for a second one, see `src/reader.rs`. "
            .repeat(5);
    format!(
        "{steps}say Part {n}. {words}\\n\\n```rust\\n{code}```\\n\\n{words}\\n\\n| Part | What it does | After |\\n|---|---|---:|\\n\
         {rows}\\n![the shop]({picture})\\n\\n- {words}\\n- {words}"
    )
}

/// A talk of so many turns, and in it an agent that writes at its end. `others` write in other sessions.
fn long(turns: usize, others: usize) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.window.rate.screen = 60.0;
    for n in 0..others {
        s.say(&format!("say Begun {n}.\nstream 900 large"));
        s.until("another works", |s| s.says(".answer").contains(&format!("Begun {n}.")));
        s.press("#new-tab");
    }
    for n in 0..turns {
        let picture = page_png(&s, &format!("shop-{n}.png"), [40 + 7 * n as u8, 90, 160, 255]);
        s.does(InputEvent::Text(turn(n, 25, &picture)));
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.until("a turn is over", |s| {
            s.window.nova.desk.running().len() == others && s.says(".answer").contains(&format!("Part {n}. "))
        });
    }
    s.say("stream 900 large");
    s.until("all write", |s| s.window.nova.desk.running().len() == others + 1);
    s.window.ui.blur();
    s.draw();
    s
}

/// What the hand does before the picture `n`.
type Hand = fn(&mut Screen, NodeId, usize);

fn wheel(s: &mut Screen, talk: NodeId, dy: f32, precise: bool) {
    let ((x, y), phase, mods) = (s.middle(talk), ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise, phase, momentum: phase, mods });
}

/// Up for four seconds, down for two, and up again.
fn way(n: usize) -> f32 {
    if n / 120 % 3 == 2 { 1.0 } else { -1.0 }
}

const HANDS: [(&str, Hand); 5] = [
    ("nothing, it stands at the end", |_, _, _| {}),
    ("a wheel, ten steps a second", |s, talk, n| {
        if n.is_multiple_of(6) {
            wheel(s, talk, 100.0 * way(n), false);
        }
    }),
    ("a touchpad", |s, talk, n| wheel(s, talk, 45.0 * way(n), true)),
    ("a throw", |s, talk, n| wheel(s, talk, 400.0 * way(n), true)),
    ("the bar at its side", |s, talk, n| {
        let [x, y, w, h] = s.rect(talk);
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        let at = (x + w - 5.0, y + h * (0.95 - 0.9 * ((n % 240) as f32 / 120.0 - 1.0).abs()));
        s.does(InputEvent::PointerMove { x: at.0, y: at.1, pointer, mods });
        if n == 0 {
            s.does(InputEvent::PointerDown { x: at.0, y: at.1, button, clicks: 1, pointer, mods });
        }
    }),
];

/// Code in an answer is light and grey: words of the language and what is remarked are told apart, and all else looks as the
/// line it stands in. Each number, name and bracket had an element of its own all the same, 1,200 in 60 lines, and those
/// were most of what an answer took to come, to be laid out and to go.
#[test]
fn only_what_looks_different_in_code_is_a_piece_of_its_own() {
    let mut s = long(1, 0);
    s.until("the code has its colours", |s| !s.all(".answer .md pre .tk-comment").is_empty());
    let doc = &s.window.ui;
    let color = |id| doc.node(id).style().computed.color(stencil_ui::css::Property::Color).to_rgba8();
    let pieces = s.all(".answer .md pre code > span > span");
    let same = pieces.iter().filter(|it| color(**it) == color(doc.parent(**it).unwrap())).count();
    let of = |what: &str| s.all(&format!(".answer .md pre {what}")).len();
    assert_eq!((of(".tk-keyword") > 0, of(".tk-comment")), (true, 60), "what looks different is there");
    assert_eq!(same, 0, "of {} pieces so many look like their line", pieces.len());
}

/// These keys did nothing in a talk. They go through it also from the box, as long as nothing in there needs them.
#[test]
fn the_page_keys_go_through_a_talk() {
    let mut s = long(3, 0);
    let talk = s.one(".pane.on .talk-scroll");
    let at = |s: &Screen| s.window.ui.node(talk).scroll.y;
    let high = s.rect(talk)[3];
    let press = |s: &mut Screen, key, times: usize| {
        for _ in 0..times {
            s.key(key, Modifiers::default());
        }
        s.run(1500.0);
    };
    for boxed in [false, true] {
        if boxed {
            s.press(".pane.on .field");
        }
        let was = at(&s);
        press(&mut s, Key::PageUp, 1);
        let page = was - at(&s);
        assert!(page > high * 0.5 && page < high, "one page up is {page} of {high}");
        // Pressed again while it still goes, none is lost.
        press(&mut s, Key::PageUp, 2);
        let two = was - page - at(&s);
        assert!((two - 2.0 * page).abs() < page * 0.2, "two more are {two}, and one was {page}");
        press(&mut s, Key::PageDown, 1);
        assert!(was - at(&s) < 2.2 * page, "one down again");
        press(&mut s, Key::Home, 1);
        assert_eq!(at(&s), 0.0, "to its beginning");
        press(&mut s, Key::PageUp, 1);
        assert_eq!(at(&s), 0.0, "and no further");
        press(&mut s, Key::End, 1);
        // What was not seen yet is taken for higher or lower than it is, and the end with it.
        let end = s.window.ui.max_scroll(talk).y;
        assert!(at(&s) >= end - 1.0, "and to its end: {} of {end}", at(&s));
        assert_eq!(s.window.ui.focused().is_some(), boxed, "who writes still writes");
    }
    // Space is a letter in the box, and presses a button that has the keyboard.
    let was = at(&s);
    s.key(Key::Space, Modifiers { shift: true, ..Modifiers::default() });
    s.run(600.0);
    // An agent writes at its end, and one reads along.
    assert!(at(&s) >= was, "with the keyboard in the box");
    // What it presses may open something below.
    let copies = s.all(".pane.on .talk-rows button").pop().expect("a button in the talk");
    s.window.ui.focus(copies);
    s.key(Key::Space, Modifiers { shift: true, ..Modifiers::default() });
    s.run(600.0);
    assert!(at(&s) >= was, "with the keyboard on a button");
    s.press(".pane.on .field");
    // In words Home and End are the caret's, and with a page one still looks something up.
    s.does(InputEvent::Text("two\nlines".into()));
    s.run(500.0);
    let was = at(&s);
    assert!(!s.takes_key(Key::Home, Modifiers::default()) && !s.takes_key(Key::End, Modifiers::default()));
    assert!(s.takes_key(Key::PageUp, Modifiers::default()));
    s.run(1500.0);
    assert!(at(&s) < was - high * 0.5, "a page up from the words");
    let was = at(&s);
    s.window.ui.reduced_motion = true;
    s.key(Key::PageDown, Modifiers::default());
    s.frame();
    assert!(at(&s) > was + high * 0.5, "with less motion it is there at once");
}

/// Decided 81. However long the way is, its last piece is seen, and one sees from where it came. With less motion it is there
/// at once, and at the very same place.
#[test]
fn whatever_leads_through_a_talk_glides_there() {
    let mut s = long(8, 0);
    let (talk, thing) = (s.one(".pane.on .talk-scroll"), s.window.nova.here().unwrap());
    let at = |s: &Screen| s.window.ui.node(talk).scroll.y;
    let high = s.rect(talk)[3];
    // The last words of an early turn.
    let place = s.window.nova.desk.row_ids(thing).nth(6).unwrap().0.item;
    let shift = Modifiers { shift: true, ..Modifiers::default() };
    let press = |key, mods| Box::new(move |s: &mut Screen| s.key(key, mods)) as Box<dyn Fn(&mut Screen)>;
    let ways = [
        ("Home", press(Key::Home, Modifiers::default())),
        ("End", press(Key::End, Modifiers::default())),
        ("a place in the talk", Box::new(move |s: &mut Screen| s.window.nova.act(|d| d.go_to(thing, Some(place))))),
        ("Page Down", press(Key::PageDown, Modifiers::default())),
        ("Page Up", press(Key::PageUp, Modifiers::default())),
        ("Space", press(Key::Space, Modifiers::default())),
        ("Shift and Space", press(Key::Space, shift)),
    ];
    let mut faults = vec![];
    for (name, goes) in ways {
        let from = at(&s);
        goes(&mut s);
        let mut way = vec![from];
        for _ in 0..180 {
            s.frame();
            way.push(at(&s));
        }
        let to = *way.last().unwrap();
        let steps: Vec<f32> = way.windows(2).map(|it| it[1] - it[0]).filter(|it| *it != 0.0).collect();
        // From far away it begins one page before its end.
        let far = usize::from((to - from).abs() > high);
        let largest = steps.iter().skip(far).fold(0.0_f32, |most, it| most.max(it.abs()));
        if way.iter().any(|it| *it < 0.0) {
            faults.push(format!("{name} went over the first row: {way:?}"));
        }
        if (to - from).abs() < 100.0 || steps.len() < 12 || largest > high / 6.0 {
            faults.push(format!("{name}: from {from} to {to} in {} steps, the largest {largest}", steps.len()));
        }
        // What is measured on the way moves the numbers a little, and nobody sees that.
        if steps.iter().skip(1).any(|it| it.signum() != (to - from).signum() && it.abs() > 60.0) {
            faults.push(format!("{name} went back: {steps:?}"));
        }
        if name == "a place in the talk" {
            // It is lit when one is there, and that is for a moment.
            goes(&mut s);
            s.run(100.0);
            s.key(Key::End, Modifiers::default());
            s.run(2_500.0);
            goes(&mut s);
            s.until("it is lit", |s| !s.all(".is-meant").is_empty());
            let row = s.rect(s.one(".is-meant"));
            let [_, top, _, tall] = s.rect(talk);
            if row[1] + row[3] < top || row[1] > top + tall || (at(&s) - to).abs() > 2.0 {
                faults.push(format!("{name}: lit at {row:?}, at {} on the way to {to}", at(&s)));
            }
            s.window.ui.reduced_motion = true;
            s.key(Key::End, Modifiers::default());
            s.run(300.0);
            goes(&mut s);
            s.frame();
            s.frame();
            let once = at(&s);
            s.run(300.0);
            if (at(&s) - once).abs() > 2.0 || (at(&s) - to).abs() > 2.0 {
                faults.push(format!("{name}: glided to {to}, at once {once}, and then {}", at(&s)));
            }
            s.window.ui.reduced_motion = false;
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// `NOVA_PICTURES=<folder>`: Page Up, then Page Down and End, every second picture of a screen of 60.
#[test]
#[ignore = "a film to look at"]
fn film_of_the_page_keys() {
    let folder = std::path::PathBuf::from(std::env::var_os("NOVA_PICTURES").expect("a folder")).join("page-keys");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = long(3, 0);
    s.run(1000.0);
    let (mut n, talk) = (0, s.one(".pane.on .talk-scroll"));
    let mut told = String::new();
    for key in [Key::PageUp, Key::PageUp, Key::PageDown, Key::End, Key::Home, Key::Space] {
        s.key(key, Modifiers::default());
        for _ in 0..24 {
            s.picture(&folder.join(format!("{n:03}.png")));
            told.push_str(&format!("{n:03} {key:?}: {:.0}\n", s.window.ui.node(talk).scroll.y));
            s.frame();
            s.frame();
            n += 1;
        }
    }
    std::fs::write(folder.join("where.txt"), told).unwrap();
}

/// `NOVA_PICTURES=<folder> cargo nextest run --run-ignored all -E 'test(how_a_long_talk_scrolls)'` writes the table there.
/// Each hand goes as before that and as it is now. `NOVA_TURNS=16`: of 50 steps each. `NOVA_OTHERS=4`, `NOVA_SECONDS=8`, `NOVA_ONLY=wheel`.
#[test]
#[ignore = "a measurement"]
fn how_a_long_talk_scrolls() {
    let set = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let number = |name, or| set(name, or).parse::<usize>().unwrap();
    let (turns, others, seconds, only) =
        (number("NOVA_TURNS", "16"), number("NOVA_OTHERS", "4"), number("NOVA_SECONDS", "8"), set("NOVA_ONLY", ""));
    let mut s = long(turns, others);
    let mut table = "| The hand | pictures a second | worked out, ms: middle, 19 of 20, worst | drawn, ms: middle, 19 of 20, worst | from the hand to the picture, ms: middle, 19 of 20, worst | of so many worked on for more than 8 ms, 16.7 ms | points gone |\n|---|---|---|---|---|---|---|\n".to_owned();
    let both = HANDS.into_iter().filter(|it| it.0.contains(&only)).flat_map(|it| [(it, true), (it, false)]);
    for ((name, hand), before) in both {
        crate::talk::rows::AS_BEFORE.set(before);
        let name = format!("{name}, {}", if before { "before" } else { "now" });
        if !s.all(".looks-up .to-end").is_empty() {
            s.press(".to-end");
        }
        s.run(1500.0);
        let (mut works, mut draws, mut whole, mut went) = (vec![], vec![], vec![], 0.0);
        let (from, begins, mut next) = (Instant::now(), s.now, s.now);
        let ms = || from.elapsed().as_secs_f64() * 1000.0;
        let (talk, list) = (s.one(".pane.on .talk-scroll"), s.one(".pane.on .talk-rows"));
        let each = std::env::var_os("NOVA_EACH").is_some();
        for n in 0..seconds * 60 {
            next = (next + APART).max(begins + ms());
            std::thread::sleep(Duration::from_secs_f64((next - begins - ms()).max(0.0) / 1000.0));
            let (at, used, y) = (Instant::now(), thread_cpu_ms(), s.window.ui.node(talk).scroll.y);
            let had = s.window.ui.mounted_items(list);
            hand(&mut s, talk, n);
            s.pictures.invalidate();
            s.goes_to_picture(next);
            let worked = thread_cpu_ms();
            if s.window.ui.needs_paint() {
                s.draw();
                works.push(worked - used);
                draws.push(thread_cpu_ms() - worked);
                whole.push(at.elapsed().as_secs_f64() * 1000.0);
                let has = s.window.ui.mounted_items(list);
                let new = has.clone().filter(|it| !had.contains(it)).count();
                if each && (new > 0 || worked - used > 4.0) {
                    let gone = had.clone().filter(|it| !has.contains(it)).count();
                    println!(
                        "{name} {n}: {:.1} ms, {new} rows came, {gone} went, {} are there",
                        worked - used,
                        has.len()
                    );
                }
            }
            went += (s.window.ui.node(talk).scroll.y - y).abs();
        }
        let (long, button) = (ms() / 1000.0, PointerButton::Primary);
        s.does(InputEvent::PointerUp {
            x: 700.0,
            y: 300.0,
            button,
            pointer: Pointer::default(),
            mods: Modifiers::default(),
        });
        let all = |all: &mut Vec<f64>| {
            all.sort_by(f64::total_cmp);
            let at = |part: f64| all[((all.len() as f64 * part) as usize).min(all.len() - 1)];
            format!("{:.2}, {:.2}, {:.2}", at(0.5), at(0.95), at(1.0))
        };
        let late = [8.0, APART].map(|most| works.iter().zip(&draws).filter(|it| it.0 + it.1 > most).count());
        let row = format!(
            "| {name} | {:.1} | {} | {} | {} | {}: {}, {} | {went:.0} |",
            whole.len() as f64 / long,
            all(&mut works),
            all(&mut draws),
            all(&mut whole),
            whole.len(),
            late[0],
            late[1],
        );
        println!("{row}");
        table += &(row + "\n");
    }
    notes("how-a-long-talk-scrolls", &table);
}
