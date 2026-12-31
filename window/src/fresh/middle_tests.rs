//! Decided 116: the box of a new tab stands in the middle, and under it only as many as fit there.

use nova_model::{Down, Kind, Mark, Row, Thing, ThingId, Work, Workspace, WorkspaceId};
use stencil_ui::{Key, NodeId};

use super::down_tests::{
    PAGE, PLAIN, all_of_them, at, begins, down, has_the_keys, hears, is_in_the_box, marks, name, names, with,
};
use crate::tests::Screen;

const BOX: &str = ".pane.on .fresh .box";
const MORE: &str = ".pane.on .fresh .all-sessions";
const WORKS: Mark = Mark::Working { work: Work::Run };

/// How far the middle of the box is from the middle of its page.
fn beside_the_middle(s: &mut Screen) -> f32 {
    let (page, paper) = (at(s, PAGE), at(s, BOX));
    paper[1] + paper[3] / 2.0 - page[1] - page[3] / 2.0
}

fn low_end(s: &mut Screen, it: NodeId) -> f32 {
    let r = s.rect(it);
    r[1] + r[3]
}

/// What stands under the box ends over the fade at the foot of the page.
fn all_fits(s: &mut Screen, when: &str) {
    let page = at(s, PAGE);
    for it in s.all(&format!("{PAGE} :is(.goes, .kind, .now-on-more, .all-sessions)")) {
        let low = low_end(s, it);
        assert!(
            low <= page[1] + page[3] - 28.0 + 0.5,
            "{when}: {} ends at {low} in {page:?}",
            s.window.ui.text_content(it)
        );
    }
}

fn sizes(s: &mut Screen, (wide, high): (f32, f32)) {
    s.window.ui.set_viewport(wide, high, 1.0);
    s.run(300.0);
}

#[test]
fn the_box_stands_in_the_middle_of_its_page() {
    for many in [0, 2, 40] {
        let mut s = with(many);
        for size in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0), (1920.0, 1200.0)] {
            sizes(&mut s, size);
            let off = beside_the_middle(&mut s);
            assert!(off.abs() < 1.0, "{many} at {size:?}: {off} beside the middle");
        }
    }
}

/// Also with large letters, and beside a talk, where its page is only half of the window.
#[test]
fn it_is_the_middle_with_large_letters_and_beside_a_talk() {
    let mut s = with(40);
    for size in ["90", "125", "150"] {
        s.window.nova.act(|d| _ = d.set("size", size));
        sizes(&mut s, (1440.0, 900.0));
        let off = beside_the_middle(&mut s);
        assert!(off.abs() < 1.0 || size == "150" && off < 0.0, "{size}: {off}");
        all_fits(&mut s, size);
    }
    let mut s = super::tests::beside_a_talk();
    sizes(&mut s, (1440.0, 900.0));
    let (page, paper) = (s.all(".fresh .dock").pop().unwrap(), s.all(".fresh .box").pop().unwrap());
    let (page, paper) = (s.rect(page), s.rect(paper));
    let off = paper[1] + paper[3] / 2.0 - page[1] - page[3] / 2.0;
    assert!(off.abs() < 1.0, "{off} beside a talk");
}

/// Up to three stand in one column, so their names have all the width. From the fourth on there are two, without a hole.
#[test]
fn three_at_work_stand_in_one_column_and_four_in_two() {
    let mut s = with(40);
    let columns = |s: &Screen| {
        let each = s.all(&format!("{PAGE} .now-on-column"));
        each.into_iter().map(|it| s.window.ui.query_all_in(it, ".goes").unwrap().len()).collect::<Vec<_>>()
    };
    for (n, want) in [(10, vec![1]), (11, vec![2]), (12, vec![3]), (13, vec![2, 2]), (14, vec![3, 2])] {
        marks(&mut s, n, WORKS);
        assert_eq!(columns(&s), want, "{} at work", n - 9);
        all_fits(&mut s, &format!("{} at work", n - 9));
    }
}

/// The place for what is left to set up: it ends 24 over the box, and whatever comes, folds or goes there, the box stays.
#[test]
fn what_stands_in_the_place_over_the_box_does_not_move_it() {
    let mut s = with(40);
    for size in [(1440.0, 900.0), (480.0, 800.0), (860.0, 700.0)] {
        sizes(&mut s, size);
        let stood = at(&mut s, BOX);
        let place = s.one(".pane.on .fresh .over-new");
        for high in [180.0, 32.0, 0.0] {
            s.window.ui.set_style(place, &format!("height: {high}px"));
            s.run(100.0);
            let (now, over) = (at(&mut s, BOX), s.rect(place));
            assert_eq!(now, stood, "{high} over it at {size:?}");
            assert!(high == 0.0 || (stood[1] - over[1] - over[3] - 24.0).abs() < 1.0, "{over:?} over {stood:?}");
        }
        s.window.ui.set_style(place, "");
    }
}

