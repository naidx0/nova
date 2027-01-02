//! What slides: panes, tabs and the lines at the left. All of it as the cards over the foot: one curve and one time, laid out
//! once where it ends, and pressed again half way it turns round from where it is.

use std::path::Path;

use nova_desk::{Command, Side, Strip};
use stencil_ui::NodeId;
use stencil_ui::css::{Property, Value};

use crate::glide;
use crate::nova::WALL;
use crate::tests::Screen;
use crate::top::GAP;

/// What a scene is called, and what somebody does in it with the pointer.
type Scene = (&'static str, fn(&mut Screen));

fn does(s: &mut Screen, command: Command) {
    s.window.nova.act(|d| d.run(command));
}

/// One in the middle of the list, which others stand under, in a tab or not.
fn middle(s: &Screen) -> nova_model::ThingId {
    s.window.nova.desk.things().find(|it| it.is_thread() && it.name.contains("number 2")).unwrap().id
}

const SCENES: [Scene; 14] = [
    ("A tab opens", |s| does(s, Command::New(Strip::Agent))),
    ("A tab closes", |s| does(s, Command::Close)),
    ("A tab in the middle closes", |s| {
        let id = s.window.nova.desk.tabs()[1].id;
        s.window.nova.act(|d| d.close_tab(id));
    }),
    ("A tab opens, and closes half way", |s| {
        does(s, Command::New(Strip::Agent));
        half(s);
        does(s, Command::Close);
    }),
    ("A half opens", |s| _ = s.window.nova.act(|d| d.split(Side::Right))),
    ("A half closes", |s| does(s, Command::Close)),
    ("A half opens, and closes half way", |s| {
        _ = s.window.nova.act(|d| d.split(Side::Right));
        half(s);
        does(s, Command::Close);
    }),
    ("A half closes, and opens half way", |s| {
        _ = s.window.nova.act(|d| d.split(Side::Right));
        s.run(400.0);
        does(s, Command::Close);
        half(s);
        _ = s.window.nova.act(|d| d.split(Side::Right));
    }),
    ("The half closes again", |s| does(s, Command::Close)),
    ("The list gets slim", |s| does(s, Command::List)),
    ("The list gets whole", |s| does(s, Command::List)),
    ("A session is settled", |s| {
        let id = middle(s);
        s.window.nova.act(|d| d.settle(id, true));
    }),
    ("It is back", |s| {
        let id = s.window.nova.desk.settled()[0];
        s.window.nova.act(|d| d.settle(id, false));
    }),
    ("A session is pinned", |s| {
        let id = middle(s);
        s.window.nova.act(|d| d.pin(id, true));
    }),
];

fn by_hand(s: &mut Screen) {
    let root = s.window.ui.root();
    s.window.ui.toggle_class(root, "by-key", false);
}

fn half(s: &mut Screen) {
    s.pictures.invalidate();
    for _ in 0..4 {
        s.moment();
    }
    by_hand(s);
}

/// Six sessions, four of them in a tab.
fn six() -> Screen {
    let mut s = Screen::new();
    for n in 0..6 {
        s.press("#new-tab");
        s.say(&format!("say Session number {n} of a long row"));
        s.until("it rests", |s| {
            s.says(".pane.on .answer").contains(&format!("number {n}")) && s.window.nova.desk.running().is_empty()
        });
    }
    for _ in 0..2 {
        let id = s.window.nova.desk.tabs()[0].id;
        s.window.nova.act(|d| d.close_tab(id));
    }
    s.window.ui.set_viewport(1100.0, 620.0, 2.0);
    s.window.rate.screen = 120.0;
    s.over_nothing();
    // What is left to set up is said two seconds after the start. That came into the new tab while something slid.
    s.run(2600.0);
    // The time at the wall stands from here on. Where these tests take longer than a minute the six ages in the list got from
    // "now" to "1 min" while something slid, and were counted as laid out for that.
    WALL.set(Some(crate::nova::now()));
    s
}

/// `NOVA_PICTURES=<folder>`: each scene at 120 pictures a second, how much was laid out for each of them, and how long the
/// computer had to do for it.
#[test]
#[ignore = "pictures to look at"]
fn film_of_what_slides() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("slides");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = six();
    s.image();
    let (mut n, mut out) = (0, String::new());
    for (name, act) in SCENES {
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        for _ in 0..30 {
            let it = s.moment();
            out += &format!("{n}\t{name}\t{}\t{:.2}\t{:.2}\n", it.laid, it.works, it.draws);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
        s.run(600.0);
    }
    std::fs::write(folder.join("slides.tsv"), out).unwrap();
}

/// Where one sees something begin and end from left to right, wherever it is laid out.
fn seen(s: &mut Screen, node: NodeId) -> [f32; 2] {
    let [x, _, wide, _] = s.rect(node);
    [x, x + glide::shown(&s.window.ui, node, wide)]
}

/// Everything in the row from left to right, what goes too: where one sees each begin and end. Last the plus. One that comes
/// or goes is less than nothing while only its gap is there.
fn row(s: &mut Screen) -> Vec<[f32; 2]> {
    let mut all: Vec<_> =
        s.all("#tabs .tab").into_iter().map(|it| seen(s, it)).filter(|it| it[1] - it[0] > 0.1 - GAP).collect();
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let plus = s.one("#new-tab");
    all.push(seen(s, plus));
    all
}

/// The cards over the foot are the measure: one curve and one time, in every picture a little further and always less far, all
/// parts together, and nothing is laid out on the way.
#[test]
fn a_tab_comes_and_goes_as_the_cards_over_the_foot_do() {
    let mut s = six();
    for at in 0..4 {
        let (name, act) = SCENES[at];
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        let (mut ends, mut laid) = (vec![], vec![]);
        for n in 0..26 {
            laid.push(s.moment().laid);
            let row = row(&mut s);
            for two in row.windows(2) {
                assert!(
                    (two[1][0] - two[0][1] - GAP).abs() < 0.6,
                    "{name}, picture {n}: a gap or one over another: {row:?}"
                );
            }
            ends.push(row.last().unwrap()[0]);
        }
        let steps: Vec<_> = ends.windows(2).map(|it| it[1] - it[0]).collect();
        assert!(steps.iter().all(|it| *it <= 0.01) || steps.iter().all(|it| *it >= -0.01), "{name}, one way: {ends:?}");
        assert!(steps[1..].windows(2).all(|it| it[1].abs() <= it[0].abs() + 0.05), "{name}, only slower: {steps:?}");
        assert!(steps[20..].iter().all(|it| *it == 0.0), "{name}, 160 ms: {steps:?}");
        assert!(laid[3..18].iter().all(|it| *it == 0), "{name}, laid out on the way: {laid:?}");
        s.run(400.0);
    }
}

/// The kit draws the head of the window on a picture of its own, with each layer in it as large. What slides there goes along a
/// line. Measured as what could also turn it asked for a whole circle as wide as a tab, and the head was drawn four times as
/// high as it is.
#[test]
fn what_slides_in_the_head_makes_it_no_higher() {
    let mut s = six();
    let head = s.one("header.top");
    let high = s.rect(head)[3];
    for (name, act) in &SCENES[..4] {
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        let all: Vec<_> = (0..26)
            .map(|_| {
                s.moment();
                s.drawn_at(head)[1]
            })
            .collect();
        assert!(all.iter().all(|it| *it <= high + 8.0), "{name}, the head is {high} high and is drawn {all:?}");
        s.run(400.0);
    }
}

/// The list gets whole: its two buttons were there at once, and the first tab went over them.
#[test]
fn the_row_of_tabs_uncovers_the_buttons_over_the_list() {
    let mut s = six();
    for at in [9, 10] {
        by_hand(&mut s);
        SCENES[at].1(&mut s);
        if at == 9 {
            s.run(400.0);
        }
    }
    s.pictures.invalidate();
    let mut ends = vec![];
    for n in 0..26 {
        s.moment();
        let places = s.one(".places");
        let (end, first) = (seen(&mut s, places)[1], row(&mut s)[0][0]);
        assert!(end <= first + 0.6, "picture {n}: they end at {end}, under the tab at {first}");
        ends.push(end);
    }
    assert!(ends[0] < ends[25] - 20.0, "{ends:?}");
}

/// Also when the one half goes while the other is still coming, and the other way round.
#[test]
fn two_halves_have_one_edge_wherever_it_is_turned_round() {
    let mut s = six();
    for at in 4..9 {
        let (name, act) = SCENES[at];
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        let mut ends = vec![];
        for n in 0..26 {
            s.moment();
            let all: Vec<_> = s.all(".pane").into_iter().map(|it| s.seen(it)).collect();
            if let [left, right] = all[..] {
                let gap = right[0] - left[0] - left[2];
                assert!((gap - 8.0).abs() < 0.6 || right[2] < 0.6, "{name}, picture {n}: {gap} between {all:?}");
            }
            ends.push(all[0][0] + all[0][2]);
        }
        let steps: Vec<_> = ends.windows(2).map(|it| it[1] - it[0]).collect();
        assert!(steps.iter().all(|it| *it <= 0.01) || steps.iter().all(|it| *it >= -0.01), "{name}, one way: {ends:?}");
        assert!(steps[1..].windows(2).all(|it| it[1].abs() <= it[0].abs() + 0.05), "{name}, only slower: {steps:?}");
        s.run(400.0);
    }
}

/// What two halves do. For the last two another talk stands at the right (`another`).
const HALVES: [Scene; 7] = [
    SCENES[4],
    SCENES[5],
    SCENES[6],
    SCENES[7],
    SCENES[8],
    ("The edge between them goes back", |s| {
        let grip = s.one(".between:not(.beside-list) .divider");
        let from = s.middle(grip);
        s.carries(from, (from.0 + 60.0, from.1));
        s.does(stencil_ui::InputEvent::PointerUp {
            x: from.0 + 60.0,
            y: from.1,
            button: stencil_ui::PointerButton::Primary,
            pointer: Default::default(),
            mods: Default::default(),
        });
        s.run(300.0);
        by_hand(s);
        let line = s.window.nova.desk.tab().unwrap().dividers()[0].id;
        s.window.nova.act(|d| d.share_again(line));
    }),
    ("The left half closes", |s| {
        let first = s.window.nova.desk.tab().unwrap().panes()[0].id;
        s.window.nova.act(|d| d.focus_pane(first));
        does(s, Command::Close);
    }),
];

fn another(s: &mut Screen) {
    // Another talk is dropped at its right, so that the one that stays is the right one. The tabs of the two are closed.
    let (desk, here) = (&s.window.nova.desk, s.window.nova.here().unwrap());
    let free = |name: &str| name.contains("number 0") || name.contains("number 5");
    let it = desk.things().find(|it| it.is_thread() && it.id != here && free(&it.name)).unwrap().id;
    let pane = desk.tab().unwrap().panes()[0].id;
    s.window.nova.act(|d| d.put_down(nova_desk::Hold::Thing(it), nova_desk::Onto::Pane(pane, Side::Right)));
    s.run(400.0);
    assert_eq!(s.all(".pane .answer").len(), 2);
}

/// `NOVA_PICTURES=<folder>`: only the halves, at 120 pictures a second, with what was laid out and how long it took.
#[test]
#[ignore = "pictures to look at"]
fn film_of_two_halves() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("halves");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = six();
    s.window.ui.set_viewport(1440.0, 620.0, 2.0);
    s.run(400.0);
    let (mut n, mut out) = (0, String::new());
    for (at, (name, act)) in HALVES.into_iter().enumerate() {
        if at == 5 {
            another(&mut s);
        }
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        for _ in 0..30 {
            let it = s.moment();
            out += &format!("{n}\t{name}\t{}\t{:.2}\t{:.2}\n", it.laid, it.works, it.draws);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
        s.run(600.0);
    }
    std::fs::write(folder.join("halves.tsv"), out).unwrap();
}

/// The lead, 28 December: "the words leap to the left by about 120 px, are cut at the left edge, and then all of it goes back".
/// What one reads and the box go from where they began to where they begin, in the way and the time of the edge.
#[test]
fn the_words_of_a_half_go_one_way_and_are_never_cut_at_their_left() {
    let mut s = six();
    for wide in [1100.0, 1440.0, 2200.0] {
        s.window.ui.set_viewport(wide, 620.0, 2.0);
        s.run(400.0);
        for (at, (name, act)) in HALVES.into_iter().enumerate() {
            if at == 5 {
                another(&mut s);
            }
            by_hand(&mut s);
            let stays = |s: &Screen| s.all(".pane").into_iter().next_back().filter(|_| at == 6);
            let pane = stays(&s).unwrap_or_else(|| s.all(".pane")[0]);
            let of = |s: &Screen, what: &str| s.window.ui.query_all_in(pane, what).unwrap()[0];
            let nodes = [of(&s, ".answer"), of(&s, ".box")];
            let begins = |s: &Screen| nodes.map(|it| s.window.ui.rect_now(it).raw().x);
            act(&mut s);
            let mut way = vec![(begins(&s), s.seen(pane)[0])];
            s.pictures.invalidate();
            let mut laid = vec![];
            for _ in 0..26 {
                laid.push(s.laid());
                way.push((begins(&s), s.seen(pane)[0]));
            }
            let name = format!("{name} at {wide}");
            for n in 0..2 {
                let at: Vec<_> = way.iter().map(|it| it.0[n]).collect();
                let steps: Vec<_> = at.windows(2).map(|it| it[1] - it[0]).collect();
                // Pressed half way, the next picture is still the last one of the way before.
                let turned = usize::from(name.contains("half way"));
                let far = at[26] - at[turned];
                assert!(steps[turned..].iter().all(|it| it * far >= -0.05), "{name}: it goes back: {at:?}");
                // In 8.3 of 160 ms the curve goes no more than 22 of 100, and that at its beginning.
                assert!(steps.iter().all(|it| it.abs() <= far.abs() * 0.23 + 0.6), "{name}: it leaps: {at:?}");
                assert!(way.iter().all(|it| it.0[n] >= it.1 - 0.05), "{name}: cut at its left: {way:?}");
                assert!(wide < 2000.0 || turned == 1 || far.abs() > 20.0, "{name}: it has a way to go: {at:?}");
            }
            assert!(laid[3..18].iter().all(|it| *it == 0), "{name}, laid out on the way: {laid:?}");
            s.run(400.0);
            assert!(s.all(".pane-gone").is_empty(), "{name}: what went is gone");
        }
    }
}

/// The ages in the list get to another minute whenever it is time. Each of them is laid out where it stands, and what is on its
/// way goes on as if nothing were.
#[test]
fn an_age_that_changes_on_the_way_of_a_half_moves_nothing_else() {
    let mut s = six();
    s.window.ui.set_viewport(1440.0, 620.0, 2.0);
    s.run(400.0);
    let said: Vec<_> = s.window.nova.desk.things().filter(|it| it.is_thread()).map(|it| it.touched).collect();
    let (start, later) = (said.iter().min().copied().unwrap(), said.iter().max().copied().unwrap() + 60_000);
    let ages = |s: &Screen| s.each(".list .session .first > .end");
    let mut ways = vec![];
    for passes in [false, true] {
        WALL.set(Some(start));
        s.run(100.0);
        assert_eq!(ages(&s), ["now"; 6]);
        by_hand(&mut s);
        let nodes = [".pane .answer", ".pane .box"].map(|it| s.one(it));
        SCENES[6].1(&mut s);
        s.pictures.invalidate();
        let (mut way, mut laid) = (vec![], vec![]);
        for n in 0..26 {
            if passes && n == 6 {
                WALL.set(Some(later));
            }
            let it = s.moment();
            laid.push(it.laid);
            way.push(nodes.map(|it| s.window.ui.rect_now(it).raw().x));
        }
        if passes {
            assert!(ages(&s).len() == 6 && ages(&s).iter().all(|it| it.ends_with("min")), "{:?}", ages(&s));
            assert!(laid[6] > 0, "they are laid out: {laid:?}");
            laid[6] = 0;
        }
        assert!(laid[3..18].iter().all(|it| *it == 0), "nothing else is: {laid:?}");
        ways.push(way);
        s.run(400.0);
    }
    assert_eq!(ways[0], ways[1], "the words go the same way");
}

/// The half that goes stays where it is until the edge of the other one has gone over it.
#[test]
fn a_half_that_goes_is_covered_and_leaves_no_bare_ground() {
    let mut s = six();
    by_hand(&mut s);
    SCENES[4].1(&mut s);
    s.run(400.0);
    let was = s.seen(s.all(".pane")[1]);
    by_hand(&mut s);
    SCENES[5].1(&mut s);
    s.pictures.invalidate();
    for n in 0..16 {
        s.moment();
        let [x, _, w, _] = s.seen(s.all(".pane")[0]);
        let end = was[0] + was[2];
        if end - x - w > 9.0 {
            let gone = s.one(".pane-gone");
            let its = s.seen(gone);
            assert!((its[0] - x - w - 8.0).abs() < 0.6, "picture {n}: the gap stays: {its:?} beside {}", x + w);
            assert!((its[0] + its[2] - end).abs() < 0.6 && s.window.ui.text_content(gone).contains("Page"));
        }
    }
    s.run(200.0);
    assert!(s.all(".pane-gone").is_empty());
}

/// One that is settled, one that comes back and one that gets another place: all others go there, and no two of those that
/// stay lie over each other.
#[test]
fn a_line_of_the_list_gives_its_place_away_in_one_movement() {
    let mut s = six();
    for at in 11..14 {
        let (name, act) = SCENES[at];
        let lines = |s: &mut Screen| -> Vec<(String, f32)> {
            let all = s.all(".list .line:not(.bye) .what");
            all.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1])).collect()
        };
        let was = lines(&mut s);
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        let mut way = vec![];
        for _ in 0..26 {
            s.moment();
            way.push(lines(&mut s));
        }
        let mut moved = 0;
        for (line, end) in &way[25] {
            let Some(from) = was.iter().find(|it| it.0 == *line).map(|it| it.1).filter(|it| (it - end).abs() > 4.0)
            else {
                continue;
            };
            moved += 1;
            let at: Vec<_> = way.iter().filter_map(|all| all.iter().find(|it| it.0 == *line)).map(|it| it.1).collect();
            assert!((at[0] - from).abs() < (end - from).abs() * 0.5, "{name}, {line} jumps from {from}: {at:?}");
            let steps: Vec<_> = at.windows(2).map(|it| (it[1] - it[0]) * (end - from).signum()).collect();
            assert!(steps.iter().all(|it| *it >= -0.05), "{name}, {line} steps back: {at:?}");
            assert!(steps.windows(2).all(|it| it[1] <= it[0] + 0.05), "{name}, {line} only gets slower: {steps:?}");
        }
        assert!(moved > 0, "{name}: {was:?} {:?}", way[25]);
        s.run(400.0);
    }
}

