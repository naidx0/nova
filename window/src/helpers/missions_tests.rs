//! 185: who helps, by the message that sent them: one table for each, with the computers to choose from over it. What is over is one
//! line. Over the box stand signs, and the model of each is under the pointer.

use nova_desk::{Ground, HERE, View};
use nova_model::{BatchId, Down, Host, HostId, Mark, Pick, Ran, Row, StartedBy, Thing, ThingId, Work};
use stencil_ui::{NodeId, PointerButton};

use crate::looks_tests::wears;
use crate::nova::now;
use crate::talk::crew;
use crate::talk::tests::job;
use crate::tests::Screen;

const OPUS: (&str, &str, &str) = ("claude", "claude-opus-5-6", "Opus 5.6");
const SOL: (&str, &str, &str) = ("codex", "gpt-6.2-sol", "GPT-6.2 Sol");
const GROK: (&str, &str, &str) = ("grok", "grok-5", "Grok 5");

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Asks,
    Works,
    Waits,
    Fails,
    Stops,
    Done,
}
use Is::*;

/// What it is called, with which model, whether on the other computer, how it stands, its line and for how many minutes.
type One = (&'static str, (&'static str, &'static str, &'static str), bool, Is, &'static str, i64);

/// The mission that goes on.
const MARKET: [One; 8] = [
    ("Prices", OPUS, false, Asks, "Change the shop too?", 12),
    ("Receipts", OPUS, false, Works, "Editing receipt.css", 12),
    ("Till", SOL, true, Works, "Running 34 tests", 12),
    ("Cards", GROK, true, Works, "Paying with the network off", 10),
    ("Photos", SOL, false, Works, "Cutting 12 photos", 6),
    ("Labels", GROK, true, Fails, "No room left on the disk", 3),
    ("On the phone", OPUS, false, Waits, "Waiting for free memory", 12),
    ("Speed", SOL, true, Done, "It opens in 0.4 s", 4),
];
const CENT: [One; 4] = [
    ("Rounding", OPUS, false, Done, "The receipt rounded every line", 5),
    ("Sums", SOL, false, Done, "Both use the same sum now", 7),
    ("Old receipts", GROK, true, Done, "Nine were one cent off", 6),
    ("Tests", OPUS, true, Done, "All 34 pass", 3),
];
const LETTER: [One; 4] = [
    ("German", OPUS, false, Done, "The letter is in the folder", 8),
    ("French", OPUS, false, Done, "The letter is in the folder", 9),
    ("Addresses", OPUS, false, Stops, nova_model::STOPPED, 2),
    ("Stamps", OPUS, false, Done, "40 are enough", 1),
];
const NAMES: [&str; 3] =
    ["Make the checkout ready for the market", "Why is the receipt one cent off?", "Write the spring letter in German"];

fn host(other: bool) -> Host {
    let (name, system) = if other { ("DESKTOP-AB12CD3", "windows") } else { ("MacBook Pro", "macos") };
    let id = HostId(uuid::Uuid::from_u128(70 + u128::from(other)));
    Host { id, name: name.into(), system: system.into(), laptop: !other, made: None, version: String::new() }
}

fn stands(it: &mut Thing, (name, (agent, model, _), other, is, line, long): One, began: i64) {
    let pick = Pick { agent: agent.into(), model: Some(model.into()), effort: None };
    (it.name, it.line, it.answers) = (name.into(), line.into(), Some(pick.clone()));
    // Who was asked to do it is who does it.
    (it.kind, it.at_it) = (nova_model::Kind::Thread { pick: Some(pick.clone()) }, None);
    (it.made, it.touched) = (began, began + long * 60_000);
    let (folder, at) = ("/work/shop".into(), began);
    it.ran = vec![Ran { at, host: host(other), pick, model: None, folder, lies: None, rights: None, account: None }];
    if matches!(is, Fails | Stops | Done) {
        it.times.last = vec![nova_model::times::Stretch { from: began, until: Some(it.touched), waits: false }];
    }
    it.waits = is == Waits;
    it.lacks = (is == Waits).then_some(nova_model::Lacks::Memory);
    it.mark = match is {
        Asks => Mark::Asks,
        Works | Waits => Mark::Working { work: Work::Write },
        Fails => Mark::Stopped,
        Stops | Done => Mark::Seen,
    };
}

/// Each of them began so many minutes ago, by a message with that name. Who helps in which is given back in the same order.
fn sent(s: &mut Screen, all: &[(&str, &[One], i64)]) -> (ThingId, Vec<Vec<ThingId>>) {
    let (of, mut who) = job(s, all.iter().map(|it| it.1.len()).sum(), 0);
    let (mut rows, mut each) = (vec![], vec![]);
    for (name, its, ago) in all {
        let ids: Vec<_> = who.drain(..its.len()).collect();
        let (batch, made) = (BatchId::of(of, uuid::Uuid::new_v4()), now() - ago * 60_000);
        let by = Some(StartedBy::Said { item: nova_model::ItemId::new(), n: 1, line: (*name).into() });
        rows.push(Row::Batch(nova_model::Batch { id: batch, rev: 700, of, by, made, away: vec![], settled: vec![] }));
        for (n, (id, one)) in ids.iter().zip(*its).enumerate() {
            let mut it = s.window.nova.desk.thing(*id).unwrap().clone();
            // Who still works began as long ago as it is at it.
            let began = if *ago < 60 { now() - one.5 * 60_000 } else { made } + n as i64;
            stands(&mut it, *one, began);
            (it.rev, it.batch) = (700, Some(batch));
            rows.push(Row::Thing(it));
        }
        each.push(ids);
    }
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 700, rows, anew: false }));
    s.run(300.0);
    (of, each)
}

