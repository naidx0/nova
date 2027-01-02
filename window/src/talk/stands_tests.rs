//! What one reads stands still while an agent works, whatever comes, opens, folds or is left in the meantime (99, 130, #743).

use nova_desk::View;
use nova_model::{Body, Call, Ended, ItemId, RunId, ThingId, Why};
use stencil_ui::{NodeId, PointerButton};

use super::rows::line_of;
use super::stream_tests::{Told, ran, read, runs, words};
use super::tests::thing;

/// The largest jump in points against each of the four rules, and where that was.
#[derive(Default)]
struct Worst([(f32, String); 4]);

const RULES: [&str; 4] = [
    "who reads the end has it over the box",
    "who reads further up keeps the row they read",
    "who presses a line keeps it under the pointer",
    "who comes back finds it so in the first picture",
];

impl Worst {
    fn saw(&mut self, rule: usize, by: f32, when: &str) {
        if by > self.0[rule].0 {
            self.0[rule] = (by, when.to_owned());
        }
    }
}

fn hears(t: &mut Told, body: Body) {
    t.n += 1;
    let n = t.n;
    t.hears(ItemId::new(), n, body, 0);
    // Each step stands a second before it makes way for the next, so the clock at the wall goes on with what comes.
    crate::nova::WALL.set(Some(crate::nova::now() + 1_000));
}

fn follows(t: &Told) -> bool {
    under(t) < 2.0
}

/// How much of the talk is under what one sees of it.
fn under(t: &Told) -> f32 {
    let scroll = t.s.one(".talk-scroll");
    t.s.window.ui.max_scroll(scroll).y - t.s.window.ui.node(scroll).scroll.y
}

/// The first row that is whole in sight, and how high it stands.
fn reads(t: &mut Told) -> Option<(NodeId, f32)> {
    let ([_, top, ..], dock) = (t.s.rect(t.s.one(".talk-scroll")), t.s.rect(t.s.one(".dock"))[1]);
    let rows: Vec<_> = t.s.all(".talk-row").into_iter().map(|it| (it, t.s.rect(it))).collect();
    let whole = rows.into_iter().filter(|(_, it)| it[3] > 4.0 && it[1] >= top && it[1] + it[3] <= dock);
    whole.min_by(|a, b| a.1[1].total_cmp(&b.1[1])).map(|(node, it)| (node, it[1]))
}

/// How far the end of the last row is under the upper edge of the box. The last step of a part that goes on has the room of the next ones
/// under it (182, #755), and nobody misses what is empty: of that row its end is that of what stands in it, with the air under that.
fn hides(t: &mut Told) -> f32 {
    let ends = |s: &mut crate::tests::Screen, it| s.rect(it)[1] + s.rect(it)[3];
    let end = |s: &mut crate::tests::Screen, row| {
        let (all, whole) = (s.window.ui.children(row).to_vec(), ends(s, row));
        let drawn = all.into_iter().map(|it| ends(s, it)).fold(f32::NEG_INFINITY, f32::max) + 6.0;
        if s.window.ui.has_class(row, "row-live") { whole.min(drawn) } else { whole }
    };
    let end = t.s.all(".talk-row").into_iter().map(|it| end(&mut t.s, it)).fold(f32::NEG_INFINITY, f32::max);
    end - t.s.rect(t.s.one(".dock"))[1]
}

/// What stands there to be pressed: the lines of the work, whole in sight.
fn lines(t: &mut Told) -> Vec<NodeId> {
    let ([_, top, ..], dock) = (t.s.rect(t.s.one(".talk-scroll")), t.s.rect(t.s.one(".dock"))[1]);
    let all = t.s.all(".talk-scroll :is(.told-quiet, .told-does, .told-head, .took, .row-hops .work-line)");
    // Who reads further up has the round button over the last of it, and a press there goes to the end.
    let [x, above, wide, tall] = t.s.rect(t.s.one(".to-end"));
    let over = |[left, y, w, high]: [f32; 4]| {
        let (at, mid) = (left + w / 2.0, y + high / 2.0);
        (x..=x + wide).contains(&at) && (above..=above + tall).contains(&mid)
    };
    all.into_iter()
        .filter(|it| {
            let it = t.s.rect(*it);
            it[1] >= top && it[1] + it[3] <= dock && it[3] > 10.0 && !over(it)
        })
        .collect()
}

