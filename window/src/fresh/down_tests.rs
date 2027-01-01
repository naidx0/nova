//! The page of a new tab goes on below its first five, for whoever pressed "All sessions".

use nova_model::{Down, Kind, Mark, Row, Thing, ThingId, Work, Workspace, WorkspaceId};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton, ScrollBehavior};

use crate::nova::box_id;
use crate::tests::{Screen, dots};

pub const PLAIN: Modifiers = Modifiers { primary: false, secondary: false, alt: false, shift: false, alt_right: false };
const CTRL: Modifiers = Modifiers { primary: true, ..PLAIN };
pub const PAGE: &str = ".pane.on .fresh .dock";
/// What stays free over the box once it is at the upper edge.
const EDGE: f32 = 12.0;

pub fn name(n: usize) -> String {
    format!("Session {n:05}")
}

/// Somebody with so many sessions, the newest first, of whom every third is settled, and a new tab in front.
pub fn with(many: usize) -> Screen {
    let mut s = begins();
    hears(&mut s, many);
    s
}

pub fn begins() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("agents", |s| s.all(".agents-come").is_empty());
    s
}

/// So many sessions in a project that the engine does not know, and a new tab.
pub fn hears(s: &mut Screen, many: usize) {
    let now = s.window.nova.desk.now();
    let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
    space.rev = 1;
    let mut rows = vec![Row::Workspace(space.clone())];
    for n in 0..many {
        let made = now - n as i64 * 60_000;
        let mut it = Thing::new(ThingId::new(), space.id, Kind::Thread { pick: None }, name(n), made);
        (it.rev, it.settled) = (1, n >= 5 && n % 3 == 0);
        rows.push(Row::Thing(it));
    }
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 1, rows, anew: false }));
    s.key(Key::Char('t'), CTRL);
    s.over_nothing();
    s.run(400.0);
}

pub fn names(s: &Screen) -> Vec<String> {
    s.each(&format!("{PAGE} .goes-first")).into_iter().filter(|it| it.starts_with("Session")).collect()
}

pub fn down(s: &Screen) -> f32 {
    s.window.ui.node(s.one(PAGE)).scroll.y
}

fn to(s: &mut Screen, y: f32) {
    let page = s.one(PAGE);
    s.window.ui.scroll_to(page, 0.0, y, ScrollBehavior::Auto);
    s.run(100.0);
}

pub fn at(s: &mut Screen, what: &str) -> [f32; 4] {
    let it = s.one(what);
    let r = s.window.ui.rect_now(it).raw();
    [r.x, r.y, r.w, r.h]
}

/// The one press for all of them, where not all stand there.
pub fn all_of_them(s: &mut Screen) {
    if let [more] = s.all(".pane.on .fresh .all-sessions")[..] {
        s.press_with(more, PointerButton::Primary);
        s.run(800.0);
    }
}

/// What is in front is closed, and there is a new tab.
fn closes(s: &mut Screen) {
    let front = s.window.nova.desk.tabs().into_iter().find(|it| it.here).expect("a tab in front").id;
    s.window.nova.act(|d| d.close_tab(front));
    s.run(200.0);
    s.key(Key::Char('t'), CTRL);
    s.over_nothing();
    s.run(400.0);
}

fn has_closed_a_page(s: &mut Screen) {
    s.window.nova.act(|d| {
        let new = d.new_tab(nova_desk::Strip::Browser);
        let kind = Kind::Page { url: "https://example.test/news".into(), profile: nova_model::Profile::Mine };
        d.start(new, kind, "News");
    });
    s.run(100.0);
    closes(s);
}

/// How far the box is from the upper edge of its page.
fn over_the_box(s: &mut Screen) -> f32 {
    at(s, ".pane.on .fresh .box")[1] - at(s, PAGE)[1]
}

pub fn has_the_keys(s: &Screen) -> NodeId {
    s.window.ui.focused().expect("something has the keyboard")
}

pub fn is_in_the_box(s: &Screen) -> bool {
    has_the_keys(s) == s.one(&format!("#{}", box_id(s.window.nova.here().unwrap())))
}