/// The pointer leaves the list: that is as wide as the window in a narrow one, and the order holds under it.
fn leaves(s: &mut Screen) {
    s.does(stencil_ui::InputEvent::PointerMove {
        x: 2.0,
        y: 2.0,
        pointer: Default::default(),
        mods: Default::default(),
    });
    s.frame();
}

/// The three of the drawing that the owner chose, with their list beside the talk.
fn three(s: &mut Screen, wide: f32) -> (ThingId, Vec<Vec<ThingId>>) {
    s.window.ui.set_viewport(wide, 900.0, 1.0);
    let it = sent(s, &[(NAMES[0], &MARKET, 12), (NAMES[1], &CENT, 400), (NAMES[2], &LETTER, 1_700)]);
    super::sees(&mut s.window.nova, it.0);
    s.run(500.0);
    leaves(s);
    s.run(300.0);
    it
}

fn change(s: &mut Screen, id: ThingId, rev: u64, does: impl FnOnce(&mut Thing)) {
    let mut it = s.window.nova.desk.thing(id).unwrap().clone();
    it.rev = rev;
    does(&mut it);
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows: vec![Row::Thing(it)], anew: false }));
    s.run(300.0);
}

fn attr(s: &Screen, it: NodeId, name: &str) -> String {
    s.window.ui.attr(it, name).and_then(|it| it.text().map(|it| it.into_owned())).unwrap_or_default()
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".helpers-name")
}

fn open(s: &Screen) -> Vec<String> {
    s.all(".helpers-mission").into_iter().map(|it| attr(s, s.part(it, ".helpers-of"), "aria-expanded")).collect()
}

fn presses(s: &mut Screen, what: &str, n: usize) {
    let all = s.all(what);
    let it = *all.get(n).unwrap_or_else(|| panic!("{} of {what}", all.len()));
    s.press_with(it, PointerButton::Primary);
    leaves(s);
    s.run(400.0);
}

/// All and each computer with its number stand over the table, and a press shows who runs there.
#[test]
fn a_press_on_a_computer_shows_who_runs_there() {
    for wide in [1440.0, 480.0] {
        let mut s = Screen::new();
        three(&mut s, wide);
        let all = ["Prices", "Labels", "Receipts", "Till", "Cards", "On the phone", "Photos", "Speed"];
        assert_eq!(names(&s).len(), 8, "{:?}", names(&s));
        assert!(all.iter().all(|it| names(&s).contains(&(*it).to_owned())), "{:?}", names(&s));
        assert_eq!(s.each(".helpers-only"), ["All8", "MacBook4", "Desktop4"]);
        assert_eq!(s.each(".helpers-cols > span"), ["Helper", "Computer", "Model", "Now", "Time"]);
        presses(&mut s, ".helpers-only", 2);
        assert_eq!(names(&s), ["Labels", "Till", "Cards", "Speed"]);
        let on: Vec<_> = s.all(".helpers-only").into_iter().map(|it| attr(&s, it, "aria-pressed")).collect();
        assert_eq!(on, ["false", "false", "true"]);
        assert_eq!(s.each(".helpers-only"), ["All8", "MacBook4", "Desktop4"], "the numbers stay");
        presses(&mut s, ".helpers-only", 1);
        assert_eq!(names(&s), ["Prices", "Receipts", "On the phone", "Photos"]);
        presses(&mut s, ".helpers-only", 0);
        assert_eq!(names(&s).len(), 8);
    }
}

/// One presses "Stop all" for those that one sees.
#[test]
fn stop_all_is_for_the_computer_that_was_chosen() {
    let mut s = Screen::new();
    three(&mut s, 1440.0);
    assert_eq!(s.each(".helpers-stop"), ["Stop all"]);
    presses(&mut s, ".helpers-only", 2);
    assert_eq!(s.each(".helpers-stop"), ["Stop all on Desktop"]);
}

/// What it does now has its own column; its model stands beside the computer.
#[test]
fn a_line_says_what_goes_on_now_and_not_with_which_model() {
    let mut s = Screen::new();
    let (_, who) = three(&mut s, 1440.0);
    for (id, one) in who[0].iter().zip(MARKET) {
        let line = s.one(&format!("[id=\"{}\"]", super::line_id(*id)));
        let says = s.window.ui.text_content(s.part(line, ".helpers-word"));
        assert_eq!(says, one.4, "{}", one.0);
        let whole = s.window.ui.text_content(line);
        assert!(whole.contains(one.1.2), "{whole}");
    }
}