/// `DBG="storm 3, step 29, did 3"` says where each row is in the pictures of that step.
pub(super) fn dump(t: &mut Told, when: &str, what: &str) {
    if !std::env::var("DBG").is_ok_and(|it| it == when) {
        return;
    }
    let all = t.s.all(".talk-row");
    let row = |it| {
        let ([_, y, _, high], says) = (t.s.rect(it), t.s.window.ui.text_content(it));
        format!("{y:.0}+{high:.0} {}", says.chars().take(30).collect::<String>())
    };
    let rows: Vec<_> = all.into_iter().map(row).collect();
    let (left, [_, dock, ..]) = (under(t), t.s.rect(t.s.one(".dock")));
    eprintln!("DBG {what}, {left:.0} left, the box at {dock:.0}: {}", rows.join(" | "));
}

/// Presses it and follows it for 40 pictures. Its largest way, and how much of what it opened may be out of sight.
fn presses(t: &mut Told, line: NodeId, worst: &mut Worst, when: &str) {
    let [_, was, _, high] = t.s.rect(line);
    let room = t.s.rect(t.s.one(".dock"))[1] - was - high;
    let row = t.s.window.ui.closest(line, ".talk-row").and_then(|it| line_of(&t.s.window.ui, it));
    let says = t.s.window.ui.text_content(line);
    let mut ways = vec![];
    dump(t, when, "before");
    t.s.press_with(line, PointerButton::Primary);
    for picture in 0..40 {
        dump(t, when, &picture.to_string());
        // Its row can be drawn anew for that, and is the same one all the same. A line with one step alone gives its place to that
        // step, and is the line of another one then.
        let of = thing(&t.s);
        let step = t.s.window.nova.desk.gave_place(of).filter(|it| row.as_ref().is_some_and(|row| row.0 == it.0));
        let id = step.map(|it| it.1).or(row.as_ref().map(|it| it.0));
        let all = t.s.all(".talk-row");
        let same = all.into_iter().find(|it| line_of(&t.s.window.ui, *it).map(|it| it.0) == id);
        // The line in it, as it was the line that was pressed.
        let its = |it| t.s.window.ui.query_all_in(it, "[aria-expanded]").ok().and_then(|it| it.first().copied());
        let now = match step {
            None if t.s.window.ui.is_attached(line) => Some(line),
            None => same,
            Some(_) => same.and_then(its),
        };
        if let Some(now) = now {
            let way = (t.s.rect(now)[1] - was).abs();
            ways.push(t.s.rect(now)[1]);
            // With no line of what it opened in sight it goes up, and no further than for three of them.
            let may = if room < 24.0 { 72.0 - room + 1.0 } else { 0.0 };
            worst.saw(
                2,
                way - may,
                &format!("{when}, picture {picture}: \"{says}\" with {room} under it, from {was}: {ways:?}"),
            );
        }
        t.s.frame();
    }
}

/// "Who presses a line keeps that line under the pointer; what it opens comes below it, however high" (130, #743). A step in the
/// middle of the page says more than the page is high.
#[test]
fn a_line_keeps_its_place_however_high_what_it_opens_is() {
    for many in [4, 40, 400] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        (0..6).for_each(|n| hears(&mut t, words(&format!("Part {n} is right."))));
        let out = (0..many).map(|n| format!("line {n}\n")).collect();
        hears(&mut t, Body::Call(Call { out, ..ran("npm run long", "passed") }));
        hears(&mut t, words(&"It goes on.\n\n".repeat(5)));
        t.s.run(1_000.0);
        let line = *t.s.all(".told-does").last().unwrap();
        for opens in [true, false] {
            let mut worst = Worst::default();
            presses(&mut t, line, &mut worst, &format!("{many} lines, opens: {opens}"));
            assert!(worst.0[2].0 <= 1.0, "{:?}", worst.0[2]);
        }
    }
}

