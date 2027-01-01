//! Somebody who did not build the way back tries to break it (130): the window gets wider or the letters larger while one is away,
//! it takes six minutes, pictures and diagrams stand in the talk, its agent works on, and one comes back in each way there is.

use std::time::{Duration, Instant};

use nova_desk::View;
use nova_model::ThingId;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, ScrollPhase};

use super::back_tests::{rests, says, sight, steps, under};
use super::tests::{page_png, thing};
use crate::pages::storm::Luck;
use crate::tests::Screen;

const DIAGRAM: &str = "```mermaid\\nxychart-beta\\n    x-axis [Mon, Tue, Wed]\\n    y-axis \\\"Orders\\\"\\n    bar [214, 198, 240]\\n```\\n";

/// A talk of some turns. Each has steps, a long list whose points differ, and with `shows` a picture and a diagram.
fn talk(s: &mut Screen, luck: &mut Luck, shows: bool) -> ThingId {
    let mut n = 0;
    let picture = shows.then(|| page_png(s, "jars.png", [40, 120, 220, 255]));
    for turn in 0..4 {
        let script = steps(luck, &mut n, 4);
        let points: String = (0..14)
            .map(|it| {
                let long =
                    "The jars of the market are counted twice, and then once more by hand. ".repeat(1 + luck.to(4));
                format!("- Point {it} of turn {turn}. {long}\\n")
            })
            .collect();
        let show = picture.as_ref().map_or(String::new(), |it| {
            format!("say Look at this:\\n\\n![The jars]({it})\\n\\n{DIAGRAM}\\nThat was {turn}.\n")
        });
        says(s, format!("{script}{show}say These are they:\\n\\n{points}\\nTurn {turn} is over."));
        s.until("a turn is over", |s| s.says(".answer").contains(&format!("Turn {turn} is over.")) && rests(s));
    }
    thing(s)
}

/// The points in sight, and how far under the upper edge each begins.
fn points(s: &mut Screen) -> Vec<(String, f32)> {
    let scroll = s.one(".pane.on .talk-scroll");
    let [_, top, _, high] = s.rect(scroll);
    let all: Vec<NodeId> = s.window.ui.query_all_in(scroll, ".talk-rows li").unwrap();
    let mut all: Vec<_> = all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1] - top)).collect();
    all.retain(|it| it.1 >= 0.0 && it.1 < high);
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all.iter_mut().for_each(|it| it.0 = it.0.split('.').next().unwrap().to_owned());
    all
}

/// Up to where points fill the page.
fn goes_up(s: &mut Screen, far: f32) {
    s.wheel(".pane.on .talk-scroll", -far);
    s.run(1_000.0);
    for _ in 0..20 {
        if points(s).len() > 4 {
            return;
        }
        s.wheel(".pane.on .talk-scroll", -300.0);
        s.run(600.0);
    }
    panic!("no points above");
}

#[derive(Clone, Copy, Debug)]
enum Way {
    List,
    Tab,
    Key,
    Goes,
}

fn comes_back(s: &mut Screen, talk: ThingId, way: Way) {
    // A narrow window has no list beside the talk.
    let way =
        if s.all(&format!("#side-{talk}, #in-{talk}")).is_empty() && matches!(way, Way::List) { Way::Tab } else { way };
    match way {
        Way::List => s.press(&format!("#side-{talk}, #in-{talk}")),
        Way::Tab => {
            let tab = s.window.nova.desk.tabs().iter().find(|it| it.main == View::Thing(talk)).unwrap().id;
            s.press(&format!("#tab-{tab}"));
        }
        Way::Key => s.key(Key::Tab, Modifiers { primary: true, ..Modifiers::default() }),
        Way::Goes => s.window.nova.act(|d| d.go(View::Thing(talk))),
    }
}