/// What goes on is open. What was over before is one line each, also when there are many of them, and a press opens one.
#[test]
fn what_is_over_is_one_line_until_one_opens_it() {
    let mut s = Screen::new();
    let (_, who) = three(&mut s, 1440.0);
    assert_eq!(s.each(".helpers-of-name"), NAMES);
    assert_eq!(open(&s), ["true", "false", "false"]);
    let missions = s.all(".helpers-mission");
    for it in &missions[1..] {
        assert!(s.rect(*it)[3] <= 48.0, "one line: {:?}", s.rect(*it));
        assert_eq!(s.window.ui.query_all_in(*it, ".pile-one").unwrap().len(), 2, "two, and the number of the others");
        assert!(s.window.ui.text_content(*it).contains("+2"), "{}", s.window.ui.text_content(*it));
    }
    let day = &s.each(".helpers-when")[2];
    assert!(!day.is_empty() && !day.contains(':'), "the day on which it ended: {day:?}");
    presses(&mut s, ".helpers-of", 1);
    assert_eq!((open(&s), names(&s).len()), (["true", "true", "false"].map(String::from).into(), 12));
    presses(&mut s, ".helpers-of", 1);
    presses(&mut s, ".helpers-of", 0);
    assert_eq!((open(&s), names(&s).len()), (["false", "false", "false"].map(String::from).into(), 0));
    // Somebody of an older one is told something: it goes on, so it stands open and before those that are over.
    change(&mut s, who[2][0], 800, |it| it.mark = Mark::Working { work: Work::Think });
    assert_eq!(s.each(".helpers-of-name"), [NAMES[0], NAMES[2], NAMES[1]]);
    assert_eq!(open(&s), ["false", "true", "false"]);
}

#[test]
fn a_hundred_that_are_over_are_as_many_lines_as_there_were_messages() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let old: Vec<_> = (1..=26).map(|n| (format!("Message {n}"), 400 + n * 60)).collect();
    let mut all: Vec<(&str, &[One], i64)> = vec![(NAMES[0], &MARKET, 12)];
    all.extend(old.iter().map(|(name, ago)| (&**name, &CENT[..], *ago)));
    let (of, _) = sent(&mut s, &all);
    super::sees(&mut s.window.nova, of);
    s.run(500.0);
    assert_eq!((s.all(".helpers-mission").len(), s.all(".helpers-line").len()), (27, 8));
}

/// The last one at work ends while the pointer is in the list. Nothing closes or changes places under it.
#[test]
fn nothing_closes_under_the_pointer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (of, who) = sent(&mut s, &[(NAMES[1], &CENT, 30), (NAMES[0], &MARKET[1..3], 100)]);
    super::sees(&mut s.window.nova, of);
    s.run(500.0);
    assert_eq!(open(&s), ["true", "false"], "what goes on is open");
    s.over(s.all(".helpers-line")[0]);
    s.run(300.0);
    for (n, id) in who[1].iter().enumerate() {
        change(&mut s, *id, 800 + n as u64, |it| (it.mark, it.line) = (Mark::Seen, "Fine.".into()));
    }
    assert_eq!((s.each(".helpers-of-name"), open(&s)[0].as_str()), (vec![NAMES[0].into(), NAMES[1].into()], "true"));
    leaves(&mut s);
    s.run(400.0);
    assert_eq!(
        (s.each(".helpers-of-name"), open(&s)),
        (vec![NAMES[1].into(), NAMES[0].into()], vec!["true".into(), "false".into()])
    );
}

/// Wherever the pointer rests on one, on its sign or on its line, it says the model.
#[test]
fn the_model_of_each_is_under_the_pointer_in_every_list() {
    let mut s = Screen::new();
    let (of, who) = three(&mut s, 1440.0);
    let named = |s: &Screen, it: NodeId, one: &One, place: &str| {
        let says = attr(s, it, "title");
        assert!(says.contains(one.0) && says.contains(one.1.2), "{place}: {says:?} of {}", one.0);
    };
    for (id, one) in who[0].iter().zip(&MARKET) {
        let line = s.one(&format!("[id=\"{}\"]", super::line_id(*id)));
        named(&s, line, one, "its line");
        named(&s, s.part(line, ".who"), one, "its sign");
    }
    let of_one = |says: &str| {
        let all = MARKET.iter().chain(&CENT).chain(&LETTER);
        all.clone().any(|it| says.contains(it.0) && says.contains(it.1.2))
    };
    for place in [".helpers-mission .pile-one", ".box-above .pile-one"] {
        let all: Vec<_> = s.all(place).into_iter().map(|it| attr(&s, it, "title")).collect();
        assert!(!all.is_empty() && all.iter().all(|it| of_one(it)), "{place}: {all:?}");
    }
    s.window.nova.act_then_type(|d| d.shut_tool(View::Helpers(of)));
    s.run(300.0);
    s.watch();
    for place in [".crew-glass .helper", ".crew-glass .helper .who", ".crew-glass .comb-one"] {
        let all: Vec<_> = s.all(place).into_iter().map(|it| attr(&s, it, "title")).collect();
        let field = place.contains("comb");
        assert!((field || !all.is_empty()) && all.iter().all(|it| of_one(it)), "{place}: {all:?}");
    }
}