#[test]
fn at_rest_there_are_five_and_one_press_for_all() {
    let mut few = with(5);
    let stood = over_the_box(&mut few);
    let mut s = with(40);
    // One was closed. It stands with all the others.
    let first = s.all(&format!("{PAGE} .goes"))[0];
    s.press_with(first, PointerButton::Primary);
    s.run(200.0);
    closes(&mut s);
    assert_eq!(names(&s), (0..5).map(name).collect::<Vec<_>>());
    assert_eq!(s.each(&format!("{PAGE} h3")), ["Continue with"], "nothing else under them");
    assert_eq!(s.each(&format!("{PAGE} .all-sessions")), ["All sessions"]);
    assert_eq!((over_the_box(&mut s), down(&s)), (stood, 0.0), "the box is where it is with five");
}

#[test]
fn who_scrolls_gets_all_of_them_and_the_box_stays_at_the_upper_edge() {
    let mut s = with(40);
    all_of_them(&mut s);
    s.wheel(PAGE, 250.0);
    s.run(300.0);
    assert!((over_the_box(&mut s) - EDGE).abs() < 1.0, "{} over the box", over_the_box(&mut s));
    let (paper, pane) = (at(&mut s, ".pane.on .fresh .box"), at(&mut s, ".pane.on"));
    assert!((paper[1] - pane[1] - EDGE).abs() < 1.5, "no empty head over it: {paper:?} in {pane:?}");
    let all = names(&s);
    assert!(all.len() > 12, "{all:?}");
    let from: usize = all[0]["Session ".len()..].parse().unwrap();
    assert_eq!(all, (from..from + all.len()).map(name).collect::<Vec<_>>(), "the last one first, also what is settled");
    to(&mut s, 1.0e6);
    assert!((over_the_box(&mut s) - EDGE).abs() < 1.0);
    let last = s.all(&format!("{PAGE} .goes")).pop().unwrap();
    let (last, page) = (s.rect(last), at(&mut s, PAGE));
    assert_eq!(names(&s).last(), Some(&name(39)));
    assert!(
        last[1] + last[3] <= page[1] + page[3] - 28.0,
        "the last one stands whole over the fade: {last:?} {page:?}"
    );
    // And back: as it was.
    to(&mut s, 0.0);
    s.run(300.0);
    assert_eq!(names(&s).len(), 5);
}

#[test]
fn a_page_that_was_closed_stands_among_the_sessions_and_in_no_list_of_its_own() {
    // Before the others: in their project the engine would take the page back.
    let mut s = begins();
    has_closed_a_page(&mut s);
    hears(&mut s, 40);
    all_of_them(&mut s);
    to(&mut s, 1.0e6);
    to(&mut s, 1.0e6);
    assert!(s.all(&format!("{PAGE} .closed")).is_empty() && !s.says(PAGE).contains("Recently closed"));
}

#[test]
fn one_types_at_any_moment_and_is_back_where_one_was() {
    for high in [900.0, 440.0] {
        let mut s = with(200);
        s.window.ui.set_viewport(1440.0, high, 1.0);
        s.run(200.0);
        all_of_them(&mut s);
        to(&mut s, 2_000.0);
        let (was, all, over) = (down(&s), names(&s), over_the_box(&mut s));
        assert!(was > 1_500.0 && is_in_the_box(&s), "{was}");
        s.types("why does it wait");
        s.run(200.0);
        let ways = at(&mut s, &format!("{PAGE} .ways"));
        assert_eq!(over_the_box(&mut s), over, "{high}: the box stays");
        let page = at(&mut s, PAGE);
        assert!(ways[1] > page[1] + 80.0 && ways[1] < page[1] + 200.0, "{high}: right under it: {ways:?} {page:?}");
        for _ in 0.."why does it wait".len() {
            s.backspace();
        }
        s.run(200.0);
        assert_eq!((down(&s), names(&s), over_the_box(&mut s)), (was, all, over), "{high}");
    }
}

/// The engine says that this one works now, that it asks, or that it is done. Nothing else about it changes.
pub fn marks(s: &mut Screen, n: usize, mark: Mark) {
    s.window.nova.act(|d| {
        let id = d.threads().iter().chain(d.settled()).copied().find(|id| d.thing(*id).unwrap().name == name(n));
        let mut it = d.thing(id.expect("that session")).unwrap().clone();
        (it.mark, it.rev) = (mark, it.rev + 1);
        d.hear(nova_desk::HERE, Down::Rows { rev: it.rev, rows: vec![Row::Thing(it)], anew: false });
    });
    s.run(300.0);
}