/// With less motion the box is at its edge with the next picture, and what one writes there stays when one goes back.
#[test]
fn all_sessions_come_at_once_with_less_motion_and_the_words_stay() {
    let mut s = with(40);
    s.window.ui.reduced_motion = true;
    s.press(MORE);
    s.run(34.0);
    assert!((at(&mut s, BOX)[1] - at(&mut s, PAGE)[1] - 12.0).abs() < 1.0);
    s.types("why does it wait");
    s.wheel(PAGE, -4_000.0);
    s.run(300.0);
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "why does it wait");
}

/// What comes or goes over the box or under it, and what one writes, moves its upper edge nowhere.
#[test]
fn nothing_that_comes_moves_the_box() {
    let mut s = with(40);
    let stood = at(&mut s, BOX);
    for n in [3, 7, 12] {
        marks(&mut s, n, WORKS);
        assert_eq!(at(&mut s, BOX), stood, "{n} works");
    }
    s.types("one\ntwo\nthree\nfour");
    s.run(200.0);
    let now = at(&mut s, BOX);
    assert!((now[1] - stood[1]).abs() < 0.5 && now[3] > stood[3], "it grows downwards: {stood:?} {now:?}");
}

#[test]
fn only_so_many_stand_there_as_fit_and_never_more_than_five() {
    let mut s = with(40);
    for (size, least) in
        [((1440.0, 900.0), 5), ((860.0, 700.0), 3), ((480.0, 800.0), 3), ((1440.0, 620.0), 3), ((480.0, 400.0), 0)]
    {
        sizes(&mut s, size);
        let all = names(&s);
        assert!((least..=5).contains(&all.len()), "{size:?}: {all:?}");
        assert_eq!(all, (0..all.len()).map(name).collect::<Vec<_>>());
        assert_eq!(s.each(MORE), ["All sessions"], "{size:?}");
        all_fits(&mut s, &format!("{size:?}"));
    }
}

/// Who works takes room, and the others give it: three to go on with stay as long as they can.
#[test]
fn those_at_work_and_those_to_go_on_with_share_the_room() {
    for size in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0), (1440.0, 420.0)] {
        let mut s = with(40);
        sizes(&mut s, size);
        for n in 10..22 {
            marks(&mut s, n, WORKS);
        }
        s.over_nothing();
        s.run(300.0);
        all_fits(&mut s, &format!("{size:?} with twelve at work"));
        assert!(!s.all(&format!("{PAGE} .now-on .goes")).is_empty(), "{size:?}: who works is seen");
        assert_eq!(s.all(MORE).len(), 1, "{size:?}");
    }
}

/// "1 more" takes as much room as that one.
#[test]
fn nowhere_does_it_say_that_there_is_one_more() {
    let mut s = with(40);
    for n in 10..13 {
        marks(&mut s, n, WORKS);
    }
    for size in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0), (480.0, 700.0)] {
        sizes(&mut s, size);
        assert_eq!((s.all(&format!("{PAGE} .now-on .goes")).len(), s.all(".now-on-more").len()), (3, 0), "{size:?}");
        all_fits(&mut s, &format!("{size:?}"));
    }
}

/// With nothing more to see there is no way to it.
#[test]
fn with_few_there_is_nothing_to_press_for_more() {
    let mut s = with(3);
    assert_eq!((names(&s).len(), s.all(MORE).len()), (3, 0));
}

#[test]
fn the_wheel_rolls_nothing_behind_the_box_until_one_wants_all() {
    let mut s = with(40);
    let stood = at(&mut s, BOX);
    s.wheel(PAGE, 600.0);
    s.run(300.0);
    assert_eq!((down(&s), at(&mut s, BOX), names(&s).len()), (0.0, stood, 5));
    s.press(MORE);
    s.run(800.0);
    let (page, paper) = (at(&mut s, PAGE), at(&mut s, BOX));
    assert!((paper[1] - page[1] - 12.0).abs() < 1.0, "the box makes room: {paper:?} in {page:?}");
    assert!(names(&s).len() > 12 && s.all(MORE).is_empty(), "{:?}", names(&s));
    assert!(is_in_the_box(&s), "one can write at once");
    // Back at the top it is as it was.
    s.wheel(PAGE, -4_000.0);
    s.run(400.0);
    assert_eq!((down(&s), at(&mut s, BOX), names(&s).len(), s.all(MORE).len()), (0.0, stood, 5, 1));
}