/// One whose model nobody has said yet has the name of its program there.
#[test]
fn who_has_said_no_model_yet_has_its_program_under_the_pointer() {
    let mut s = Screen::new();
    let (_, who) = three(&mut s, 1440.0);
    change(&mut s, who[0][1], 800, |it| {
        it.answers = Some(Pick { agent: "claude".into(), model: None, effort: None });
        it.ran.iter_mut().for_each(|it| it.pick.model = None);
        it.kind = nova_model::Kind::Thread { pick: None };
    });
    let line = s.one(&format!("[id=\"{}\"]", super::line_id(who[0][1])));
    for it in [line, s.part(line, ".who")] {
        assert!(attr(&s, it, "title").contains("Claude Code"), "{:?}", attr(&s, it, "title"));
    }
}

/// "That should never be there": over the box and in the line of who helps stand signs, and no model in words. Whoever opens it has
/// the names.
#[test]
fn no_model_stands_in_words_over_the_box() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    // All of one model, which began just now.
    let all =
        [("Till", SOL, false, Works, "Running 34 tests", 0), ("Photos", SOL, false, Works, "Cutting 12 photos", 0)];
    let (of, _) = sent(&mut s, &[(NAMES[0], &all, 0)]);
    for closed in [".box-above", ".job-head"] {
        let says = s.says(closed);
        assert!(!says.contains("Sol") && !says.contains("GPT"), "{closed}: {says:?}");
    }
    for place in [".box-above .pile-one", ".left .pile-one"] {
        let all: Vec<_> = s.all(place).into_iter().map(|it| attr(&s, it, "title")).collect();
        assert!(all.len() == 2 && all.iter().all(|it| it.contains("GPT-6.2 Sol")), "{place}: {all:?}");
    }
    // The same at every later moment.
    s.run(6_000.0);
    assert!(!s.says(".box-above").contains("Sol"), "{:?}", s.says(".box-above"));
    s.press(&format!("[id=\"{}\"]", crew::switch(of)));
    s.run(400.0);
    assert!(s.says(".crew-glass").contains("GPT-6.2 Sol"), "{:?}", s.says(".crew-glass"));
}

/// How far the letters go, without the air that they fade in.
fn letters(s: &mut Screen, it: NodeId) -> [f32; 2] {
    let text = std::iter::successors(Some(it), |it| s.window.ui.children(*it).first().copied()).last().unwrap();
    let ui = &s.window.ui;
    let [from, to] = [0, ui.text_content(text).len()].map(|at| stencil_ui::TextPos::new(ui, text, at));
    let all = ui.text_rects(from, to);
    let [x, _, w, _] = s.seen(it);
    let begins = all.iter().map(|it| it.x).fold(f32::MAX, f32::min);
    [begins, all.iter().map(|it| it.x + it.w).fold(0.0, f32::max).min(x + w)]
}

/// In every look and both widths each sign, with its small one at the lower right, stands clear of all words, and so does each
/// column of the next.
#[test]
fn no_word_lies_over_a_sign_in_any_look() {
    for wide in [1440.0, 480.0] {
        let mut s = Screen::new();
        three(&mut s, wide);
        for look in Ground::ALL {
            wears(&mut s, look);
            let at = format!("{wide} {}", look.key());
            for line in s.all(".helpers-line") {
                let who = s.part(line, ".who");
                let [x, y, w, h] = s.rect(who);
                let small = s.window.ui.query_all_in(who, ".who-mark").unwrap();
                assert_eq!(small.len(), 1, "{at}: each has one small sign");
                let [sx, sy, sw, sh] = s.rect(small[0]);
                assert!(sx + sw / 2.0 > x + w / 2.0 && sy + sh / 2.0 > y + h / 2.0, "{at}: at the lower right");
                assert!(sw >= 8.0, "{at}: one can tell what it is: {sw}");
                let name = s.part(line, ".helpers-name");
                let (name, end) = (letters(&mut s, name), s.rect(line));
                let on = s.part(line, ".helpers-on");
                let (on, word) = (s.rect(on), s.part(line, ".helpers-word"));
                let (word, time) = (letters(&mut s, word), s.part(line, ".helper-time"));
                let time = letters(&mut s, time);
                let says = s.window.ui.text_content(line);
                assert!(sx.max(x + w - sw) + sw + 2.0 <= name[0], "{at} {says}: the sign, then the name {name:?}");
                assert!(name[1] <= on[0], "{at} {says}: the name {name:?}, then the computer {on:?}");
                assert!(on[2] >= 14.0, "{at}: the computer sign keeps its room");
                let below = s.rect(s.part(line, ".helpers-word"));
                assert!(
                    on[0] + on[2] <= word[0] || below[1] >= on[1] + on[3],
                    "{at} {says}: computer and Now stay separate: {on:?}, {below:?}"
                );
                assert!(word[1] <= time[0] && time[1] <= end[0] + end[2], "{at} {says}: {word:?}, then {time:?}");
                let pane_wide = s.rect(s.window.ui.closest(line, ".inside").unwrap())[2];
                let want_high = if pane_wide <= 640.0 { 52.0 } else { 38.0 };
                assert_eq!(end[3], want_high, "{at}: all are as high");
            }
            for pile in s.all(".helpers-of .pile") {
                let head = s.window.ui.closest(pile, ".helpers-of").unwrap();
                let (name, at_end) = (s.part(head, ".helpers-of-name"), s.part(head, ".helpers-when"));
                let (name, [x, _, w, _], when) = (letters(&mut s, name), s.rect(pile), letters(&mut s, at_end));
                assert!(name[1] <= x && x + w + 2.0 <= when[0], "{at}: {name:?}, {x} {w}, {when:?}");
            }
        }
    }
}