/// Who begins to work goes up under the box, and who is done goes back into the long list. Neither waits until one scrolls.
#[test]
fn whoever_begins_or_ends_stands_there_once() {
    let mut s = with(24);
    all_of_them(&mut s);
    to(&mut s, 200.0);
    let each_once = |s: &Screen, when: &str| {
        let mut all = names(s);
        all.sort();
        assert_eq!(all, (0..24).map(name).collect::<Vec<_>>(), "{when}");
    };
    // All of them are in sight, so none is missing for another reason.
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    s.run(300.0);
    each_once(&s, "at rest");
    let works = Mark::Working { work: nova_model::Work::Run };
    for (n, mark, when) in [
        (10, works, "one from further down begins"),
        (1, works, "one that one could go on with begins"),
        (10, Mark::Seen, "the first of them is done"),
        (14, Mark::Asks, "one asks"),
        (1, Mark::Fresh, "the other is done"),
        (14, Mark::Seen, "it has its answer"),
    ] {
        marks(&mut s, n, mark);
        assert!(!s.all(".further-rows").is_empty(), "one is still down");
        each_once(&s, when);
    }
}

#[test]
fn the_wheel_works_anywhere_on_the_page() {
    let mut s = with(40);
    all_of_them(&mut s);
    let from = down(&s);
    let page = at(&mut s, PAGE);
    let paper = at(&mut s, ".pane.on .fresh .box");
    for (x, y) in [
        (page[0] + 6.0, page[1] + page[3] - 10.0),
        (page[0] + page[2] - 6.0, page[1] + 60.0),
        (paper[0] + 60.0, paper[1] + 20.0),
        (paper[0] + 60.0, paper[1] + paper[3] + 90.0),
    ] {
        to(&mut s, from);
        s.does(stencil_ui::InputEvent::Wheel {
            x,
            y,
            dx: 0.0,
            dy: 120.0,
            precise: true,
            phase: Default::default(),
            momentum: Default::default(),
            mods: PLAIN,
        });
        s.run(100.0);
        assert!(down(&s) > from + 60.0, "at {x} {y}: {} from {from}", down(&s));
    }
}

#[test]
fn the_keys_walk_on_into_the_list_and_escape_goes_to_the_top() {
    let mut s = with(300);
    for n in 0..60 {
        s.key(Key::Down, PLAIN);
        s.run(17.0);
        if n == 5 {
            assert_eq!(has_the_keys(&s), s.one(&format!("{PAGE} .all-sessions")));
            s.key(Key::Enter, PLAIN);
            s.run(100.0);
        }
        let has = has_the_keys(&s);
        assert!(s.window.ui.text_content(has).starts_with(&name(n)), "{n}: {}", s.window.ui.text_content(has));
        let (row, page, paper) = (s.rect(has), at(&mut s, PAGE), at(&mut s, ".pane.on .fresh .box"));
        assert!(row[1] >= paper[1] + paper[3] && row[1] + row[3] <= page[1] + page[3], "{n}: {row:?} is in sight");
    }
    for n in (0..59).rev() {
        s.key(Key::Up, PLAIN);
        s.run(17.0);
        let has = has_the_keys(&s);
        assert!(s.window.ui.text_content(has).starts_with(&name(n)), "{n}: {}", s.window.ui.text_content(has));
        let (row, paper) = (s.rect(has), at(&mut s, ".pane.on .fresh .box"));
        assert!(row[1] >= paper[1] + paper[3], "{n}: {row:?} is not under the box {paper:?}");
    }
    s.key(Key::Up, PLAIN);
    assert!(is_in_the_box(&s));
    // Many between two pictures leave none out.
    (0..12).for_each(|_| s.key(Key::Down, PLAIN));
    s.run(100.0);
    let has = s.window.ui.text_content(has_the_keys(&s));
    assert!(has.starts_with(&name(11)), "{has}");
    s.key(Key::Escape, PLAIN);
    s.run(50.0);
    assert!(is_in_the_box(&s) && down(&s) == 0.0, "{}", down(&s));
    // Out of the box as well, for who came down with the wheel.
    all_of_them(&mut s);
    s.wheel(PAGE, 900.0);
    assert!(down(&s) > 300.0);
    s.key(Key::Escape, PLAIN);
    s.run(50.0);
    assert!(is_in_the_box(&s) && down(&s) == 0.0, "{}", down(&s));
}

