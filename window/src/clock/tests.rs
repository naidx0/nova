use std::path::PathBuf;

use nova_desk::words;
use nova_model::Ms;
use stencil_effects::glyph::DocumentGlyphEffects;
use stencil_ui::{Document, NodeId, Tag, ui};

use super::{AT_REST, CROSSES, HOUR, MINUTE, PASSES, Passes, TOGETHER, Was, brief, lasts, turn};
use crate::nova::WALL;
use crate::tests::Screen;

const DAY: Ms = 24 * HOUR;

fn heard(s: &Screen, what: &str) -> String {
    s.window.ui.attr(s.one(what), "aria-label").and_then(|it| it.text()).unwrap_or_default().into_owned()
}

/// A session that rests, and when something came in it last.
fn one(s: &mut Screen) -> Ms {
    s.say("say Bread");
    // Nothing runs before it began either, and who leaves then has not seen what came: it says "Done" and no time.
    s.until("it rests", |s| s.says(".answer").contains("Bread") && s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    // One that one looked at and left has a time at its end.
    s.press("#new-tab");
    s.until("its time", |s| s.says(".session .end") == "now");
    s.window.nova.desk.thing(thing).unwrap().touched
}

/// "Sidebar reminder timing has low update times it looks like as well and can provide stale updates at times."
#[test]
fn a_list_that_nobody_touches_says_how_long_ago_by_itself() {
    let mut s = Screen::new();
    let touched = one(&mut s);
    for (long, says) in [(3 * MINUTE, "3 min"), (2 * HOUR, "2 h"), (2 * DAY, "2 d")] {
        WALL.set(Some(touched + long + 1_000));
        s.frame();
        assert_eq!(s.says(".session .end"), says);
        let heard = heard(&s, ".session .what");
        assert!(heard.split(", ").any(|it| it == says), "a reader hears what stands there: {heard}");
    }
    WALL.set(None);
}

/// What an agent did for 3 s was a moment ago then, in the same place of a line. Nothing stood there until the next change.
#[test]
fn where_something_counted_it_says_then_how_long_ago_that_was() {
    let mut s = Screen::new();
    let wall = 1_800_000_000_000;
    WALL.set(Some(wall));
    let doc = &mut s.window.ui;
    let body = doc.body();
    for (works, says) in [(true, "3 s"), (false, "now"), (true, "3 s"), (false, "now")] {
        let line = ui!(retain doc, body => <p>
            if works { {|doc: &mut Document, at| super::short(doc, at, wall - 3_000)} } else { {|doc: &mut Document, at| brief(doc, at, wall)} }
        </p>);
        assert_eq!((doc.text_content(line).trim(), doc.children(line).len()), (says, 1));
    }
    WALL.set(None);
}

/// The window sleeps with the computer. Its first picture after that says what is right.
#[test]
fn a_list_that_slept_says_the_right_time_in_its_first_picture() {
    let mut s = Screen::new();
    let touched = one(&mut s);
    s.window.ui.set_occluded(true);
    WALL.set(Some(touched + 5 * HOUR));
    s.frame();
    assert_eq!(s.says(".session .end"), "now", "nobody sees it, so nothing is done for it");
    s.window.ui.set_occluded(false);
    s.frame();
    assert_eq!(s.says(".session .end"), "5 h");
    // The clock was wrong and is put right.
    WALL.set(Some(touched + 20 * MINUTE));
    s.frame();
    assert_eq!(s.says(".session .end"), "20 min");
    WALL.set(None);
}

/// "Until 0:36" stood there for as long as nothing else happened in the list.
#[test]
fn the_hour_of_a_limit_goes_when_it_has_come() {
    let mut s = Screen::new();
    s.say("say I begin\nlimit 95");
    s.until("its limit", |s| s.says(".session .end").starts_with("Until "));
    let until = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap().limit.unwrap().until.unwrap();
    WALL.set(Some(until - 2_000));
    s.frame();
    assert!(s.says(".session .end").starts_with("Until "));
    WALL.set(Some(until + 1_000));
    s.frame();
    assert_eq!(s.says(".session .end"), words::sign(nova_desk::Sign::Limit));
    WALL.set(None);
}

/// "Overloaded. Again in 8 s, 2 of 10": it counts down by itself, and then it says that it tries. A reader hears that it does
/// so once, and no seconds.
#[test]
fn how_long_it_waits_before_it_tries_again_counts_down() {
    let mut s = Screen::new();
    s.say("again 8000 2 10 Overloaded\nwait");
    s.until("why", |s| s.says(".talk-says").starts_with("Overloaded. "));
    let at = s.window.nova.desk.thing(s.window.nova.here().unwrap()).unwrap().again.unwrap();
    let tries = "Overloaded. Trying again, 2 of 10";
    for (left, says) in
        [(8, "Overloaded. Again in 8 s, 2 of 10"), (3, "Overloaded. Again in 3 s, 2 of 10"), (0, tries), (-5, tries)]
    {
        WALL.set(Some(at - left * 1_000));
        s.run(1_100.0);
        assert_eq!((s.says(".talk-says"), heard(&s, ".talk-does")), (says.into(), tries.into()));
        if left == 8 {
            s.shots("tries-again", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
        }
    }
    WALL.set(None);
}

/// So many that were so long ago, in a window with nothing else in it.
fn many(doc: &mut Document, wall: Ms, ago: impl Iterator<Item = Ms>) -> Vec<(NodeId, Ms)> {
    let body = doc.body();
    let all = doc.create(Tag::Div);
    doc.append(body, all);
    ago.map(|ago| {
        let place = doc.create(Tag::Div);
        doc.append(all, place);
        (brief(doc, place, wall - ago), wall - ago)
    })
    .collect()
}

/// How often a window wakes in so long with these, and that nothing in it is wrong for longer than it may be.
fn wakes(ago: impl Iterator<Item = Ms>, long: Ms) -> usize {
    wakes_in(&mut Screen::new(), TOGETHER, ago, long)
}

fn wakes_in(s: &mut Screen, together: Ms, ago: impl Iterator<Item = Ms>, long: Ms) -> usize {
    let wall = 1_800_000_000_000;
    WALL.set(Some(wall));
    let doc = &mut s.window.ui;
    let root = doc.root();
    doc.take_state::<Passes>(root);
    let all = many(doc, wall, ago);
    let from = doc.now;
    let mut times = 0;
    loop {
        turn(doc);
        let next = doc.state::<Passes>(root).unwrap().asked.unwrap().0;
        let at = wall + (next - from) as Ms;
        // The moment before it wakes is the one in which they are wrong for longest.
        for (node, then) in &all {
            let (says, long) = (doc.text_content(*node), at - 1 - then);
            // Right for some moment since then, and for none before.
            let mut may = (0..=together + 1_000).step_by(1_000).map(|late| words::ago(long - late));
            assert!(may.any(|it| it == says), "{says} after {long} ms");
        }
        if at > wall + long {
            break;
        }
        times += 1;
        doc.now = next;
        WALL.set(Some(at));
    }
    WALL.set(None);
    times
}

#[test]
fn a_window_wakes_for_a_time_only_when_one_changes_and_once_for_those_beside_each_other() {
    assert_eq!(wakes([30_000].into_iter(), HOUR), 60, "each minute of the first hour");
    // Not on the edge: the window wakes a little behind the moment, and that has to be within these hours and days too.
    assert_eq!(wakes([3 * HOUR + 1_000].into_iter(), 2 * HOUR), 2);
    assert_eq!(wakes([5 * DAY + 1_000].into_iter(), 3 * DAY), 3);
    // Forty that came one after the other in ten seconds are one.
    assert_eq!(wakes((0..40).map(|n| 30_000 + n * 240), HOUR), 60);
    // Forty as a list has them: three of this hour, some of today, and the others older.
    let list = (0..40).map(|n: Ms| if n < 3 { (n * 17 + 2) * MINUTE + n * 13_000 } else { n * n * 47 * MINUTE });
    let list = wakes(list, HOUR);
    println!("forty rows of a list: {list} times in an hour");
    assert!(list <= 220, "{list}");
}

/// Each picture there takes 90 MB for a moment. It was two a minute, and on a Mac each of them kept 46 MB for five seconds more.
#[test]
fn a_window_at_rest_wakes_once_a_minute_for_all_its_times() {
    let list = || (0..40).map(|n: Ms| n * MINUTE + n * 7_300 % MINUTE);
    let mut s = Screen::new();
    assert!(wakes_in(&mut s, TOGETHER, list(), 10 * MINUTE) > 30, "somebody was here a moment ago");
    let mut s = Screen::new();
    s.run(31_000.0);
    let times = wakes_in(&mut s, AT_REST, list(), 10 * MINUTE);
    assert!(times <= 11, "{times} times in ten minutes");
}

/// The engine says something, or the foot looks how busy the computer is: that wakes a window and draws nothing.
#[test]
fn in_a_window_at_rest_a_time_that_is_due_waits_for_the_others_whatever_wakes_it() {
    for rests in [false, true] {
        let mut s = Screen::new();
        if rests {
            s.run(31_000.0);
        }
        let wall = 1_800_000_000_000;
        WALL.set(Some(wall));
        let doc = &mut s.window.ui;
        let root = doc.root();
        doc.take_state::<Passes>(root);
        // One changes in ten seconds, and the other in thirty.
        let all = many(doc, wall, [50_000, 30_000].into_iter());
        turn(doc);
        let mut says = |after: Ms| {
            WALL.set(Some(wall + after));
            turn(doc);
            [0, 1].map(|n: usize| doc.text_content(all[n].0) == "1 min")
        };
        assert_eq!(says(12_000), [!rests, false]);
        assert_eq!(says(29_000), [!rests, false]);
        assert_eq!(says(30_100), [true, true]);
        WALL.set(None);
    }
}

#[test]
fn words_last_until_they_are_others() {
    let all: [fn(Ms) -> String; 6] =
        [words::ago, words::passed, words::said, words::quiet, words::last_seen, words::silent];
    for says in all {
        for from in [-90_000, 0, 59_999, MINUTE, 17 * MINUTE + 5, HOUR, 30 * HOUR, 49 * HOUR, 400 * DAY] {
            let (was, until) = (says(from), lasts(from, &says(from), &says));
            assert!(until > from && says(until - 1) == was, "{was}: from {from} until {until}");
        }
    }
    // And until something comes: each word is there for its whole minute, hour or day.
    for from in [-49 * HOUR, -3 * HOUR - 1, -3 * HOUR, -90_000, -MINUTE, -5] {
        let (was, until) = (words::between(from), lasts(from, &words::between(from), &words::between));
        assert!(until > from && words::between(until - 1) == was && words::between(until) != was, "{was}: {until}");
    }
    assert_eq!(lasts(25 * HOUR, "1 d", &words::ago), 2 * DAY, "nothing changes on that day");
    let limit = |ms| words::limit(ms, "until 9:40");
    assert_eq!(lasts(-3 * HOUR, "until 9:40", &limit), 0);
    assert_eq!(lasts(-30 * HOUR, &limit(-30 * HOUR), &limit), -DAY, "an hour in two days says nothing");
}

/// "We're doing the slot-up kind of blur thing, same as the footer, and it's really bad." It rolled while a hand was there; what
/// only passes is another one in one picture now, whoever looks.
#[test]
fn a_minute_more_is_there_in_one_picture() {
    let mut s = Screen::new();
    let touched = one(&mut s);
    WALL.set(Some(touched + 4 * MINUTE + 1_000));
    s.frame();
    s.run(400.0);
    WALL.set(Some(touched + 5 * MINUTE + 1_000));
    s.frame();
    let end = s.one(".session .end .digits");
    assert_eq!(s.window.ui.text_content(end), "5 min");
    assert!(!rolls(&s, end), "it is not on its way");
    WALL.set(None);
}

/// Whether anything in there is painted with letters that are on their way.
fn rolls(s: &Screen, node: NodeId) -> bool {
    let doc = &s.window.ui;
    doc.glyph_effects_active(node) || doc.children(node).iter().any(|&it| rolls(s, it))
}

/// Ten that work, beside a page in which nothing moves.
fn ten_that_work() -> Screen {
    let mut s = Screen::new();
    for n in 1..=10 {
        s.press("#new-tab");
        s.say("wait");
        s.until("it works", |s| s.window.nova.desk.running().len() == n);
    }
    // Not the talk of one of them: a light goes over its words. Nor a caret that blinks.
    s.press("#new-tab");
    s.window.ui.blur();
    s.until("ten rows that count", |s| s.all(".session .end .clock").len() == 10);
    // The wall goes with the pictures from here on, and no light goes over the titles for the next 21 s.
    let past = PASSES - s.now % PASSES + CROSSES + 200.0;
    let end = s.now + past;
    let (wall, from) = (crate::nova::now() / 1_000 * 1_000, s.now);
    while s.now < end {
        WALL.set(Some(wall + (s.now + 16.0 - from) as Ms));
        s.frame();
    }
    // Somebody is there.
    s.over_nothing();
    s
}

/// Ten seconds of them: how often a time was another one, the pictures between that, those in which a digit was on its way,
/// and what a second takes.
fn ten_seconds(s: &mut Screen) -> (usize, Vec<i32>, usize, f64) {
    const ENDS: &str = ".session .end .clock";
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    // What came before is drawn already.
    s.window.ui.scene(&gpu, &mut renderer);
    let (wall, from) = (crate::nova::now(), s.now);
    let (mut was, mut changed, mut between, mut rolled, mut took) = (s.each(ENDS), 0, vec![], 0, 0.0);
    for n in 1..=600 {
        let at = f64::from(n) * 1000.0 / 60.0;
        WALL.set(Some(wall + at as Ms));
        let begun = stencil_window::perf::thread_cpu_ms();
        s.frame_at(from + at);
        let drawn = s.window.ui.needs_paint();
        if drawn {
            s.window.ui.scene(&gpu, &mut renderer);
        }
        took += stencil_window::perf::thread_cpu_ms() - begun;
        rolled += usize::from(s.all(ENDS).into_iter().any(|it| rolls(s, it)));
        let says = s.each(ENDS);
        if says != was {
            (was, changed) = (says, changed + 1);
        } else if drawn {
            between.push(n);
        }
    }
    (changed, between, rolled, took / 10.0)
}

/// A digit changes once a second, and the list was drawn 13 times for it, with half digits in each.
#[test]
fn ten_that_work_are_drawn_once_a_second() {
    let mut s = ten_that_work();
    // The signs of who works have pictures of their own, which the system of a Mac plays. Without them it is only the times.
    s.all(".glyph").into_iter().for_each(|it| s.window.ui.set_style(it, "display: none"));
    let (changed, between, rolled, took) = ten_seconds(&mut s);
    WALL.set(None);
    let words = format!(
        "{changed} seconds, {} pictures between two, {rolled} with a digit on its way, {took:.2} ms a second",
        between.len()
    );
    crate::tests::notes("ten-that-work", &words);
    assert!((9..=11).contains(&changed), "{words}");
    assert!(between.is_empty() && rolled == 0, "{words}: {between:?}");
}

/// The words beside a time went to the side at ten seconds, at a minute and at ten. Before the words of a talk they still do
/// so once, at a minute: the room for hours would be a hole behind "5 s".
#[test]
fn a_time_has_its_room_from_the_start() {
    let mut s = Screen::new();
    // Each is looked at where it ends.
    s.window.ui.reduced_motion = true;
    s.frame();
    let all = [0, 9, 10, 59, 60, 65, 599, 600, 3_599, 3_600, 36_000, 86_399].map(|it| it * 1_000);
    let doc = &mut s.window.ui;
    let body = doc.body();
    for (place, says) in [
        ("session end", words::clock as fn(Ms) -> String),
        ("nova-time digits", words::clock),
        ("helper-time digits", words::clock),
        ("prints-note", words::clock),
        ("pl-since", words::clock),
        ("crew-sum", words::clock),
        ("hop-when digits", words::no_answer),
        ("talk-since", words::counts),
        ("minute-does", words::counts),
    ] {
        let widths = all.map(|ms| {
            let mut clock = None;
            ui!(retain doc, body => <div style="display:flex"><div class={place}><b><span ref={&mut clock} class="digits clock" class:long={ms >= MINUTE}></span></b></div></div>);
            let clock = clock.unwrap();
            doc.set_text(clock, &says(ms));
            doc.rect(clock).raw().w
        });
        let first = all.iter().filter(|it| **it < MINUTE).count();
        let once = matches!(place, "talk-since" | "minute-does");
        for part in if once { vec![&widths[..first], &widths[first..]] } else { vec![&widths[..]] } {
            assert!(part.iter().all(|it| *it == part[0]), "{place}: {widths:?}");
        }
        assert_eq!(once, widths[0] < widths[first], "{place}: {widths:?}");
    }
}

/// A talk at work, whose turn began so long ago.
fn at_work(ago: Ms) -> Screen {
    let mut s = Screen::new();
    s.say("wait");
    s.until("it is at work", |s| !s.all(".talk-since .clock").is_empty());
    s.over_nothing();
    s.run(1_200.0);
    let began = s.window.ui.state::<super::Since>(s.one(".talk-since .clock")).unwrap().at;
    goes_on(&mut s, began + ago, 1_100.0);
    s
}

/// From this time of the wall on, as long there as in the pictures.
fn goes_on(s: &mut Screen, wall: Ms, long: f64) {
    let from = s.now;
    while s.now - from < long {
        WALL.set(Some(wall + (s.now + 16.0 - from) as Ms));
        s.frame();
    }
}

/// Once in a turn the words over the box make room, in the way of the cards over the foot.
#[test]
fn the_words_of_a_talk_make_room_for_its_time_once() {
    for still in [false, true] {
        let mut s = at_work(57_000);
        s.window.ui.reduced_motion = still;
        s.run(32.0);
        let wall = crate::nova::now();
        let from = s.now;
        let mut way = vec![];
        while s.now - from < 4_000.0 {
            WALL.set(Some(wall + (s.now + 8.0 - from) as Ms));
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            let words = s.one(".talk-says");
            way.push(s.rect(words)[0]);
        }
        WALL.set(None);
        let steps: Vec<f32> = way.windows(2).map(|it| it[1] - it[0]).filter(|it| *it != 0.0).collect();
        let whole: f32 = steps.iter().sum();
        assert!(whole > 30.0 && steps.iter().all(|it| *it > 0.0), "only to the side: {steps:?}");
        if still {
            assert_eq!(steps.len(), 1, "with less motion it is there at once: {steps:?}");
        } else {
            assert!(steps.len() > 8 && steps.iter().all(|it| *it < whole * 0.3), "it slides: {steps:?}");
        }
        assert_eq!(s.says(".talk-since .clock").split(' ').next(), Some("1"));
    }
}

/// The line over the box at 5 s and at a minute and 5 s, in both looks. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures"]
fn pictures_of_the_time_over_the_box() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for look in ["night", "ultra"] {
        for ago in [5, 65] {
            let mut s = at_work(ago * 1_000);
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(900.0, 420.0, 2.0);
            goes_on(&mut s, crate::nova::now(), 400.0);
            s.picture(&folder.join(format!("{look}-{ago}.png")));
            WALL.set(None);
        }
    }
}

/// Twelve seconds of the list at 60 a second, as it is seen, over a minute that gets full.
/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact clock::tests::film_of_ten_that_work`
#[test]
#[ignore = "pictures"]
fn film_of_ten_that_work() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = ten_that_work();
    s.window.ui.set_viewport(1200.0, 640.0, 2.0);
    s.over_nothing();
    s.run(700.0);
    let (wall, from) = (crate::nova::now(), s.now);
    for n in 0..720 {
        let at = f64::from(n) * 1000.0 / 60.0;
        WALL.set(Some(wall + at as Ms));
        s.pictures.invalidate();
        s.frame_at(from + at);
        s.picture(&folder.join(format!("{n:04}.png")));
    }
    WALL.set(None);
}

/// What makes words of how long ago something was, outside of the words that a clock is given: it is right once, and then it
/// stands there and is wrong.
fn written(text: &str) -> Vec<String> {
    const SAYS: [&str; 10] =
        ["between", "ago", "passed", "said", "last_seen", "silent", "aged", "limit", "quiet", "runs_for"];
    let text = text.split("#[cfg(test)]\nmod tests {").next().unwrap_or_default();
    let mut found = vec![];
    for line in text.lines().filter(|it| !it.trim_start().starts_with("//")) {
        for name in SAYS {
            for (at, called) in line.match_indices(&format!("{name}(")) {
                let before = &line[..at];
                let of = before.ends_with("words::") || name == "ago" && before.ends_with(|c| " ({!&,".contains(c));
                // A clock says how long it is, and calls that `ms`.
                let given = line[at + called.len()..].starts_with("ms");
                if of && !given && !before.ends_with("fn ") {
                    found.push(line.trim().to_owned());
                }
            }
        }
        if line.contains(" ago\"") || line.contains(" ago{") {
            found.push(line.trim().to_owned());
        }
    }
    found
}

#[test]
fn nothing_writes_how_long_ago_as_words_that_stay() {
    let planted = [
        "(_, Some(at)) => words::between(at - d.now()),",
        r#"<span class="mail-since">{ago(it.at, nova.desk.now())}</span>"#,
        "let when = words::passed(now() - it.at);",
        "card.from += &format!(\", {}\", words::said(self.now - made));",
        r#"format!("{} ago", words::minutes(long))"#,
    ];
    for it in planted {
        assert_eq!(written(it).len(), 1, "{it}");
    }
    assert!(written("clock::tells(doc, at, then, move |ms| words::ago(ms));\nclock::ago(doc, at, it.at)").is_empty());
    let window = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left =
        vec![window.clone(), window.join("../../crates/nova-desk/src"), window.join("../../crates/nova-road/src")];
    let (mut read, mut found) = (0, vec![]);
    while let Some(it) = left.pop() {
        left.extend(it.read_dir().into_iter().flatten().map(|it| it.unwrap().path()));
        let name = it.to_string_lossy().replace('\\', "/");
        // The words themselves. Then a chart says how long before its last point one is, and what is known has a word of its
        // own for the day, which it is given by a clock.
        let own = ["nova-desk/src/words.rs", "src/foot/mod.rs", "src/control/memory.rs", "src/scene.rs"];
        if !name.ends_with(".rs") || name.contains("tests") || own.iter().any(|it| name.ends_with(it)) {
            continue;
        }
        found.extend(written(&std::fs::read_to_string(&it).unwrap()).into_iter().map(|it| format!("{name}: {it}")));
        read += 1;
    }
    assert!(found.is_empty(), "`clock` says that and goes on: {found:#?}");
    assert!(read > 200, "{read}");
}

/// It says the day by its name, and at midnight that is another one: also for half past.
#[test]
fn when_a_routine_comes_is_called_anew_at_midnight() {
    let mut s = Screen::new();
    // Friday, 15 January 2027, eight o'clock.
    let wall = 1_800_000_000_000;
    WALL.set(Some(wall));
    let doc = &mut s.window.ui;
    let (body, all) = (doc.body(), doc.create(Tag::Div));
    doc.append(body, all);
    let comes = Some((wall + 49 * HOUR + HOUR / 2, 0));
    crate::control::row::comes(doc, all, comes);
    crate::control::row::names(doc, &[all], "Post".into(), comes);
    for (gone, says) in [
        (0, "Sunday at 9:30"),
        (16 * HOUR - 1_000, "Sunday at 9:30"),
        (16 * HOUR + 1_000, "Tomorrow at 9:30"),
        (40 * HOUR + 1_000, "Today at 9:30"),
    ] {
        WALL.set(Some(wall + gone));
        s.frame();
        assert_eq!(s.window.ui.text_content(all), says);
        let heard = s.window.ui.attr(all, "aria-label").and_then(|it| it.text()).unwrap_or_default();
        assert_eq!(heard, format!("Post, {says}"));
    }
    WALL.set(None);
}

/// One that is gone is forgotten with the next that changes.
#[test]
fn a_row_that_went_wakes_nobody() {
    let mut s = Screen::new();
    let wall = 1_800_000_000_000;
    WALL.set(Some(wall));
    let doc = &mut s.window.ui;
    let root = doc.root();
    doc.take_state::<Passes>(root);
    let all = many(doc, wall, [30_000, 40_000].into_iter());
    turn(doc);
    assert_eq!(doc.state::<Passes>(root).unwrap().all.len(), 2);
    all.iter().for_each(|it| doc.remove(it.0));
    assert!(doc.state::<Was>(all[0].0).is_none());
    WALL.set(Some(wall + MINUTE));
    turn(doc);
    assert!(doc.state::<Passes>(root).is_none());
    WALL.set(None);
}