/// What one message sent lies within its own ground, and the next one begins below it, also while two are open.
#[test]
fn no_mission_lies_over_another() {
    for wide in [1440.0, 480.0] {
        let mut s = Screen::new();
        three(&mut s, wide);
        for opens in [false, true] {
            if opens {
                presses(&mut s, ".helpers-of", 1);
            }
            let ends: Vec<_> =
                s.all(".helpers-of .pile-more").into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect();
            assert!(
                ends.iter().all(|it| (it - ends[0]).abs() < 0.5),
                "{wide}: the numbers stand below each other: {ends:?}"
            );
            let mut from = 0.0;
            for it in s.all(".helpers-mission") {
                let [_, y, _, h] = s.rect(it);
                assert!(y >= from, "{wide} {opens}: begins at {y}, and the one before ends at {from}");
                from = y + h;
                for inner in
                    s.window.ui.query_all_in(it, ".helpers-of, .helpers-pills, .helpers-line, .helpers-stop").unwrap()
                {
                    let [_, top, _, high] = s.rect(inner);
                    assert!(
                        high == 0.0 || (top >= y && top + high <= from),
                        "{wide} {opens}: {top} {high} in {y} {from}"
                    );
                }
            }
        }
        // The button begins below the names, and the number stands clear of the last small sign.
        let (stop, name) = (s.one(".helpers-stop"), s.all(".helpers-name")[0]);
        let (stop, name) = (letters(&mut s, stop), letters(&mut s, name));
        assert!((stop[0] - name[0]).abs() <= 1.0, "{wide}: {stop:?} below {name:?}");
        for more in s.all(".helpers-of .pile-more") {
            let pile = s.window.ui.closest(more, ".together").unwrap();
            let ends = s.window.ui.query_all_in(pile, ".who-mark").unwrap().into_iter().map(|it| s.rect(it));
            let ends = ends.map(|it| it[0] + it[2]).fold(0.0, f32::max);
            assert!(ends + 3.0 <= s.rect(more)[0], "{wide}: {ends}, then {:?}", s.rect(more));
        }
    }
}

/// `NOVA_PICTURES=<folder>`: the three missions in every look, wide and narrow, and what one sees over the box. The same rows in
/// every version, so that one lies beside the other.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_missions() {
    const SIZES: [(f32, f32); 2] = [(1440.0, 900.0), (480.0, 800.0)];
    let mut s = Screen::new();
    let (of, who) = three(&mut s, 1440.0);
    for look in Ground::ALL {
        wears(&mut s, look);
        for (wide, high) in SIZES {
            s.still_at(&format!("list-{}-{wide}", look.key()), wide, high);
        }
    }
    wears(&mut s, Ground::Dusk);
    let mut tips = stencil_kit::TooltipLayer::default();
    for (wide, high) in SIZES {
        s.still_at(&format!("list-dusk-{wide}"), wide, high);
        if !s.all(".helpers-only").is_empty() {
            presses(&mut s, ".helpers-only", 2);
            s.still(&format!("desktop-alone-{wide}"));
            presses(&mut s, ".helpers-only", 0);
            presses(&mut s, ".helpers-of", 1);
            s.still(&format!("older-open-{wide}"));
            presses(&mut s, ".helpers-of", 1);
        }
        s.over(s.part(s.all(".helpers-line")[1], ".who"));
        s.run(1_500.0);
        tips.sync(&mut s.window.ui);
        s.still(&format!("under-the-pointer-{wide}"));
        leaves(&mut s);
        tips.sync(&mut s.window.ui);
        s.run(600.0);
    }
    s.window.nova.act_then_type(|d| d.shut_tool(View::Helpers(of)));
    for (wide, high) in SIZES {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        for look in [Ground::Dusk, Ground::Night, Ground::Ultra] {
            wears(&mut s, look);
            s.still(&format!("over-the-box-{}-{wide}", look.key()));
            s.watch();
            leaves(&mut s);
            s.run(300.0);
            s.still(&format!("over-the-box-open-{}-{wide}", look.key()));
            s.press(&format!("[id=\"{}\"]", crew::switch(of)));
            leaves(&mut s);
            s.run(400.0);
        }
    }
    // The other computer goes away.
    wears(&mut s, Ground::Dusk);
    for (n, (id, one)) in who[0].iter().zip(MARKET).enumerate().filter(|it| it.1.1.2) {
        let on = nova_model::afar::On { host: host(true), nick: None, away: Some(now() - 300_000), lost: false };
        change(&mut s, *id, 900 + n as u64, |it| it.on = Some(Box::new(on)));
        assert_eq!(s.window.nova.desk.thing(*id).unwrap().name, one.0);
    }
    super::sees(&mut s.window.nova, of);
    s.run(500.0);
    for (wide, high) in SIZES {
        s.still_at(&format!("desktop-away-{wide}"), wide, high);
    }
}