/// A row that has the keyboard and is scrolled away has it still.
#[test]
fn who_scrolls_away_from_a_row_keeps_the_keys() {
    let mut s = with(300);
    for key in [Key::Down; 6].into_iter().chain([Key::Enter, Key::Down, Key::Down]) {
        s.key(key, PLAIN);
        s.run(50.0);
    }
    let has = has_the_keys(&s);
    to(&mut s, 6_000.0);
    assert_eq!(has_the_keys(&s), has);
    s.key(Key::Down, PLAIN);
    s.run(50.0);
    assert!(s.window.ui.text_content(has_the_keys(&s)).starts_with(&name(8)));
}

#[test]
fn of_ten_thousand_only_those_in_sight_are_made() {
    let mut s = with(10_000);
    assert_eq!((names(&s).len(), s.all(".further-rows").len()), (5, 0), "at rest there is nothing of them");
    all_of_them(&mut s);
    s.makes_few_rows(PAGE, ".further-rows");
    // The list is put together once, and not for each picture.
    let from = super::MERGED.get();
    for n in 0..20 {
        to(&mut s, 5_000.0 + n as f32 * 70.0);
        s.window.nova.changed(nova_desk::Show::Control);
        s.frame();
    }
    assert_eq!(super::MERGED.get(), from);
    to(&mut s, 0.0);
    s.run(300.0);
    assert!(s.all(".further-rows").is_empty(), "back at the top it is as at rest");
}

/// Over the box nothing passes, and under it and at the lower edge the rows go out softly.
#[test]
fn the_edges_fade() {
    let mut s = with(200);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    all_of_them(&mut s);
    let brightest = |s: &mut Screen, [x, y, w, h]: [f32; 4]| {
        let image = s.image();
        dots(&image, [x, y, w, h]).iter().map(|it| u32::from(it.0[1])).max().unwrap()
    };
    let (mut over, mut under, mut end, mut middle) = (vec![], vec![], vec![], vec![]);
    // Through a whole row, so that its words are once at each of the edges.
    for n in 0..9 {
        to(&mut s, 1_000.0 + n as f32 * 4.0);
        let (page, paper) = (at(&mut s, PAGE), at(&mut s, ".pane.on .fresh .box"));
        let (x, w, low) = (paper[0] + 40.0, 120.0, paper[1] + paper[3]);
        over.push(brightest(&mut s, [x, page[1] + 1.0, w, 8.0]));
        under.push(brightest(&mut s, [x, low + 1.0, w, 5.0]));
        end.push(brightest(&mut s, [x, page[1] + page[3] - 5.0, w, 4.0]));
        middle.push(brightest(&mut s, [x, low + 200.0, w, 36.0]));
    }
    let most = |all: &[u32]| *all.iter().max().unwrap();
    let ground = *over.iter().min().unwrap();
    assert!(most(&over) <= ground + 2, "nothing over the box: {over:?}");
    assert!(most(&middle) > ground + 120, "{middle:?} on {ground}");
    for (what, all) in [("under the box", under), ("at the end", end)] {
        assert!(most(&all) < ground + 60, "{what} the words are nearly gone: {all:?} on {ground}");
    }
}

#[test]
fn in_a_low_or_narrow_pane_the_lists_are_there_and_scroll() {
    for (wide, high) in [(1440.0, 420.0), (480.0, 420.0), (480.0, 800.0)] {
        for many in [4, 40] {
            let mut s = with(many);
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(300.0);
            let stand = names(&s).len();
            assert!(stand <= many.min(5) && (high < 500.0 || stand > 2), "{wide} {high} {many}: {stand}");
            all_of_them(&mut s);
            to(&mut s, 1.0e6);
            let last = s.all(&format!("{PAGE} .goes")).pop().unwrap();
            assert!(s.window.ui.text_content(last).starts_with(&name(many - 1)), "{}", s.window.ui.text_content(last));
            let (last, page) = (s.rect(last), at(&mut s, PAGE));
            assert!(last[1] + last[3] <= page[1] + page[3], "{wide} {high} {many}: {last:?} in {page:?}");
        }
    }
}