/// One that is pinned, and one that is not any more: for a moment both names were read at once. When a tab closes no line
/// changes its place now (decided 88).
#[test]
fn a_line_goes_over_another_on_a_ground_of_its_own() {
    let mut s = six();
    // On Windows no colour is all there, on purpose (`letters::alike`). As whole as the ground of the window is, and no less.
    let whole = s.window.ui.node(s.window.ui.body()).style().computed.color(Property::BackgroundColor).a();
    assert!(whole > 0.99, "the window has a ground: {whole}");
    let unpins: Scene = ("It is not pinned any more", |s| {
        let id = middle(s);
        s.window.nova.act(|d| d.pin(id, false));
    });
    for (name, act) in [SCENES[13], unpins] {
        by_hand(&mut s);
        act(&mut s);
        s.pictures.invalidate();
        let mut met = 0;
        for n in 0..26 {
            s.moment();
            let lines: Vec<_> = s
                .all(".list > .line:not(.bye), .list > .pins")
                .into_iter()
                .map(|it| {
                    let style = &s.window.ui.node(it).style().computed;
                    let z = if let Value::Integer(z) = style.get(Property::ZIndex) { *z } else { 0 };
                    let ground = style.color(Property::BackgroundColor).a();
                    // A heading has air over it, and two that only touch there hide no word of each other.
                    let [x, y, w, h] = s.rect(it);
                    let first = s.window.ui.children(it).first().copied();
                    let words = first.map_or(y, |it| s.rect(it)[1]);
                    let high = glide::shown(&s.window.ui, it, h).min(h);
                    (z, ground, [x, words, w, y + high - words])
                })
                .collect();
            for (i, a) in lines.iter().enumerate() {
                for b in &lines[i + 1..] {
                    let ([ax, ay, aw, ah], [bx, by, bw, bh]) = (a.2, b.2);
                    if (ay + ah).min(by + bh) - ay.max(by) < 0.5 {
                        continue;
                    }
                    met += 1;
                    let (over, [x, _, w, _]) = if a.0 > b.0 { (a, [ax, ay, aw, ah]) } else { (b, [bx, by, bw, bh]) };
                    assert!(a.0 != b.0 && over.1 == whole, "{name}, picture {n}: one reads both: {a:?} {b:?}");
                    assert!(
                        x <= ax.min(bx) && x + w >= (ax + aw).max(bx + bw),
                        "{name}, picture {n}: beside it: {lines:?}"
                    );
                }
            }
        }
        assert!(met > 0, "{name}: none went over another");
        s.run(400.0);
    }
}