/// So many pictures, in time with the engine. The largest way that `of` was from `at` in any of them, and in which.
fn watches(s: &mut Screen, many: usize, mut of: impl FnMut(&mut Screen) -> f32) -> (f32, usize) {
    let (from, start, mut worst) = (Instant::now(), s.now, (0.0_f32, 0));
    for picture in 0..many {
        s.keeps_time(from, start);
        std::thread::sleep(Duration::from_millis(3));
        let off = of(s).abs();
        if off > worst.0 {
            worst = (off, picture);
        }
    }
    worst
}

fn finds(shows: bool, away: impl Fn(&mut Screen), may: f32) -> Vec<String> {
    let mut bad = vec![];
    for (seed, way) in (1..).zip([Way::List, Way::Tab, Way::Key, Way::Goes]) {
        let mut luck = Luck(seed * 0x9E37_79B9);
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 800.0, 1.0);
        let talk = talk(&mut s, &mut luck, shows);
        s.window.ui.blur();
        goes_up(&mut s, 900.0 + 700.0 * seed as f32);
        let (read, at) = points(&mut s)[0].clone();
        s.press("#new-tab");
        s.run(300.0);
        away(&mut s);
        comes_back(&mut s, talk, way);
        let off = |s: &mut Screen| points(s).iter().find(|it| it.0 == read).map_or(9_999.0, |it| it.1 - at);
        let worst = watches(&mut s, 90, off);
        if worst.0 > may {
            let now: Vec<_> = points(&mut s).into_iter().take(3).collect();
            bad.push(format!(
                "{way:?}: {read} stood at {at:.0}, {:.0} off in picture {}, now {now:?}",
                worst.0, worst.1
            ));
        }
    }
    bad
}

#[test]
fn one_comes_back_in_each_way_to_the_line_they_read() {
    assert_eq!(finds(false, |_| {}, 1.0), [""; 0]);
}

#[test]
fn one_comes_back_to_the_line_also_among_pictures_and_diagrams() {
    assert_eq!(finds(true, |_| {}, 1.0), [""; 0]);
}

#[test]
fn one_comes_back_to_the_line_after_six_minutes() {
    assert_eq!(finds(true, |s| (0..7).for_each(|_| s.jump(60.0)), 1.0), [""; 0]);
}

/// What stands over it gets lower or higher, and the line that was the first in sight is still there. It may stand some lines
/// further up or down.
#[test]
fn one_comes_back_to_the_line_in_a_wider_window() {
    assert_eq!(finds(false, |s| wide(s, 1_500.0), 60.0), [""; 0]);
}

#[test]
fn one_comes_back_to_the_line_in_a_narrower_window() {
    assert_eq!(finds(false, |s| wide(s, 640.0), 60.0), [""; 0]);
}

#[test]
fn one_comes_back_to_the_line_with_larger_letters() {
    let larger = |s: &mut Screen| {
        s.window.nova.act(|d| d.show_size(125));
        s.run(300.0);
    };
    assert_eq!(finds(false, larger, 60.0), [""; 0]);
}

/// The place is kept as so many points into the row. In an answer of many pages that is another place once its lines are longer.
#[test]
fn one_comes_back_to_the_line_of_a_long_answer_when_its_lines_got_longer_or_shorter() {
    let mut bad = vec![];
    for (from, to, size) in
        [(1_000.0, 1_000.0, 100), (640.0, 1_000.0, 100), (1_000.0, 640.0, 100), (1_000.0, 1_000.0, 125)]
    {
        let mut luck = Luck(3);
        let mut s = Screen::new();
        s.window.ui.set_viewport(from, 800.0, 1.0);
        let points_of_it: String = (0..80)
            .map(|it| {
                let long =
                    "The jars of the market are counted twice, and then once more by hand. ".repeat(1 + luck.to(4));
                format!("- Point {it} of turn 0. {long}\\n")
            })
            .collect();
        says(&mut s, format!("say These are they:\\n\\n{points_of_it}\\nTurn 0 is over."));
        s.until("it is over", |s| s.says(".answer").contains("Turn 0 is over.") && rests(s));
        let talk = thing(&s);
        s.window.ui.blur();
        goes_up(&mut s, 1_500.0);
        let (read, at) = points(&mut s)[0].clone();
        s.press("#new-tab");
        s.run(300.0);
        s.window.nova.act(|d| d.show_size(size));
        wide(&mut s, to);
        comes_back(&mut s, talk, Way::Goes);
        s.run(600.0);
        let scroll = s.one(".pane.on .talk-scroll");
        let all: Vec<NodeId> = s.window.ui.query_all_in(scroll, ".talk-rows li").unwrap();
        let one = all.into_iter().find(|it| s.window.ui.text_content(*it).starts_with(&format!("{read}.")));
        let is = one.map_or(9_999.0, |it| s.rect(it)[1] - s.rect(scroll)[1]);
        // Four lines of eighty points: nobody has to look for it.
        if (is - at).abs() > 100.0 {
            bad.push(format!("{from} to {to}, {size} %: {read} was first at {at:.0}, now at {is:.0}"));
        }
    }
    assert_eq!(bad, [""; 0]);
}

