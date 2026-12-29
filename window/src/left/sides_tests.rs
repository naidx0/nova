//! Whole, slim and gone: one movement, and what is in the panes is laid out once for it.

use stencil_ui::{InputEvent, Key, Modifiers};

use crate::panes::SLIM;
use crate::tests::Screen;

const LIST: Modifiers = Modifiers { primary: true, shift: false, alt: false, secondary: false, alt_right: false };
const ALONE: Modifiers = Modifiers { shift: true, ..LIST };

fn wide() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s
}

fn points(s: &mut Screen, x: f32, y: f32, ms: f32) {
    s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
    s.run(ms.into());
}

fn down(s: &mut Screen, key: Key, mods: Modifiers) {
    s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
}

/// Each picture after a key: where one sees the pane begin and end, and how large this is.
fn way(s: &mut Screen, what: &str, pictures: usize) -> Vec<([f32; 2], [f32; 2])> {
    (0..pictures)
        .map(|_| {
            s.frame();
            let (pane, it) = (s.seen(s.one(".pane.on")), s.rect(s.one(what)));
            ([pane[0], pane[0] + pane[2]], [it[2], it[3]])
        })
        .collect()
}

fn sizes(way: &[([f32; 2], [f32; 2])]) -> Vec<[f32; 2]> {
    let mut all: Vec<_> = way.iter().map(|it| it.1).collect();
    all.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.6);
    all
}

#[test]
fn a_page_gets_its_new_size_once_while_the_list_goes_and_comes() {
    let mut s = wide();
    crate::pages::tests::page(&mut s);
    s.run(400.0);
    let whole = s.rect(s.one(".pane.on"))[0];
    for (key, mods, to) in [
        (Key::Char('b'), LIST, SLIM),
        (Key::Char('b'), LIST, whole),
        (Key::Enter, ALONE, 8.0),
        (Key::Enter, ALONE, whole),
    ] {
        let (from, had) = (s.rect(s.one(".pane.on"))[0], s.rect(s.one(".page-lies")));
        down(&mut s, key, mods);
        let way = way(&mut s, ".page-lies", 20);
        let edges: Vec<_> = way.iter().map(|it| it.0[0]).collect();
        assert!((edges.last().unwrap() - to).abs() < 0.6, "{from} to {to}: {edges:?}");
        let off = edges.iter().filter(|it| (**it - from).abs() > 1.0 && (**it - to).abs() > 1.0).count();
        assert!((4..=11).contains(&off), "one movement of 160 ms: {edges:?}");
        assert!(edges.windows(2).all(|it| (it[1] - it[0]) * (to - from) >= 0.0), "one way: {edges:?}");
        assert!(way.iter().all(|it| (it.0[1] - way[0].0[1]).abs() < 0.6), "its right edge stays");
        // Larger at once, and smaller at the end.
        let (all, now) = (sizes(&way), s.rect(s.one(".page-lies")));
        assert!(all.len() <= 2 && (now[2] - had[2] - from + to).abs() < 0.6, "{from} to {to}: {all:?}");
        assert!(all[0][0] >= had[2].max(now[2]) - 0.6, "nothing is bare on the way: {all:?}");
    }
}

/// The engine draws a page itself, and only as much of it as the kit says. On the way that ends where its pane does.
#[test]
fn a_live_page_is_seen_only_within_its_pane_while_that_goes() {
    let mut s = wide();
    crate::pages::tests::page(&mut s);
    let node = s.one(".page-lies");
    s.window.ui.native_slot_or_embed(node, || Box::new(crate::pages::tests::Lies));
    s.run(400.0);
    for _ in 0..2 {
        down(&mut s, Key::Char('b'), LIST);
        let mut cut = 0;
        for _ in 0..20 {
            s.frame();
            let [left, _, wide, _] = s.seen(s.one(".pane.on"));
            let (mut layers, mut above) = (vec![], vec![]);
            s.window.ui.native_layers(&mut layers, &mut above);
            let it = layers.iter().find(|it| it.node == node).expect("the page");
            let seen = it.clip.or(it.rect).expect("it is seen");
            assert!(seen.x >= left - 1.0 && seen.right() <= left + wide + 1.0, "{seen:?} in {left} and {wide}");
            cut += usize::from(it.clip.is_some());
        }
        assert!(cut > 2, "the pane cuts it on the way");
    }
}

#[test]
fn turned_round_half_way_it_goes_on_from_there() {
    let mut s = wide();
    crate::pages::tests::page(&mut s);
    s.run(400.0);
    let whole = s.rect(s.one(".pane.on"))[0];
    down(&mut s, Key::Char('b'), LIST);
    let gone = way(&mut s, ".page-lies", 3).last().unwrap().0[0];
    down(&mut s, Key::Char('b'), LIST);
    let back = way(&mut s, ".page-lies", 20);
    assert!(
        gone < whole - 20.0 && (back[0].0[0] - gone).abs() < 130.0 && back[0].0[0] >= gone - 1.0,
        "{gone}, then {:?}",
        back[0].0
    );
    assert!(sizes(&back).len() <= 2 && (back[19].0[0] - whole).abs() < 0.6, "{:?}", sizes(&back));
}