/// What slides by `glide.rs`, or by an animation of its own: so many calls in this file, and what they are for.
const SLIDES: [(&str, usize, &str); 24] = [
    ("canvas/bar.rs", 1, "the bar of the canvas goes to the side with the least under it: goes"),
    ("chart/mod.rs", 1, "the line of the chart: transform"),
    ("control/library.rs", 1, "the cards of a stack that opens come out of it, and the others make room: goes"),
    (
        "control/panels.rs",
        2,
        "the ground of a panel that opens, from where it was pressed: transform. Its words: opacity",
    ),
    ("control/shop.rs", 1, "the row that somebody just signed in to goes up to what works here: goes"),
    ("count.rs", 1, "the digits: transform"),
    ("float/mod.rs", 1, "a menu holds its size while it goes"),
    ("foot/ground.rs", 1, "the cards over the foot: the measure of all this"),
    ("gives.rs", 1, "what was let go over a box is a chip in it: goes"),
    ("glide.rs", 8, "the pieces themselves, and the new words of a line that grew: how clear they are"),
    ("helpers/mod.rs", 1, "a line of the list takes another place: goes"),
    ("left/mod.rs", 1, "a line comes, goes or takes another place: slide"),
    ("moving.rs", 2, "what nobody took goes back to its line, its place among the tabs or in the list: goes"),
    ("moving/sorts.rs", 2, "a panel in the hand, and those that make room for it: transform"),
    ("pages/view.rs", 1, "a page is told its size once"),
    ("panes/mod.rs", 5, "a half opens and closes, the list gets slim, whole or goes: shapes, covered, goes"),
    ("rove.rs", 1, "the plate under one of several: transform"),
    (
        "shown/card.rs",
        4,
        "the open question goes past the lines between and they to their place, once it is sent or gone its edge goes up with all that is under it, and a card whose agent goes on goes from the talk to the box: goes, draws_up",
    ),
    ("talk/activity.rs", 1, "the bubble with what Nova does now is as wide as its words: ends"),
    ("talk/crew.rs", 1, "a line of a block of helpers comes in the place of another one: goes, closes"),
    (
        "talk/mod.rs",
        8,
        "what stands under something that opens, a row that is higher than one guessed, over the first steps as they get a head, under a step that goes into the row above it, and over a card that goes from the box: along, opens, goes, rises",
    ),
    ("talk/opened.rs", 1, "the open place of a step that goes into the row above it: goes"),
    ("talk/waits.rs", 1, "a waiting bubble slides to its place in the conversation: goes"),
    (
        "top/mod.rs",
        5,
        "a tab comes, goes, takes another place, gets another width or is let go, and uncovers what it lay on: goes, ends, cuts",
    ),
];