fn wide(s: &mut Screen, wide: f32) {
    s.window.ui.set_viewport(wide, 800.0, 1.0);
    s.run(300.0);
}

/// Who read the end is at the end in the first picture, and goes on with what comes, whatever happened meanwhile.
#[test]
fn who_read_the_end_sees_the_end_and_goes_on_with_it() {
    let mut bad = vec![];
    for (name, size, width, minutes) in [
        ("as it was", 100, 1000.0, 0),
        ("wider", 100, 1500.0, 0),
        ("narrower", 100, 640.0, 0),
        ("larger", 125, 1000.0, 0),
        ("later", 100, 1000.0, 7),
    ] {
        let mut luck = Luck(77);
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 800.0, 1.0);
        let talk = talk(&mut s, &mut luck, true);
        let mut n = 1_000;
        let script = steps(&mut luck, &mut n, 12);
        says(&mut s, format!("say It is held.\nhold go\n{script}say All of it is over."));
        s.until("it holds", |s| s.says(".answer").contains("It is held."));
        s.run(1_000.0);
        s.press("#new-tab");
        s.run(300.0);
        s.window.nova.act(|d| d.show_size(size));
        wide(&mut s, width);
        (0..minutes).for_each(|_| s.jump(60.0));
        comes_back(&mut s, talk, Way::Goes);
        let worst = watches(&mut s, 60, under);
        if worst.0 > 1.0 {
            bad.push(format!("{name}: the end was {:.0} off in picture {}", worst.0, worst.1));
        }
        s.goes_on("go");
        s.until("it is over", |s| s.says(".answer").contains("All of it is over.") && rests(s));
        s.run(1_500.0);
        let off = under(&mut s);
        if off.abs() > 1.0 {
            bad.push(format!("{name}: it did not go on with the end, {off:.0} off"));
        }
    }
    assert_eq!(bad, [""; 0]);
}

/// Reading further up, one stays while its agent works on and its steps go into lines. Only the wheel moves what one reads.
#[test]
fn only_the_hand_moves_what_one_reads_while_its_agent_works() {
    let mut bad = vec![];
    for seed in 1..=4 {
        let mut luck = Luck(seed * 31);
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 800.0, 1.0);
        let _ = talk(&mut s, &mut luck, true);
        let mut n = 1_000;
        let (first, then) = (steps(&mut luck, &mut n, 6), steps(&mut luck, &mut n, 60));
        says(&mut s, format!("{first}say It is held.\nhold go\n{then}say All of it is over."));
        s.until("it holds", |s| s.says(".answer").contains("It is held."));
        s.window.ui.blur();
        goes_up(&mut s, 2_500.0);
        let (read, at) = points(&mut s)[3].clone();
        s.goes_on("go");
        let mut down = 0.0;
        for picture in 0..200 {
            if picture % 50 == 20 {
                s.wheel(".pane.on .talk-scroll", 20.0);
                s.run(300.0);
                down += 20.0;
            }
            s.frame();
            std::thread::sleep(Duration::from_millis(3));
            let is = points(&mut s).iter().find(|it| it.0 == read).map_or(9_999.0, |it| it.1);
            if (is - (at - down)).abs() > 1.0 {
                bad.push(format!("seed {seed}, picture {picture}: {read} is at {is:.0} and not at {:.0}", at - down));
                break;
            }
        }
        s.until("it is over", rests);
    }
    assert_eq!(bad, [""; 0]);
}