/// A step that one shut waits under the pointer, and goes into the line over it when that leaves. All over it stays where it is then
/// (99, 130, #743): it came down by the height of the step, also under a press on that line.
#[test]
fn a_step_that_one_shut_goes_into_its_line_and_takes_nothing_along() {
    // The pointer only goes, it presses that line, or it goes and presses in the next picture, as a finger does.
    for (goes, presses) in [(true, false), (false, true), (true, true)] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        (0..12).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
        hears(&mut t, Body::Call(read("src/first.ts")));
        hears(&mut t, Body::Call(ran("npm run shop", "9 passed")));
        t.s.run(1_000.0);
        let says = |t: &Told, it| t.s.window.ui.text_content(it);
        let press = |t: &mut Told| {
            let step = t.s.all(".told-does").into_iter().find(|it| says(t, *it).contains("npm run shop"));
            t.s.press_with(step.expect("it stands there"), PointerButton::Primary);
            t.s.run(1_000.0);
        };
        press(&mut t);
        // Three more come while nobody is at this one, and it stays, for it is open.
        t.s.over_nothing();
        ["second", "third", "fourth"].map(|it| hears(&mut t, Body::Call(read(&format!("src/{it}.ts")))));
        t.s.run(1_000.0);
        press(&mut t);
        let line = |t: &Told| t.s.all(".told-quiet")[0];
        let was = t.s.rect(line(&t))[1];
        assert_eq!(says(&t, line(&t)), "Read first.ts", "what one shut waits under the pointer");
        if goes {
            t.s.over_nothing();
        }
        if presses {
            // It has one step alone, which opens in its place. Once the pointer left it has both, and each has its line.
            let (line, mut worst) = (line(&t), Worst::default());
            self::presses(&mut t, line, &mut worst, &format!("goes: {goes}"));
            assert!(worst.0[2].0 <= 1.0, "{:?}", worst.0[2]);
            let what = if goes { ".told-does" } else { ".told-came" };
            assert!(t.s.each(what).join("").contains("first.ts"), "goes: {goes}, {:?}", t.s.each(".talk-row"));
            continue;
        }
        for picture in 0..60 {
            let now = t.s.rect(line(&t))[1];
            assert!((now - was).abs() <= 1.0, "goes: {goes}, presses: {presses}, picture {picture}: {was} -> {now}");
            t.s.frame();
        }
        assert_eq!(says(&t, line(&t)), "Read 1 file, ran 1 command", "and then it is in its line");
    }
}