/// Where a sheet still moves by what has to be laid out in every picture. None of it is a pane, a tab or a line of the list.
const LAID_OUT: [(&str, &str); 7] = [
    ("control/control.css", ".need-place"),
    ("look.css", ".rolls"),
    ("talk/talk.css", ".dock"),
    ("talk/talk.css", ".edge"),
    ("talk/talk.css", ".over-in"),
    ("talk/talk.css", ".question"),
    // One thought goes to six lines or opens, and what is under it goes along with its edge.
    ("talk/talk.css", ".told-thought.told-rolls"),
];

fn sources(ends: &str) -> Vec<(String, String)> {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut left, mut found) = (vec![from.clone()], vec![]);
    while let Some(at) = left.pop() {
        for it in std::fs::read_dir(at).unwrap().map(|it| it.unwrap().path()) {
            let name = it.strip_prefix(&from).unwrap().to_string_lossy().replace('\\', "/");
            if it.is_dir() {
                left.push(it);
            } else if name.ends_with(ends) && !name.contains("tests") && name != "slides.rs" {
                found.push((name, std::fs::read_to_string(&it).unwrap()));
            }
        }
    }
    found.sort();
    found
}

/// How often this source lets something slide.
fn slides(source: &str) -> usize {
    let ways = ["goes(", "shapes(", "covered(", "ends(", "cuts(", "rises(", "slide(", "along(", "opens(", "holds("];
    let by_glide: usize = ways.iter().map(|it| source.matches(&format!("glide::{it}")).count()).sum();
    by_glide + [".animate(", ".glide_to(", ".set_flip("].iter().map(|it| source.matches(it).count()).sum::<usize>()
}