#[test]
fn the_keys_reach_all_of_them_and_escape_brings_the_few_back() {
    let mut s = with(40);
    for _ in 0..6 {
        s.key(Key::Down, PLAIN);
        s.run(17.0);
    }
    assert_eq!(has_the_keys(&s), s.one(MORE), "after the last of the few");
    s.key(Key::Enter, PLAIN);
    s.run(800.0);
    let has = s.window.ui.text_content(has_the_keys(&s));
    assert!(has.starts_with(&name(5)), "it goes on where one was: {has}");
    s.key(Key::Escape, PLAIN);
    s.run(400.0);
    assert!(is_in_the_box(&s) && down(&s) == 0.0 && names(&s).len() == 5);
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`: quiet, with some at work and with many, and all of them after the press.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_box_in_the_middle() {
    let mut s = begins();
    hears(&mut s, 40);
    for (what, works) in [("quiet", 0..0), ("some", 10..13), ("many", 13..22)] {
        works.for_each(|n| marks(&mut s, n, WORKS));
        for ground in ["night", "black"] {
            s.window.nova.act(|d| d.set("frame", ground));
            for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0), (1440.0, 420.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.over_nothing();
                s.run(500.0);
                s.shot(&format!("middle-{what}-{ground}-{wide}x{high}"));
            }
        }
    }
    for (size, wide) in [("125", 1440.0), ("125", 860.0)] {
        s.window.nova.act(|d| _ = d.set("size", size));
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(500.0);
        s.shot(&format!("middle-large-black-{wide}x900"));
    }
    s.window.nova.act(|d| _ = d.set("size", "100"));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    // What stands under it while one writes, and for a page.
    s.types("why does it wait");
    s.run(400.0);
    s.shot("middle-types-black-1440x900");
    "why does it wait".chars().for_each(|_| _ = s.backspace());
    s.run(200.0);
    all_of_them(&mut s);
    s.run(800.0);
    s.shot("middle-all-black-1440x900");
}

/// The same with the names of real work, for somebody who sees it for the first time.
#[test]
#[ignore = "pictures to look at"]
fn picture_of_a_new_tab_with_real_names() {
    let mut s = crate::six::with("claude");
    let names = [
        ("Receipt one cent off", "Till"),
        ("Prices for the market", "Till"),
        ("A page for the tea of the month", "Tea page"),
        ("Labels for the lids", "Tea page"),
        ("Tide table for April", "Harbour"),
        ("Berth in May", "Harbour"),
        ("A sign for the door", "Tea page"),
        ("Till on one page", "Till"),
    ];
    let now = s.window.nova.desk.now();
    let space = |name: &str| Workspace { rev: 1, ..Workspace::new(WorkspaceId::new(), name.into(), None, now) };
    let spaces = ["Till", "Tea page", "Harbour"].map(space);
    let mut rows: Vec<_> = spaces.iter().cloned().map(Row::Workspace).collect();
    for (n, (name, of)) in names.into_iter().enumerate() {
        let space = spaces.iter().find(|it| it.name == of).expect("its project").id;
        let made = now - [4, 26, 71, 190, 340, 1_500, 1_620, 2_900][n] * 60_000;
        rows.push(Row::Thing(Thing {
            rev: 1,
            ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), made)
        }));
    }
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 1, rows, anew: false }));
    // The first ideas stand there until some work was begun.
    s.over_nothing();
    for ground in ["black", "night"] {
        s.window.nova.act(|d| d.set("frame", ground));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("names-{ground}-{wide}x{high}"));
        }
    }
}

/// The list of models has more to show than fits under a box in the middle, so it lies over it and is whole.
#[test]
#[ignore = "pictures to look at"]
fn picture_of_the_models_of_a_new_tab() {
    let mut s = crate::six::with("claude");
    s.over_nothing();
    for (wide, high) in [(1440.0, 900.0), (1920.0, 1200.0), (480.0, 800.0)] {
        s.window.nova.act(|d| d.set("frame", "black"));
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        s.press(".model");
        s.run(600.0);
        s.shot(&format!("models-black-{wide}x{high}"));
        s.key(Key::Escape, PLAIN);
        s.run(300.0);
    }
}