/// What one opened while it went on one can shut when the turn is over. A press led to the file then, and it stood open for good (182,
/// #755, storm 28).
#[test]
fn a_step_that_one_opened_can_be_shut_when_the_turn_is_over() {
    let mut t = Told::new();
    hears(&mut t, Body::Call(read("src/first.ts")));
    hears(&mut t, Body::Call(read("src/second.ts")));
    t.s.run(1_000.0);
    let last = |t: &Told| *t.s.all(".told-does").last().unwrap();
    let line = last(&t);
    t.s.press_with(line, PointerButton::Primary);
    t.s.run(600.0);
    hears(&mut t, words("All of it works."));
    hears(&mut t, Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
    t.run = Some(RunId::new());
    hears(&mut t, super::film_tests::said("And now the next thing."));
    t.s.run(1_000.0);
    assert!(t.s.says(".told-came").contains("second.ts"), "it stays open: {:?}", t.s.each(".talk-row"));
    let line = last(&t);
    let open = t.s.window.ui.attr(line, "aria-expanded").and_then(|it| it.text().map(|it| it.to_string()));
    assert_eq!(open.as_deref(), Some("true"), "and says so");
    t.s.press_with(line, PointerButton::Primary);
    t.s.run(1_000.0);
    assert!(t.s.all(".told-came").is_empty(), "{:?}", t.s.each(".talk-row"));
}

/// Who shut a step at the end keeps it under the pointer, with a little of the room that its part has under the box. They read the end as
/// before, and each step that comes is in sight (182, #755, storm 68).
#[test]
fn who_shut_a_step_at_the_end_sees_each_one_that_comes() {
    for before in 0..4 {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        (0..12).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
        hears(&mut t, words("Now the shop."));
        (0..=before).for_each(|n| hears(&mut t, Body::Call(read(&format!("src/first-{n}.ts")))));
        t.s.run(1_000.0);
        for _ in 0..2 {
            let line = *t.s.all(".told-does").last().unwrap();
            t.s.press_with(line, PointerButton::Primary);
            t.s.run(1_000.0);
        }
        t.s.over_nothing();
        let mut hidden = vec![];
        for n in 0..8 {
            hears(&mut t, Body::Call(ran(&format!("npm run part-{n}"), "9 passed")));
            t.s.run(1_000.0);
            assert!(t.s.each(".told-does").last().unwrap().contains(&format!("part-{n}")));
            hidden.push(hides(&mut t));
        }
        assert!(hidden.iter().all(|it| *it <= 1.0), "{before} before it: {hidden:?}");
    }
}

/// Who opened a step under a line and shuts that line keeps the line under the pointer (130, #743). The step stays open over it, as a
/// row of its own, and how high that is now the list knows a picture later: the line came down by that much.
#[test]
fn a_line_that_one_shuts_keeps_its_place_under_a_step_that_stays_open() {
    let mut t = Told::new();
    t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
    let ends = |t: &mut Told, next: &str| {
        hears(t, words("All of it works."));
        hears(t, Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
        t.run = Some(RunId::new());
        hears(t, super::film_tests::said(next));
    };
    (0..6).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
    // Under what the person said the first of the steps has more room over it than the others.
    ends(&mut t, "Look at the shop.");
    hears(&mut t, Body::Call(ran("npm run shop", "9 passed")));
    hears(&mut t, Body::Call(read("src/first.ts")));
    hears(&mut t, Body::Call(ran("npm run mill", "29 passed")));
    // The last three have their lines for themselves.
    hears(&mut t, Body::Call(ran("npm run bakery", "19 passed")));
    ["second", "third"].map(|it| hears(&mut t, Body::Call(read(&format!("src/{it}.ts")))));
    t.s.run(1_000.0);
    let find = |t: &mut Told, says: &str| {
        let all = t.s.all(".talk-scroll :is(.told-quiet, .told-does)");
        let found = all.into_iter().find(|it| t.s.window.ui.text_content(*it).contains(says));
        found.unwrap_or_else(|| panic!("no line says {says}: {:?}", t.s.each(".talk-row")))
    };
    for says in ["Ran 2 commands, read 1 file", "npm run shop"] {
        let line = find(&mut t, says);
        t.s.press_with(line, PointerButton::Primary);
        t.s.run(1_000.0);
        // While the end is out of sight its round button lies over the middle of the last lines.
        t.s.wheel(".talk-scroll", 50_000.0);
        t.s.run(600.0);
    }
    // What one opened stays open when the turn ends, and more than a page comes under it.
    ends(&mut t, "And now the next thing.");
    (0..20).for_each(|n| hears(&mut t, words(&format!("Part {n} of it is right."))));
    t.s.run(2_500.0);
    let line = find(&mut t, "Ran 2 commands, read 1 file");
    let [_, y, ..] = t.s.rect(line);
    t.s.wheel(".talk-scroll", y - 300.0);
    t.s.run(600.0);
    let line = find(&mut t, "Ran 2 commands, read 1 file");
    assert!(lines(&mut t).contains(&line), "one can press it: {:?}", t.s.rect(line));
    let mut worst = Worst::default();
    presses(&mut t, line, &mut worst, "shut");
    find(&mut t, "Read 1 file, ran 1 command");
    assert!(worst.0[2].0 <= 1.0, "{:?}", worst.0[2]);
}

/// Who reads further up keeps the row that they read, also when what runs under it ends and what it said folds (130, #743, storms 27 and
/// 113). The talk got shorter than the place where they read, and all came down by what was lacking.
#[test]
fn a_talk_that_gets_shorter_than_its_page_takes_nobody_along_who_reads_further_up() {
    for up in [30.0, 60.0, 90.0] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        (0..12).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
        t.n += 1;
        let (id, n) = (ItemId::new(), t.n);
        t.hears(id, n, Body::Call(Call { out: "ok\n".repeat(39), ..runs("npm test") }), 5_000);
        t.s.run(2_500.0);
        t.s.wheel(".talk-scroll", -up);
        t.s.run(600.0);
        t.s.over_nothing();
        assert!(!follows(&t), "who went up by {up} reads further up");
        let (row, was) = reads(&mut t).expect("there is a row in sight");
        t.hears(id, n, Body::Call(ran("npm test", "3 passed")), 0);
        hears(&mut t, Body::Call(read("src/next.ts")));
        for picture in 0..40 {
            t.s.frame();
            let now = t.s.rect(row)[1];
            assert!((now - was).abs() <= 1.0, "up by {up}, picture {picture}: {was} -> {now}");
        }
    }
}

/// A step that one shut waits under the pointer, and the line under it has one step alone. Pressed, that step stands open in its place,
/// and the one that waited is the line, where it stood (99, #743, storm 50). It came from where the other line had been.
#[test]
fn a_step_that_waited_becomes_the_line_where_it_stands() {
    let mut t = Told::new();
    t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
    (0..2).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
    hears(&mut t, Body::Call(read("src/first.ts")));
    t.s.run(1_000.0);
    let find = |t: &Told, says: &str| {
        let all = t.s.all(".talk-scroll :is(.told-quiet, .told-does)");
        let found = all.into_iter().find(|it| t.s.window.ui.text_content(*it).contains(says));
        found.unwrap_or_else(|| panic!("no line says {says}: {:?}", t.s.each(".talk-row")))
    };
    let press = |t: &mut Told, says: &str| {
        let line = find(t, says);
        t.s.press_with(line, PointerButton::Primary);
    };
    press(&mut t, "first.ts");
    t.s.run(1_000.0);
    t.s.over_nothing();
    hears(&mut t, Body::Call(ran("npm run shop", "9 passed")));
    ["second", "third", "last"].map(|it| hears(&mut t, Body::Call(read(&format!("src/{it}.ts")))));
    t.s.run(1_000.0);
    press(&mut t, "first.ts");
    t.s.run(1_000.0);
    let at = |t: &mut Told, says: &str| {
        let line = find(t, says);
        t.s.rect(line)[1]
    };
    let was = ["first.ts", "npm run shop"].map(|it| at(&mut t, it));
    press(&mut t, "npm run shop");
    for picture in 0..40 {
        let now = ["first.ts", "npm run shop"].map(|it| at(&mut t, it));
        assert!(
            was.iter().zip(now).all(|(was, now)| (now - was).abs() <= 1.0),
            "picture {picture}: {was:?} -> {now:?}"
        );
        t.s.frame();
    }
    let open = t.s.each(".told-came").join(" / ");
    assert!(open.contains("npm run shop"), "and it is open: {open}");
}

/// A line with one step alone that is the first that one sees, with the room over it out of sight already: the step stands open in its
/// place (99, 130, #743, storms 14 and 43). What stood under it kept its place there, and the step went up by what it opened.
#[test]
fn a_step_alone_opens_in_its_place_at_the_upper_edge_too() {
    for under in [2.0, 6.0, 10.0, 20.0] {
        let mut t = Told::new();
        t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
        (0..12).for_each(|n| hears(&mut t, words(&format!("Part {n} of the days before is right."))));
        hears(&mut t, Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
        t.run = Some(RunId::new());
        hears(&mut t, super::film_tests::said("And now the next thing."));
        hears(&mut t, Body::Call(ran("npm run shop", "9 passed")));
        hears(&mut t, words("It goes on.\n\nAnd on.\n\nAnd on."));
        hears(&mut t, Body::Call(read("src/last.ts")));
        t.s.run(3_000.0);
        let shop = |t: &mut Told| {
            let all = lines(&mut *t);
            all.into_iter()
                .find(|it| t.s.window.ui.text_content(*it).contains("npm run shop"))
                .unwrap_or_else(|| panic!("{:?}", t.s.each(".talk-scroll .talk-row")))
        };
        let top = |t: &mut Told| t.s.rect(t.s.one(".talk-scroll"))[1];
        // Who reads the end, with the line so far under the upper edge.
        let mut high = 620.0;
        for _ in 0..4 {
            let line = shop(&mut t);
            high -= t.s.rect(line)[1] - top(&mut t) - under;
            t.s.window.ui.set_viewport(860.0, high, 1.0);
            t.s.wheel(".talk-scroll", 2_000.0);
            t.s.run(1_000.0);
            t.s.over_nothing();
        }
        let line = shop(&mut t);
        let at = t.s.rect(line)[1] - top(&mut t);
        assert!((at - under).abs() < 1.0, "it stands {at} under the edge and not {under}");
        let mut worst = Worst::default();
        presses(&mut t, line, &mut worst, &format!("{under} under the edge"));
        let open = t.s.all(".talk-scroll [aria-expanded=true]");
        assert!(open.iter().any(|it| t.s.window.ui.text_content(*it).contains("npm run shop")), "it is open");
        assert!(worst.0[2].0 <= 1.0, "{:?}", worst.0[2]);
    }
}

/// Who opened a line while they read the end reads there. What came under it is in sight together with that line when both have
/// room, and then they read the end again: whether the talk went on with it, and how much of that is not as it should be. `went`:
/// so far it moved.
pub(super) fn goes_on(t: &mut Told, line: NodeId, went: f32) -> (bool, f32) {
    let (hidden, top) = (hides(t), t.s.rect(t.s.one(".talk-scroll"))[1]);
    if !t.s.window.ui.is_attached(line) {
        return (went > 1.0, if went > 1.0 { hidden } else { 0.0 });
    }
    let room = t.s.rect(line)[1] - top;
    if went > 1.0 {
        return (true, hidden.max(-room));
    }
    // It stands: both are in sight, and it goes on with what comes next, or there was no room for both.
    (hidden <= 1.0, if hidden > 1.0 && under(t) < room - 14.0 { hidden } else { 0.0 })
}

/// One storm for all four of them: steps, words and thoughts come, turns end, lines are opened and shut, one goes up and down, leaves
/// and comes back. `NOVA_STORMS=<how many>` for more of them. The largest jump of each is said.
#[test]
fn what_one_reads_stands_still_in_every_storm() {
    let many = std::env::var("NOVA_STORMS").ok().and_then(|it| it.parse().ok()).unwrap_or(4);
    let mut worst = Worst::default();
    let from = std::env::var("NOVA_FROM").ok().and_then(|it| it.parse().ok()).unwrap_or(1);
    (from..from + many).for_each(|seed| storm(seed, &mut worst));
    // Those that found something once.
    if many == 4 {
        [14, 25, 37, 101].into_iter().for_each(|seed| storm(seed, &mut worst));
    }
    for (rule, (by, when)) in RULES.iter().zip(&worst.0) {
        println!("{rule}: {by:.1} points, {when}");
    }
    assert!(worst.0.iter().all(|it| it.0 <= 1.0), "{:#?}", worst.0);
}

fn storm(seed: u64, worst: &mut Worst) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut any = move |of: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % of
    };
    let mut t = Told::new();
    t.s.window.ui.set_viewport(860.0, 620.0, 1.0);
    t.s.window.rate.screen = 60.0;
    for part in 0..12 {
        hears(&mut t, words(&format!("Part {part} of the days before is right.")));
    }
    t.s.run(1_000.0);
    let (mut run, mut opened) = (None, false);
    // Who shut a line at the end keeps it under the pointer, with less than a line of the end under the box. They read the end as
    // before, and have to see what comes.
    let mut shut = false;
    // Who opened a line while they read the end, and shuts it again, reads the end.
    let mut from_end = false;
    let mut line_open = None;
    // Two other sessions write to this one meanwhile, now one and now the other (#756).
    let others = [ThingId::new(), ThingId::new()];
    for step in 0..60_u64 {
        let what = any(12);
        let when = format!("storm {seed}, step {step}, did {what}");
        t.s.over_nothing();
        if std::env::var("DBG").is_ok_and(|it| when.starts_with(&it[..it.find(',').unwrap()])) {
            let scroll = t.s.one(".talk-scroll");
            let left = t.s.window.ui.max_scroll(scroll).y - t.s.window.ui.node(scroll).scroll.y;
            let open = t.s.each(".talk-scroll [aria-expanded=true]").join(" / ");
            eprintln!("LOG {when}: left {left:.0}, open {open}");
        }
        match what {
            // Something comes. Who is further up keeps their row for it, and who is at the end sees the end.
            0..=6 => {
                // Who opened a line reads there, and the talk leads them away from it only when what comes has room beside it.
                let (above, stood) = (!(follows(&t) || shut) || opened, reads(&mut t));
                let led = super::by_page::follows(&t.s.window.ui, t.s.one(".talk-scroll"));
                let along = line_open.filter(|_| opened && led);
                let mut went = 0.0_f32;
                shut = false;
                if let Some((id, n)) = run.take() {
                    t.hears(id, n, Body::Call(ran("npm test", "3 passed")), 0);
                }
                match what {
                    0 | 1 => hears(&mut t, Body::Call(read(&format!("src/part-{step}.ts")))),
                    2 => hears(&mut t, Body::Call(ran(&format!("npm run part-{step}"), "9 passed"))),
                    3 => {
                        t.n += 1;
                        let (id, n) = (ItemId::new(), t.n);
                        let out = "ok\n".repeat(any(40) as usize);
                        t.hears(id, n, Body::Call(Call { out, ..runs("npm test") }), 5_000);
                        run = Some((id, n));
                    }
                    4 => {
                        let text = "The rows come twice. ".repeat(any(30) as usize + 1);
                        hears(&mut t, Body::Thought { text, took: Some(900) });
                    }
                    5 => hears(
                        &mut t,
                        words(&format!("Now part {step}.\n\n{}", "It is right. ".repeat(any(60) as usize))),
                    ),
                    _ => {
                        hears(&mut t, words("All of it works."));
                        hears(&mut t, Body::Ended(Ended { why: Why::Done, took: 90_000, ..Ended::default() }));
                        t.run = Some(RunId::new());
                        hears(&mut t, super::film_tests::said("And now the next thing."));
                    }
                }
                if (step + seed) % 3 == 0 {
                    let text = format!("Part {step} is right.\n\n{}", "The till says so. ".repeat(step as usize % 40));
                    hears(&mut t, super::passed_tests::from(others[step as usize / 6 % 2], &text));
                }
                dump(&mut t, &when, "before");
                for picture in 0..40 {
                    t.s.frame();
                    if picture < 14 {
                        dump(&mut t, &when, &picture.to_string());
                    }
                    if let Some((node, was)) = stood.filter(|it| above && t.s.window.ui.is_attached(it.0)) {
                        let by = (t.s.rect(node)[1] - was).abs();
                        let open = t.s.each(".talk-scroll [aria-expanded=true]").join(" / ");
                        went = went.max(by);
                        if along.is_none() {
                            worst.saw(1, by, &format!("{when}, picture {picture}, open: {open}"));
                        }
                    }
                }
                if let Some(line) = along {
                    t.s.run(2_500.0);
                    let went = stood
                        .filter(|it| t.s.window.ui.is_attached(it.0))
                        .map_or(went, |it| went.max((t.s.rect(it.0)[1] - it.1).abs()));
                    dump(&mut t, &when, "after");
                    let (goes, by) = goes_on(&mut t, line, went);
                    worst.saw(0, by, &format!("{when}, with a line open, went {went}"));
                    opened &= !goes;
                } else if !above {
                    // Words unroll at the pace of who reads, and the end is there when they are.
                    t.s.run(2_500.0);
                    let by = hides(&mut t);
                    let open = t.s.each(".talk-scroll [aria-expanded=true]").join(" / ");
                    worst.saw(0, by, &format!("{when}, open: {open}"));
                }
            }
            7 | 8 => {
                let all = lines(&mut t);
                if !all.is_empty() {
                    let line = all[any(all.len() as u64) as usize];
                    let end = follows(&t) || shut || opened && from_end;
                    from_end = end;
                    let open = |t: &Told| t.s.all(".talk-scroll [aria-expanded=true]").len();
                    let was = open(&t);
                    presses(&mut t, line, worst, &when);
                    // A line with one step alone gives its place to that step, which then is open in place of it.
                    opened = open(&t) > was;
                    line_open = Some(line).filter(|_| opened);
                    shut = end && !opened && under(&t) < 24.0;
                }
            }
            9 => {
                (shut, from_end) = (false, false);
                t.s.wheel(".talk-scroll", -(any(600) as f32));
                t.s.run(600.0);
            }
            10 => {
                // Who opened a line at the very end and turns the wheel there moves nothing, and still reads what they opened.
                let scroll = t.s.one(".talk-scroll");
                opened &= t.s.window.ui.max_scroll(scroll).y - t.s.window.ui.node(scroll).scroll.y < 1.0;
                t.s.wheel(".talk-scroll", 100_000.0);
                t.s.run(600.0);
            }
            _ => {
                let id = thing(&t.s);
                (opened, shut) = (false, false);
                t.s.window.nova.act(|d| d.go(View::Control));
                t.s.run(300.0);
                t.s.window.nova.act(|d| d.go(View::Thing(id)));
                t.s.frame();
                let first = reads(&mut t);
                for picture in 0..30 {
                    t.s.frame();
                    if let Some((node, was)) = first.filter(|it| t.s.window.ui.is_attached(it.0)) {
                        worst.saw(3, (t.s.rect(node)[1] - was).abs(), &format!("{when}, picture {picture}"));
                    }
                }
            }
        }
    }
}