/// The rules of a sheet that move what has to be laid out: what each is for, up to its brace.
fn laid_out(sheet: &str) -> Vec<&str> {
    const SIZES: [&str; 10] =
        ["width", "height", "left", "top", "right", "bottom", "padding", "margin", "grid-template", "flex"];
    let rules = sheet.split('}').filter_map(|it| it.rsplit_once('{'));
    let moves = rules.filter(|(_, says)| {
        let ways = says.split(';').filter_map(|it| it.trim().strip_prefix("transition:"));
        ways.flat_map(|it| it.split(',')).any(|it| SIZES.iter().any(|size| it.trim().starts_with(size)))
    });
    moves.map(|it| it.0.rsplit("*/").next().unwrap_or(it.0).trim()).collect()
}

/// "A solid frame to follow." Whatever slides and is not in the table came later, and nobody has said how it moves.
#[test]
fn of_all_that_slides_it_is_known_how_it_moves() {
    assert_eq!(slides("glide::goes(doc, it, by, SLIDES); doc.animate(it)"), 2, "it finds them");
    let found: Vec<_> = sources(".rs").into_iter().map(|it| (it.0, slides(&it.1))).filter(|it| it.1 > 0).collect();
    let known: Vec<_> = SLIDES.iter().map(|it| (it.0.to_owned(), it.1)).collect();
    assert_eq!(found, known, "say in SLIDES how a new one moves: with the pieces in glide.rs where it can");

    assert_eq!(laid_out(".a { transition: width 1s; } .b { transition: opacity 1s, transform 1s }"), [".a"]);
    let found = sources(".css");
    let found: Vec<_> =
        found.iter().flat_map(|(name, it)| laid_out(it).into_iter().map(move |it| (name, it))).collect();
    assert!(found.len() > 3, "it looks at the sheets: {found:?}");
    for (name, rule) in found {
        let known = LAID_OUT.iter().any(|it| it.0 == name && rule.contains(it.1));
        assert!(known, "{name}, {rule}: it is laid out in every picture on its way. Let it slide by glide.rs");
    }
}