/// `NOVA_PICTURES=<folder>`: two that began just now, both with the model that the owner saw in words over the box.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_two_that_began_just_now() {
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, high, 2.0);
        wears(&mut s, Ground::Dusk);
        let all =
            [("Till", SOL, false, Works, "Running 34 tests", 0), ("Photos", SOL, false, Works, "Cutting 12 photos", 0)];
        sent(&mut s, &[(NAMES[0], &all, 0)]);
        s.still(&format!("began-just-now-{wide}"));
    }
}

/// The owner keeps the model beside Helper and Computer, including in a narrow pane.
#[test]
fn polish_model_has_a_visible_column() {
    for wide in [1440.0, 480.0] {
        let mut s = Screen::new();
        let (_, who) = three(&mut s, wide);
        assert_eq!(s.each(".helpers-cols > span"), ["Helper", "Computer", "Model", "Now", "Time"]);
        for (id, one) in who[0].iter().zip(MARKET) {
            let row = s.one(&format!("[id=\"{}\"]", super::line_id(*id)));
            let model = s.part(row, ".helpers-model");
            assert_eq!(s.window.ui.text_content(model), one.1.2);
            let [x, _, w, _] = s.rect(model);
            let computer = s.rect(s.part(row, ".helpers-on"));
            let next = s.rect(s.part(row, ".helpers-word"));
            assert!(
                w >= 40.0 && x >= computer[0] + computer[2] && (x + w <= next[0] || s.rect(model)[1] < next[1]),
                "visible model between computer and now: {wide}"
            );
        }
    }
}

/// The number is the age of completion, never the duration of the work.
#[test]
fn polish_finished_time_counts_from_the_end() {
    let mut s = Screen::new();
    let (of, who) = sent(&mut s, &[(NAMES[1], &CENT[..1], 400)]);
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    let helper = s.window.nova.desk.helper(who[0][0]).unwrap();
    let end = helper.since + helper.took.unwrap();
    let says = s.says(".helpers-line .helper-time");
    assert_eq!(says, nova_desk::words::passed(now() - end));
    change(&mut s, who[0][0], 800, |it| {
        it.touched = now();
        it.times.last[0].until = Some(it.touched);
    });
    assert_eq!(s.says(".helpers-line .helper-time"), "Done");
}

/// Test the rendered tooltip, including the label's inherited type size.
#[test]
fn polish_hover_words_are_interface_size() {
    let mut s = Screen::new();
    three(&mut s, 1440.0);
    let sign = s.part(s.all(".helpers-line")[1], ".who");
    s.over(sign);
    s.run(1600.0);
    let mut tips = stencil_kit::TooltipLayer::default();
    tips.sync(&mut s.window.ui);
    s.run(100.0);
    assert!(!s.all(".tooltip .tt-lbl").is_empty());
    for label in s.all(".tooltip .tt-lbl") {
        let size = s.window.ui.node(label).style().computed.font_size();
        assert!(size >= 13.5, "readable helper tooltip: {size}");
    }
}

/// Two unpaired Windows desktops have the same fallback nickname, but separate filters and stops.
#[test]
fn polish_same_nickname_keeps_each_hosts_helpers_separate() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (of, who) = sent(&mut s, &[(NAMES[0], &MARKET[1..5], 12)]);
    for (n, id) in who[0].iter().enumerate() {
        change(&mut s, *id, 800 + n as u64, |it| {
            let mut host = host(true);
            host.id = HostId(uuid::Uuid::from_u128(90 + (n / 2) as u128));
            host.name = format!("DESKTOP-{}", n / 2);
            it.ran[0].host = host.clone();
            it.on = Some(Box::new(nova_model::afar::On { host, nick: None, away: None, lost: false }));
        });
    }
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    assert_eq!(s.each(".helpers-only"), ["All4", "DESKTOP-02", "DESKTOP-12"]);
    presses(&mut s, ".helpers-only", 1);
    assert_eq!(names(&s), ["Receipts", "Till"]);
    assert_eq!(s.each(".helpers-stop"), ["Stop all on DESKTOP-0"]);
    // Observe the exact selected targets before the pretend engine acknowledges Stop.
    s.tap(".helpers-stop");
    for id in &who[0][..2] {
        assert!(s.window.nova.desk.stopping(*id));
    }
    for id in &who[0][2..] {
        assert!(!s.window.nova.desk.stopping(*id));
    }
    presses(&mut s, ".helpers-only", 2);
    assert_eq!(names(&s), ["Cards", "Photos"]);
}