#[test]
fn beside_a_talk_it_scrolls_as_well() {
    let mut s = super::tests::beside_a_talk();
    let talk = s.window.nova.desk.tab().unwrap().views().into_iter().find_map(|it| match it {
        nova_desk::View::Thing(it) => Some(it),
        _ => None,
    });
    super::tests::runs(&mut s, talk.unwrap(), &super::tests::FIVE);
    s.window.ui.set_viewport(1440.0, 420.0, 1.0);
    s.run(400.0);
    let page = s.all(".fresh .dock").pop().unwrap();
    let last = s.all(".in-side ~ .sites .site").pop().unwrap();
    let ([_, y, _, h], room) = (s.rect(last), s.rect(page));
    assert!(y + h > room[1] + room[3], "it does not fit: {y} {h} {room:?}");
    s.window.ui.scroll_to(page, 0.0, 1.0e6, ScrollBehavior::Auto);
    s.run(200.0);
    let ([_, y, _, h], paper) = (s.rect(last), s.all(".fresh .box").pop().unwrap());
    let paper = s.window.ui.rect_now(paper).raw();
    assert!(y + h <= room[1] + room[3] && (paper.y - room[1] - EDGE).abs() < 1.0, "{y} {h} {paper:?} {room:?}");
}

/// The first message goes out from anywhere on the page, and the talk stands as always.
#[test]
fn what_is_sent_from_further_down_begins_a_talk_as_always() {
    let ends = |scrolls: bool| {
        let mut s = Screen::new();
        for n in 0..8 {
            s.key(Key::Char('t'), CTRL);
            s.say(&format!("say Number {n}"));
            s.until("an answer", |s| s.says(".answer").contains(&format!("Number {n}")));
        }
        for tab in s.window.nova.desk.tabs().into_iter().map(|it| it.id).collect::<Vec<_>>() {
            s.window.nova.act(|d| d.close_tab(tab));
        }
        s.key(Key::Char('t'), CTRL);
        s.run(400.0);
        if scrolls {
            all_of_them(&mut s);
            s.wheel(PAGE, 900.0);
            assert!(down(&s) > 60.0);
        }
        s.say("say Hello");
        s.until("an answer", |s| s.says(".answer").contains("Hello"));
        // Its foot has more room once it is over, and with quick pictures the engine is not that far yet.
        s.until("what it took stands under it", |s| !s.all(".pane.on .row-told").is_empty());
        s.run(600.0);
        [".pane.on .box", ".pane.on .answer"].map(|it| at(&mut s, it))
    };
    assert_eq!(ends(true), ends(false));
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: at rest, in the middle and at the end, on both grounds, and the scroll
/// itself as 120 pictures for each second.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_new_tab_that_scrolls() {
    let mut s = begins();
    has_closed_a_page(&mut s);
    hears(&mut s, 60);
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", ground));
        for (wide, high) in [(480.0, 800.0), (900.0, 800.0), (1440.0, 900.0), (1440.0, 420.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            for (y, what) in [(0.0, "rest"), (900.0, "middle"), (1.0e6, "end")] {
                if y > 0.0 {
                    all_of_them(&mut s);
                }
                (0..3).for_each(|_| to(&mut s, y));
                s.run(300.0);
                s.shot(&format!("new-{ground}-{wide}x{high}-{what}"));
            }
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn film_of_a_new_tab_that_scrolls() {
    let mut s = with(60);
    s.window.ui.set_viewport(860.0, 700.0, 2.0);
    s.window.rate.screen = 120.0;
    s.run(300.0);
    all_of_them(&mut s);
    // Two fingers: a push that runs out, one more, and back to the top.
    let mut n = 0;
    let mut push = |s: &mut Screen, first: f32| {
        let mut speed = first;
        for _ in 0..110 {
            let (x, y) = (430.0, 500.0);
            if speed.abs() > 0.3 {
                s.does(stencil_ui::InputEvent::Wheel {
                    x,
                    y,
                    dx: 0.0,
                    dy: speed,
                    precise: true,
                    phase: Default::default(),
                    momentum: Default::default(),
                    mods: PLAIN,
                });
            }
            speed *= 0.955;
            s.run(1_000.0 / 120.0);
            s.shot(&format!("new-scroll-{n:04}"));
            n += 1;
        }
    };
    push(&mut s, 14.0);
    push(&mut s, 34.0);
    push(&mut s, -60.0);
}

/// Two thousand sessions, forty of them at work, in the list at the left and under the box of a new tab.
fn two_thousand() -> (Screen, Vec<Thing>) {
    let mut s = begins();
    let now = s.window.nova.desk.now();
    let space = Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), "Shop".into(), None, now) };
    let all: Vec<_> = (0..2_000)
        .map(|n| {
            let made = now - n as i64 * 60_000;
            let mark = if n % 50 == 0 { Mark::Working { work: Work::Run } } else { Mark::Seen };
            let group = Some("All helpers".into());
            let kind = Kind::Thread { pick: None };
            Thing { rev: 1, mark, group, ..Thing::new(ThingId::new(), space.id, kind, name(n), made) }
        })
        .collect();
    let rows = std::iter::once(Row::Workspace(space)).chain(all.iter().cloned().map(Row::Thing)).collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 1, rows, anew: false }));
    s.key(Key::Char('t'), CTRL);
    super::going::pretends(&mut s.window.nova, vec![]);
    s.over_nothing();
    s.run(400.0);
    if s.all(".list .session").len() < 5 {
        s.press(".head.group");
        s.over_nothing();
    }
    // Some seconds after its start a window looks once how far the set up is, and draws for that.
    s.run(4_000.0);
    (s, all)
}