#[test]
fn a_pane_alone_has_the_list_at_the_edge_and_all_of_it_comes_back() {
    let mut s = wide();
    s.types("Half a sentence");
    s.press("#new-tab");
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    s.key(Key::Enter, ALONE);
    s.run(300.0);
    let list = |s: &mut Screen| s.rect(s.one(".left"))[2];
    assert_eq!(
        (list(&mut s), s.rect(s.one(".pane"))[0], s.all(".tab").len() > 1),
        (0.0, 8.0, true),
        "only it, and the tabs"
    );
    points(&mut s, 2.0, 400.0, 120.0);
    assert_eq!(list(&mut s), 0.0, "not while it only passes");
    points(&mut s, 2.0, 401.0, 160.0);
    let (now, pane, strip) = (
        list(&mut s),
        s.rect(s.one(".pane"))[0],
        s.all(".rim-list").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>(),
    );
    assert!(
        now > 200.0 && pane == 8.0,
        "over it, which stays where it is: {now} {pane} {strip:?} {:?}",
        s.window.ui.attr(s.one(".window"), "class").and_then(|it| it.text())
    );
    s.run(1500.0);
    assert!(list(&mut s) > 200.0, "it stays while the pointer rests at the edge, which is under it now");
    points(&mut s, 100.0, 400.0, 400.0);
    assert!(list(&mut s) > 200.0, "it stays under the pointer");
    let typed = s.window.ui.focused().is_some_and(|it| s.window.ui.matches(it, ".field, textarea"));
    assert!(typed, "the keyboard stays where one writes");
    points(&mut s, 800.0, 400.0, 200.0);
    assert_eq!(list(&mut s), 0.0);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(list(&mut s) > 200.0 && !s.window.nova.large());
}

#[test]
fn the_whole_screen_takes_nothing_away_and_a_pane_alone_there_the_tabs_too() {
    let mut s = wide();
    s.press("#new-tab");
    points(&mut s, 800.0, 400.0, 100.0);
    s.window.nova.screen = true;
    s.window.nova.changed(nova_desk::Show::Tabs);
    s.run(300.0);
    let top = |s: &mut Screen| {
        let it = s.rect(s.one(".top"));
        it[1] + it[3]
    };
    assert!(top(&mut s) > 40.0 && s.rect(s.one(".left"))[2] > 200.0, "more room, and all of it is there");
    points(&mut s, 800.0, 2.0, 400.0);
    assert!(s.rect(s.one(".pane"))[1] > 40.0 && s.rect(s.one(".left"))[2] > 200.0);
    points(&mut s, 800.0, 400.0, 100.0);
    s.key(Key::Enter, ALONE);
    s.run(300.0);
    assert!(top(&mut s) <= 0.0 && s.rect(s.one(".pane"))[1] <= 8.0 && s.rect(s.one(".left"))[2] == 0.0);
    points(&mut s, 800.0, 2.0, 400.0);
    assert!(top(&mut s) > 40.0);
    points(&mut s, 800.0, 30.0, 300.0);
    assert!(top(&mut s) > 40.0, "one can press a tab there");
    points(&mut s, 800.0, 400.0, 400.0);
    assert!(top(&mut s) <= 0.0);
    points(&mut s, 2.0, 400.0, 400.0);
    assert!(s.rect(s.one(".left"))[2] > 200.0 && top(&mut s) <= 0.0, "each edge has its own");
    points(&mut s, 800.0, 400.0, 400.0);
    s.window.nova.screen = false;
    s.window.nova.changed(nova_desk::Show::Tabs);
    points(&mut s, 800.0, 401.0, 300.0);
    assert!(top(&mut s) > 40.0 && s.rect(s.one(".left"))[2] == 0.0, "back in the window it is still alone");
    points(&mut s, 2.0, 400.0, 400.0);
    assert!(s.rect(s.one(".left"))[2] > 200.0, "and the list is still at the edge");
    points(&mut s, 800.0, 400.0, 400.0);
    s.key(Key::Enter, ALONE);
    s.run(300.0);
    assert!(top(&mut s) > 40.0 && s.rect(s.one(".left"))[2] > 200.0);
}

/// In the whole screen the row on top comes over the pane. Only what is drawn moves: it was laid out anew for every picture.
#[test]
fn the_row_on_top_comes_and_goes_in_one_layout_and_only_gets_slower() {
    let mut s = wide();
    s.window.nova.screen = true;
    s.window.nova.changed(nova_desk::Show::Tabs);
    s.key(Key::Enter, ALONE);
    s.run(400.0);
    for (y, comes) in [(2.0, true), (400.0, false)] {
        // By key nothing moves, and that was one.
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        points(&mut s, 800.0, y, 0.0);
        let mut far = vec![];
        for _ in 0..80 {
            let it = s.moment();
            let top = s.rect(s.one(".top"));
            far.push((top[1], it.laid));
        }
        let begins = far.windows(2).position(|two| two[0].0 != two[1].0).expect("it moves");
        let way: Vec<_> = far[begins..].windows(2).map(|two| two[1].0 - two[0].0).take_while(|it| *it != 0.0).collect();
        assert!(way.len() > 5, "it goes in many pictures: {far:?}");
        assert!(way.iter().all(|it| (*it > 0.0) == comes), "it never turns: {way:?}");
        assert!(way[1..].windows(2).all(|two| two[1].abs() <= two[0].abs() + 0.1), "it only gets slower: {way:?}");
        let laid: Vec<_> = far[begins + 2..begins + way.len()].iter().map(|it| it.1).collect();
        assert!(laid.iter().all(|it| *it == 0), "nothing is laid out on the way: {laid:?}");
        s.run(200.0);
    }
}

/// `NOVA_PICTURES=<folder>`: the row on top on its way in the whole screen, 120 pictures a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_row_on_top() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let folder = folder.join("row");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = wide();
    s.window.ui.set_viewport(860.0, 560.0, 2.0);
    s.window.nova.screen = true;
    s.window.nova.changed(nova_desk::Show::Tabs);
    s.key(Key::Enter, ALONE);
    s.run(400.0);
    let mut n = 0;
    for y in [2.0, 400.0, 2.0, 400.0] {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        points(&mut s, 500.0, y, 0.0);
        for _ in 0..48 {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    }
}