fn hover_text(s: &mut Screen, at: NodeId) -> String {
    leaves(s);
    s.over(at);
    s.run(1600.0);
    s.window.ui.input().tooltip().map(|it| it.text.clone()).unwrap_or_default()
}

/// Both the header and its provider signs keep models when all or some helpers finish.
#[test]
fn polish_collapsed_header_models_survive_completion() {
    for done in [0, 1, 2] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        let (_, who) = sent(&mut s, &[(NAMES[0], &MARKET[1..3], 12)]);
        for (n, id) in who[0].iter().take(done).enumerate() {
            change(&mut s, *id, 800 + n as u64, |it| {
                it.mark = Mark::Seen;
                it.times.last = vec![nova_model::times::Stretch { from: it.made, until: Some(now()), waits: false }];
            });
        }
        leaves(&mut s);
        s.run(400.0);
        let head = s.one(".job-head");
        if attr(&s, head, "aria-expanded") == "true" {
            s.press_with(head, PointerButton::Primary);
            s.run(400.0);
        }
        let name = s.part(head, ".job-name");
        let tip = hover_text(&mut s, name);
        assert!(tip.contains(OPUS.2) && tip.contains(SOL.2), "header with {done} done: {tip:?}");
        let signs = s.all(".job-head .pile-one");
        assert!(!signs.is_empty());
        for sign in signs {
            let tip = hover_text(&mut s, sign);
            let agent = attr(&s, s.part(sign, ".who"), "data-agent");
            let (own, other) = if agent == "claude" { (OPUS.2, SOL.2) } else { (SOL.2, OPUS.2) };
            assert!(tip.contains(own) && !tip.contains(other), "provider {agent} with {done} done: {tip:?}");
        }
    }
}

/// Rest on the icon itself, rather than checking its title without pointer hit testing.
#[test]
fn polish_remote_card_computer_has_a_hover_tooltip() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (_, who) = sent(&mut s, &[(NAMES[0], &MARKET[1..3], 12)]);
    change(&mut s, who[0][1], 800, |it| {
        it.on = Some(Box::new(nova_model::afar::On { host: host(true), nick: None, away: None, lost: false }));
    });
    s.watch();
    s.run(500.0);
    let icon = s.one(".crew-glass .helper-on .ico");
    let tip = hover_text(&mut s, icon);
    assert!(tip.contains("DESKTOP-AB12CD3") && tip.contains(SOL.2), "computer and model under pointer: {tip:?}");
}

/// The same hover gestures before and after the polish, including the computer icon's own hit target.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_helper_hover_details() {
    for wide in [1440.0, 480.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        wears(&mut s, Ground::Dusk);
        let (of, who) = sent(&mut s, &[(NAMES[0], &MARKET[1..3], 12)]);
        change(&mut s, who[0][1], 800, |it| {
            it.on = Some(Box::new(nova_model::afar::On { host: host(true), nick: None, away: None, lost: false }));
        });
        leaves(&mut s);
        let head = s.one(".job-head");
        if attr(&s, head, "aria-expanded") == "true" {
            s.press_with(head, PointerButton::Primary);
            s.run(400.0);
        }
        let mut tips = stencil_kit::TooltipLayer::default();
        for (name, at) in [("header", s.part(head, ".job-name")), ("provider", s.all(".job-head .pile-one")[0])] {
            hover_text(&mut s, at);
            tips.sync(&mut s.window.ui);
            s.still(&format!("helper-{name}-hover-{wide}"));
            leaves(&mut s);
            tips.sync(&mut s.window.ui);
        }
        s.watch();
        s.run(400.0);
        let icon = s.one(".crew-glass .helper-on .ico");
        hover_text(&mut s, icon);
        tips.sync(&mut s.window.ui);
        s.still(&format!("helper-computer-hover-{wide}"));
        leaves(&mut s);
        tips.sync(&mut s.window.ui);
        crew::hides(&mut s.window.nova, of);
        for (n, id) in who[0].iter().enumerate() {
            change(&mut s, *id, 900 + n as u64, |it| {
                it.mark = Mark::Seen;
                it.touched = now();
                it.times.last =
                    vec![nova_model::times::Stretch { from: it.made, until: Some(it.touched), waits: false }];
            });
        }
        let head = s.one(".job-head");
        if attr(&s, head, "aria-expanded") == "true" {
            s.press_with(head, PointerButton::Primary);
            s.run(400.0);
        }
        let at = s.part(head, ".job-name");
        hover_text(&mut s, at);
        tips.sync(&mut s.window.ui);
        s.still(&format!("helper-finished-hover-{wide}"));
    }
}