/// It counted them for each picture, also while one scrolled the list beside it: a third of all that the window did then.
#[test]
fn a_new_tab_counts_its_sessions_once_and_not_for_each_picture_of_the_list() {
    let (mut s, _) = two_thousand();
    assert!(s.all(".list .session").len() > 5 && !s.all(".pane.on .fresh .now-on .goes").is_empty());
    let (list, from) = (s.one(".list"), super::COUNTED.get());
    for _ in 0..30 {
        s.wheel(".list", 90.0);
    }
    assert!(s.window.ui.node(list).scroll.y > 1_000.0, "the list went down");
    assert_eq!(super::COUNTED.get() - from, 0, "thirty turns of the wheel over the list");
}

/// Who begins, ends, is put away or is new there counts in the next picture.
#[test]
fn a_new_tab_knows_in_the_next_picture_who_began_who_ended_and_who_is_new() {
    let (mut s, mut all) = two_thousand();
    let new = s.window.nova.here().unwrap();
    let sees = |s: &Screen| {
        let it = s.one(".pane.on .fresh .others");
        *s.window.ui.state::<super::Wanted>(it).unwrap()
    };
    let more = |s: &Screen| s.says(".pane.on .fresh .now-on-more");
    let was = sees(&s);
    assert_eq!((was.now, was.others, was.lately), (40, 1_960, 5));
    let says = more(&s);
    let mut rev = 1;
    let mut hears = |s: &mut Screen, it: &mut Thing| {
        (rev, it.rev) = (rev + 1, rev + 1);
        let rows = vec![Row::Thing(it.clone())];
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
        s.frame();
        let now = sees(s);
        assert_eq!(now, super::Wanted::of(&s.window.nova, new), "as it is now");
        (now.now, now.others)
    };
    all[7].mark = Mark::Working { work: Work::Run };
    assert_eq!(hears(&mut s, &mut all[7]), (41, 1_959), "one begins");
    assert_ne!(more(&s), says, "and the page says so");
    all[7].mark = Mark::Seen;
    assert_eq!(hears(&mut s, &mut all[7]), (40, 1_960), "it ends");
    assert_eq!(more(&s), says);
    all[8].settled = true;
    assert_eq!(hears(&mut s, &mut all[8]), (40, 1_960), "one that is settled is still among all the others");
    let mut one = Thing { id: ThingId::new(), name: "The newest".into(), made: all[0].made + 1, ..all[7].clone() };
    one.touched = one.made;
    assert_eq!(hears(&mut s, &mut one), (40, 1_961), "one is new");
    assert!(s.says(".pane.on .fresh .lasts").contains("The newest"));
}