/// The hand is on the wheel in the pictures in which one comes back. Where it goes is where one is, and nothing takes it back.
#[test]
fn who_scrolls_as_soon_as_they_are_back_goes_on_from_there() {
    let mut bad = vec![];
    for late in [0, 1, 2, 5] {
        let mut luck = Luck(5);
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 800.0, 1.0);
        let talk = talk(&mut s, &mut luck, true);
        s.window.ui.blur();
        goes_up(&mut s, 2_000.0);
        let (read, at) = points(&mut s)[1].clone();
        s.press("#new-tab");
        s.run(300.0);
        comes_back(&mut s, talk, Way::Goes);
        (0..late).for_each(|_| s.frame());
        if late == 0 {
            s.frame();
        }
        let scroll = s.one(".pane.on .talk-scroll");
        let (x, y) = s.middle(scroll);
        for _ in 0..3 {
            s.does(InputEvent::Wheel {
                x,
                y,
                dx: 0.0,
                dy: 40.0,
                precise: true,
                phase: ScrollPhase::default(),
                momentum: ScrollPhase::default(),
                mods: Modifiers::default(),
            });
            s.frame();
        }
        s.run(600.0);
        let is = points(&mut s).iter().find(|it| it.0 == read).map_or(9_999.0, |it| it.1 - at);
        if (is + 120.0).abs() > 1.5 {
            bad.push(format!("after {late} pictures: 120 down, and it went {:.0}", -is));
        }
    }
    assert_eq!(bad, [""; 0]);
}

/// Two windows of the same program look at one talk, each at a place of its own.
#[test]
fn two_windows_have_a_place_each_in_one_talk() {
    let mut luck = Luck(9);
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    let talk = talk(&mut s, &mut luck, false);
    s.window.ui.blur();
    goes_up(&mut s, 2_400.0);
    let mut two = s.second();
    two.window.ui.set_viewport(1000.0, 800.0, 1.0);
    two.until("it knows the talk", |two| two.window.nova.desk.thing(talk).is_some());
    two.window.nova.act(|d| d.go(View::Thing(talk)));
    two.until("its words are there", |two| two.says(".answer").contains("Turn 3 is over."));
    two.run(500.0);
    assert!(under(&mut two).abs() < 2.0, "a window that had no place there begins at the end");
    let (read, at) = points(&mut s)[0].clone();
    s.press("#new-tab");
    s.run(300.0);
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    let off = |s: &mut Screen| points(s).iter().find(|it| it.0 == read).map_or(9_999.0, |it| it.1 - at);
    assert!(watches(&mut s, 60, off).0 <= 1.0);
    two.run(200.0);
    assert!(under(&mut two).abs() < 2.0, "and the other one stays at the end");
    assert!(!sight(&mut two).is_empty());
}

/// Nova is closed and opened again. One still reads where one read.
#[test]
fn one_comes_back_to_the_line_after_a_new_start() {
    let mut luck = Luck(21);
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    let talk = talk(&mut s, &mut luck, true);
    s.window.ui.blur();
    goes_up(&mut s, 2_000.0);
    let (read, at) = points(&mut s)[0].clone();
    s.press("#new-tab");
    s.run(600.0);
    let mut s = s.again_with(|window| window.ui.set_viewport(1000.0, 800.0, 1.0));
    s.until("it knows the talk", |s| s.window.nova.desk.thing(talk).is_some());
    comes_back(&mut s, talk, Way::Goes);
    s.until("its words are there", |s| s.says(".answer").contains("of turn"));
    s.run(1_000.0);
    let now = points(&mut s);
    assert!(now.iter().any(|it| it.0 == read && (it.1 - at).abs() < 1.0), "{read} was at {at}, now {:?}", now.first());
}