/// A failed or stopped helper has ended, but has not succeeded.
#[test]
fn polish_failed_and_stopped_time_never_says_done() {
    for is in [Fails, Stops] {
        let mut s = Screen::new();
        let all = [("Receipt", SOL, false, is, "Stopped", 1)];
        let (of, who) = sent(&mut s, &[(NAMES[0], &all, 1)]);
        change(&mut s, who[0][0], 800, |it| it.touched = now());
        super::sees(&mut s.window.nova, of);
        s.run(400.0);
        assert_eq!(s.says(".helpers-line .helper-time"), "just now");
    }
}

#[test]
fn polish_a_missing_selected_host_never_broadens_stop_all() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (of, who) = sent(&mut s, &[(NAMES[0], &MARKET[1..4], 12)]);
    for (n, id) in who[0].iter().enumerate() {
        change(&mut s, *id, 800 + n as u64, |it| {
            let mut host = host(true);
            host.id = HostId(uuid::Uuid::from_u128(if n == 0 { 90 } else { 91 }));
            host.name = format!("DESKTOP-{}", if n == 0 { "A" } else { "B" });
            it.ran[0].host = host.clone();
            it.on = Some(Box::new(nova_model::afar::On { host, nick: None, away: None, lost: false }));
        });
    }
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    presses(&mut s, ".helpers-only", 1);
    assert_eq!(names(&s), ["Receipts"]);
    let host = s.window.nova.desk.thing(who[0][1]).unwrap().on.as_ref().unwrap().host.clone();
    change(&mut s, who[0][0], 900, |it| {
        it.ran[0].host = host.clone();
        it.on.as_mut().unwrap().host = host;
    });
    leaves(&mut s);
    s.run(300.0);
    assert!(names(&s).is_empty(), "the selection stays on A");
    assert!(s.all(".helpers-stop").is_empty(), "B is never implicitly selected for Stop all");
    assert!(!s.all(".helpers-only").is_empty(), "All remains an explicit choice");
    presses(&mut s, ".helpers-only", 0);
    assert_eq!(names(&s).len(), 3);
}

#[test]
fn polish_model_column_shows_the_latest_model_not_the_history() {
    let mut s = Screen::new();
    let one = [("Receipt", SOL, false, Works, "Testing", 12)];
    let (of, who) = sent(&mut s, &[(NAMES[0], &one, 12)]);
    change(&mut s, who[0][0], 800, |it| {
        let mut old = it.ran[0].clone();
        old.pick = Pick { agent: OPUS.0.into(), model: Some(OPUS.1.into()), effort: None };
        it.ran.insert(0, old);
    });
    super::sees(&mut s.window.nova, of);
    s.run(400.0);
    assert_eq!(s.each(".helpers-model"), [SOL.2]);
    let title = attr(&s, s.one(".helpers-line"), "title");
    assert!(title.contains(OPUS.2) && title.contains(SOL.2), "history remains in the hover: {title}");
}

#[test]
fn polish_unknown_completion_time_says_nothing() {
    let mut s = Screen::new();
    let helper = nova_desk::Helper { since: now() - 3 * 3_600_000, took: Some(0), ..Default::default() };
    let at = s.window.ui.root();
    let time = crew::time(&mut s.window.ui, at, &helper);
    assert_eq!(s.window.ui.text_content(time), "");
}

#[test]
fn polish_rows_fit_on_both_sides_of_the_narrow_breakpoint() {
    let mut s = Screen::new();
    let (_, who) = three(&mut s, 1440.0);
    for (n, id) in who[0].iter().enumerate() {
        change(&mut s, *id, 900 + n as u64, |it| {
            it.name = "Watches the release".into();
            let mut host = host(true);
            host.id = HostId(uuid::Uuid::from_u128(90 + (n % 2) as u128));
            host.name = format!("DESKTOP-AB12CD{}", n % 2);
            it.ran[0].host = host;
        });
    }
    let pane = s.window.ui.closest(s.one(".helpers"), ".inside").unwrap();
    for wide in [501.0, 510.0, 560.0, 640.0, 641.0] {
        s.window.ui.set_style(pane, &format!("width: {wide}px; right: auto"));
        s.run(400.0);
        assert!((s.rect(pane)[2] - wide).abs() < 0.6, "the test owns the pane width");
        for line in s.all(".helpers-line") {
            let row = s.rect(line);
            let name = s.part(line, ".helpers-name");
            let now = s.rect(s.part(line, ".helpers-word"));
            let time = s.rect(s.part(line, ".helper-time"));
            let want_high = if wide <= 640.0 { 52.0 } else { 38.0 };
            assert!(
                (row[3] - want_high).abs() < 0.6 && now[2] > 60.0 && time[0] + time[2] <= row[0] + row[2] + 0.6,
                "{wide}: row {row:?} (want h={want_high}), Now {now:?}, Time {time:?}"
            );
            assert!(!super::tests::cut(&mut s, name), "{wide}: the name stays whole");
        }
    }
}
