use nova_desk::{Command, Strip, View};
use nova_model::{Down, Kind, Mark, Profile, Row, Thing, ThingId, Work};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use crate::tests::Screen;

/// So many sessions, each in its tab.
fn many(s: &mut Screen, count: usize) {
    s.say("say Session number 0 of a long row");
    many_more(s, count - 1);
}

fn many_more(s: &mut Screen, count: usize) {
    let before = s.window.nova.desk.tabs().len();
    for n in before..before + count {
        s.press("#new-tab");
        s.say(&format!("say Session number {n} of a long row"));
        s.until("it is there", |s| s.window.nova.desk.tabs().len() == n + 1);
    }
    // Each is a program that starts, so on a busy computer forty take their time. None may hang.
    while let left @ 1.. = s.window.nova.desk.running().len() {
        s.until("one more rests", |s| s.window.nova.desk.running().len() < left);
    }
    s.run(64.0);
}

/// A window with so much room for its tabs. Elsewhere than on a Mac our three buttons stand behind them.
fn sized(s: &mut Screen, wide: f32, high: f32) {
    s.window.ui.set_viewport(wide + if cfg!(target_os = "macos") { 0.0 } else { 3.0 * 46.0 }, high, 1.0);
}

fn order(s: &Screen) -> Vec<u64> {
    s.window.nova.desk.tabs().iter().map(|t| t.id).collect()
}

/// Wherever one begins, by its cross or with the middle button: each press closes one, also when the next press is there
/// before the next tab is. Of the last ones those before them take the room, and the cross of the next is there too.
#[test]
fn five_are_closed_with_five_presses_in_one_place() {
    use PointerButton::{Auxiliary, Primary};
    for (button, at, count, rests) in [
        (Primary, 2, 9, false),
        (Auxiliary, 2, 9, false),
        (Primary, 8, 9, false),
        (Auxiliary, 3, 24, false),
        // Behind the last that has room comes the next out of the list.
        (Primary, 3, 24, true),
        (Primary, 23, 24, true),
    ] {
        let mut s = Screen::new();
        many(&mut s, count);
        // Not wider: a tab is 200 at most, so five that are left would not reach to where the ninth ended.
        sized(
            &mut s,
            if count == 24 {
                1440.0
            } else if button == Primary && at == 2 {
                1850.0
            } else {
                1240.0
            },
            700.0,
        );
        s.run(300.0);
        if rests {
            s.window.nova.act(|d| d.go_tab(d.tabs()[at].id));
            s.run(200.0);
        }
        let tab = s.all(".tab")[at.min(s.all(".tab").len() - 1)];
        s.over(tab);
        s.run(200.0);
        let was = order(&s);
        let cross = s.part(tab, ".cross");
        let (x, y) = if button == Primary { s.middle(cross) } else { s.middle(tab) };
        let (pointer, mods) = (Default::default(), Modifiers::default());
        let before = rects(&mut s);
        for n in 1..=5 {
            s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
            s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
            s.run(if rests { 200.0 } else { 16.0 });
            let last = at + 1 == count;
            let gone = if last { at + 1 - n..count } else { at..at + n };
            let left: Vec<_> = was.iter().enumerate().filter(|(at, _)| !gone.contains(at)).map(|(_, id)| *id).collect();
            assert_eq!(order(&s), left, "press {n} of {button:?} on tab {at} of {count}");
            assert!(!rests || last || rects(&mut s)[..at] == before[..at], "and nothing before it moves");
            if rests {
                let comes = s.all(".tab")[at.min(rects(&mut s).len() - 1)];
                let cross = s.part(comes, ".cross");
                let [left, _, wide, _] = s.rect(cross);
                assert!(
                    (left..left + wide).contains(&x),
                    "press {n} on tab {at}: the cross at {left} is where the last one was, {x}"
                );
            }
        }
        let d = &s.window.nova.desk;
        assert_eq!((d.threads().len(), d.settled().len()), (5, 0), "all five go on, in no tab");
    }
}

/// At 860 with everything twice as large there was only a cross for the one in front, beside free room.
#[test]
fn the_one_in_front_says_its_name_as_long_as_one_fits() {
    let mut s = Screen::new();
    many(&mut s, 5);
    for wide in [600.0, 460.0, 430.0] {
        sized(&mut s, wide, 700.0);
        s.run(300.0);
        let name = s.one(".tab.on .fades");
        assert!(s.rect(name)[2] >= 30.0 && !s.window.ui.text_content(name).is_empty(), "no name at {wide}");
        assert!(rects(&mut s).iter().all(|it| it[2] >= 71.9), "a sign beside a name at {wide}");
    }
}

/// With the buttons of Windows and large letters three signs stood there, and none said where one is.
#[test]
fn the_one_in_front_says_its_name_also_where_it_stands_alone() {
    let mut s = Screen::new();
    super::AS_ON_WINDOWS.set(true);
    many(&mut s, 6);
    let mut alone = 0;
    for wide in (400..=900).rev().step_by(10) {
        s.window.ui.set_viewport(wide as f32, 700.0, 1.0);
        s.run(200.0);
        let (tabs, hold) = (s.one("#tabs"), s.one("#hold"));
        let room = s.rect(tabs)[2] + s.rect(hold)[2] - super::HOLD;
        let (all, name) = (rects(&mut s), s.one(".tab.on .fades"));
        let says = !s.window.ui.text_content(name).is_empty() && s.rect(name)[2] >= 34.0;
        assert_eq!(says, room >= super::NAMED + super::GAP, "{room} at {wide}: {all:?}");
        if says && all.len() == 1 {
            alone += 1;
            assert_eq!(s.says("#more-tabs"), "5", "the others are in the list at {wide}");
            let cross = s.one(".tab.on .cross");
            let ([x, _, w, _], [left, _, long, _]) = (all[0], s.rect(cross));
            assert!(long == 20.0 && left + long <= x + w, "it closes with its cross at {wide}");
        }
    }
    assert!(alone > 0, "there is a width where only one has room");
}

/// So narrow that all three are signs. These are the two that are not in front.
fn as_signs(s: &mut Screen) -> Vec<NodeId> {
    for wide in (300..400).rev().step_by(2) {
        sized(s, wide as f32, 700.0);
        s.run(200.0);
        let others = s.all(".tab-place:not(.bye) .tab:not(.on)");
        if others.len() == 2 && s.rect(others[0])[2] == 34.0 {
            return others;
        }
    }
    panic!("they never are")
}

/// Two said "Login" beside each other, and nobody could tell which was which.
#[test]
fn names_that_would_be_read_the_same_begin_where_they_differ_whichever_is_in_front() {
    let mut s = Screen::new();
    sized(&mut s, 1440.0, 800.0);
    work(&mut s, 14);
    let tabs = |s: &Screen| -> Vec<(u64, String)> {
        let name = |it: &nova_desk::Open| it.look.name.to_string();
        s.window.nova.desk.tabs().iter().map(|it| (it.id, name(it))).collect()
    };
    let all = tabs(&s);
    let id = |name: &str| all.iter().find(|it| it.1 == name).unwrap().0;
    let two = [id("Login breaks on Safari 19"), id("Login page in Dutch")];
    let says = |s: &Screen, id: u64| s.says(&format!("#tab-{id} .fades"));
    let mut seen = std::collections::HashMap::<u64, String>::new();
    for (front, _) in &all {
        s.window.nova.act(|d| d.go_tab(*front));
        s.run(300.0);
        for id in two.into_iter().filter(|id| id != front) {
            let now = says(&s, id);
            assert!(["Breaks", "Page"].iter().any(|it| now.starts_with(it)), "{now}");
            assert_eq!(*seen.entry(id).or_insert(now.clone()), now, "it changes with the one in front");
        }
        let front = says(&s, *front);
        assert!(s.each(".tab:not(.on) .fades").iter().all(|it| *it != front), "{front} is said twice");
    }
    assert_ne!(seen[&two[0]], seen[&two[1]]);
    // Those that nobody mistakes begin as ever.
    s.window.nova.act(|d| d.go_tab(two[0]));
    s.run(300.0);
    assert!(says(&s, id("Refund twice in March")).starts_with("Refund"));
    // The whole name is under the pointer, and as soon as one is alone with its word it says that again.
    let tab = s.one(&format!("#tab-{}", two[1]));
    let title = s.window.ui.attr(tab, "title").and_then(|it| it.text()).unwrap().into_owned();
    assert!(title.starts_with("Login page in Dutch"), "{title}");
    s.window.nova.act(|d| d.close_tab(two[0]));
    s.run(300.0);
    assert!(says(&s, two[1]).starts_with("Login"), "{}", says(&s, two[1]));
}

/// So narrow a tab has no cross, and a press on it goes there.
#[test]
fn a_press_on_a_narrow_tab_goes_there() {
    let mut s = Screen::new();
    many(&mut s, 24);
    sized(&mut s, 900.0, 700.0);
    s.run(200.0);
    let (was, tab) = (order(&s), s.all(".tab:not(.on)")[0]);
    let [x, y, w, h] = s.rect(tab);
    s.press_at(x + w - 8.0, y + h / 2.0, PointerButton::Primary);
    s.run(80.0);
    assert_eq!((order(&s), s.window.nova.desk.tab().map(|it| it.id)), (was.clone(), Some(was[0])));
}

/// Where one sees a tab begin and end. It is laid out for where that will be.
fn seen(s: &mut Screen, place: NodeId) -> [f32; 2] {
    let tab = s.part(place, ".tab");
    let [x, _, wide, _] = s.rect(tab);
    [x, x + crate::glide::shown(&s.window.ui, tab, wide)]
}

/// Where each tab ends, in each of so many pictures.
fn films(s: &mut Screen, pictures: usize) -> Vec<Vec<f32>> {
    (0..pictures)
        .map(|_| {
            s.frame();
            s.all(".tab-place:not(.bye)").into_iter().map(|it| seen(s, it)[1]).collect()
        })
        .collect()
}

/// A tab that goes gives its room away while the others are on their way already, and nothing jumps: also when one opens the
/// next before the last has arrived.
#[test]
fn a_tab_comes_and_goes_in_one_movement_that_can_be_turned_round() {
    let mut s = Screen::new();
    many(&mut s, 9);
    sized(&mut s, 1850.0, 700.0);
    s.run(300.0);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('3'), ctrl);
    s.run(300.0);
    let rests = rects(&mut s);
    let end = |all: &[f32]| *all.last().unwrap();
    // As from a menu that the pointer opened: a key moves nothing.
    let by_hand = |s: &mut Screen, command| {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        s.window.nova.act(|d| d.run(command));
    };
    by_hand(&mut s, Command::Close);
    s.run(32.0);
    let goes = s.one(".tab-place.bye");
    let [x, end_of_it] = seen(&mut s, goes);
    let wide = end_of_it - x;
    assert!(
        wide > 10.0 && wide < rests[2][2] - 10.0 && (x - rests[2][0]).abs() < 45.0,
        "it shrinks where it was, and not behind all others: {x} {wide}"
    );
    let went = films(&mut s, 14);
    // The one behind it, from the first picture on, always further and always less far.
    let third: Vec<_> = went.iter().map(|it| it[2]).collect();
    assert!(
        third[0] > rests[2][0] + 10.0 && third[1] < third[0] - 1.0,
        "it sets off at once and does not jump: {third:?}"
    );
    assert!(third.windows(2).all(|two| two[1] <= two[0] + 0.1), "{third:?}");
    assert_eq!(third[10], third[13], "after 160 ms all stands: {third:?}");
    assert!(went.iter().all(|it| (end(it) - end(&went[13])).abs() < 1.5), "the row ends where it did: {went:?}");
    // Two at once, and one of them goes again before it is there.
    by_hand(&mut s, Command::New(Strip::Agent));
    let mut all = films(&mut s, 3);
    by_hand(&mut s, Command::Close);
    all.extend(films(&mut s, 14));
    let first: Vec<_> = all.iter().map(|it| it[0]).collect();
    let widest = first.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0.0, f32::max);
    assert!(widest < 12.0 && first[0] > first[2] && first[2] < first[16], "it turns round where it is: {first:?}");
}

/// Who goes from tab to tab by key has the next one at once. Once that was so for a tab that comes or goes, too, and then nobody
/// saw where it went: that slides again (`decided_tabs_move_by_key_and_by_mouse`), and only its page is there with the next picture.
#[test]
fn by_key_a_tab_is_there_and_gone_with_the_next_picture() {
    let mut s = Screen::new();
    many(&mut s, 9);
    sized(&mut s, 1850.0, 700.0);
    s.run(300.0);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let mut there = order(&s);
    let mut empty = false;
    // One by its number, also right after another came or went, and first and last.
    for key in ['t', 'w', '3', 'w', 't', '1', '9', '3', '5', '1'] {
        let was = there.clone();
        s.does(InputEvent::KeyDown { key: Key::Char(key), mods: ctrl, repeat: false, physical: Default::default() });
        s.frame();
        there = order(&s);
        let front = s.window.nova.desk.tab().unwrap().id;
        // An empty tab goes by itself once one looks at another.
        let left = was.len() - usize::from(std::mem::take(&mut empty));
        match key {
            't' => {
                assert_eq!((there.len(), Some(&front)), (left + 1, there.last()), "{key}");
                empty = true;
            }
            'w' => assert!(there.len() == was.len() - 1 && there.contains(&front), "{key}: {there:?}"),
            // The ninth is the last, as in a browser.
            _ => {
                let at = if key == '9' { left - 1 } else { key as usize - '1' as usize };
                assert_eq!((there.len(), front), (left, there[at]), "{key}");
            }
        }
        let on = s.all(".tab-place:not(.bye) .tab.on");
        assert_eq!(on, [s.one(&format!("#tab-{front}"))], "{key}: it is the one in front in the first picture");
        let field = s.all(".pane.on .field").first().copied();
        assert!(field.is_some() && s.window.ui.focused() == field, "{key}: one can write in the first picture");
        let way = films(&mut s, 14);
        if there == was {
            assert!(way.iter().all(|it| *it == way[13]), "{key} moves the row: {way:?}");
        }
        let still = films(&mut s, 6);
        assert!(still[2..].iter().all(|it| *it == still[5]), "{key}: the row stands after 250 ms: {still:?}");
        assert!(s.all(".tab-place.bye").is_empty(), "{key}");
    }
}

/// "Every movement follows the footer cards", tabs too. By key nothing moved at all, and the way is steep at first: one picture
/// that came 60 ms late showed a tab only where it ends. Now one that comes or goes is seen at seven places and more between
/// its two ends, also when one types on and the row is drawn anew meanwhile, and it is there after 250 ms at the most.
#[test]
fn decided_tabs_move_by_key_and_by_mouse() {
    const PICTURE: f64 = 1000.0 / 120.0;
    let mut s = Screen::new();
    many(&mut s, 4);
    sized(&mut s, 1800.0, 900.0);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let key = |s: &mut Screen, key: char, mods| {
        s.does(InputEvent::KeyDown { key: Key::Char(key), mods, repeat: false, physical: Default::default() });
    };
    let opens = |s: &mut Screen| _ = tap(s, "#new-tab", PointerButton::Primary);
    let closes = |s: &mut Screen| _ = tap(s, ".tab-place.front:not(.bye) .cross", PointerButton::Primary);
    let (by_t, by_w) = (|s: &mut Screen| key(s, 't', ctrl), |s: &mut Screen| key(s, 'w', ctrl));
    // An empty tab goes by itself once one looks at another.
    let leaves = |s: &mut Screen| key(s, '1', ctrl);
    let ways: [(&str, &dyn Fn(&mut Screen)); 6] = [
        ("+", &opens),
        ("its cross", &closes),
        ("Cmd+T", &by_t),
        ("Cmd+W", &by_w),
        ("+ again", &opens),
        ("left empty", &leaves),
    ];
    // The picture that is late, and by how much. The last: a busy computer that has only twenty a second.
    let lates: [&[(usize, f64)]; 5] = [&[], &[(2, 60.0)], &[(1, 300.0), (3, 45.0)], &[(5, 100.0)], &[]];
    let mut ends = vec![];
    for (n, late) in lates.into_iter().enumerate() {
        let each = if n == 4 { 50.0 } else { PICTURE };
        for (what, does) in ways {
            let at = |s: &Screen| s.window.ui.rect_now(s.one("#new-tab")).raw().x;
            let (mut way, mut out) = (vec![at(&s)], 0.0);
            does(&mut s);
            for picture in 0..60 {
                if picture == 4 {
                    // One types, and an agent says that it goes on.
                    s.window.ui.toggle_class(s.window.ui.root(), "by-key", true);
                    s.window.nova.changed(nova_desk::Show::Tabs);
                }
                let more = late.iter().find(|it| it.0 == picture).map_or(0.0, |it| it.1);
                s.pictures.invalidate();
                s.frame_at(s.now + each + more);
                way.push(at(&s));
                // The first picture draws the page, and with the second one it sets out.
                if picture == 1 {
                    out = s.now;
                }
                if s.now - out >= 250.0 && picture > 1 {
                    ends.push((what, n, at(&s)));
                }
            }
            let (from, to) = (way[0], way[60]);
            assert!((to - from).abs() > 100.0, "{what}: the row gets longer or shorter: {way:?}");
            let mut between: Vec<_> =
                way.iter().copied().filter(|x| (x - from).abs() > 0.5 && (x - to).abs() > 0.5).collect();
            between.dedup();
            assert!(
                between.len() >= if n == 4 { 4 } else { 7 },
                "{what}, late {late:?}, {each:.0} ms: only at {between:?}"
            );
            assert!(way.windows(2).all(|two| (two[1] - two[0]) * (to - from) >= -0.1), "{what}: one way: {way:?}");
            let late_at = ends.iter().find(|it| (it.2 - to).abs() > 0.1);
            assert!(late_at.is_none(), "{what}, late {late:?}: still on its way after 250 ms: {late_at:?} {way:?}");
            ends.clear();
            let widest = way.windows(2).map(|two| ((two[1] - two[0]) / (to - from)).abs()).fold(0.0, f32::max);
            assert!(widest < 0.6, "{what}, late {late:?}: {widest:.2} of the way at once: {way:?}");
            s.over_nothing();
            s.run(700.0);
        }
    }
    // One after the other, each while the last is on its way: it goes on from where things are, and none waits for another.
    let at = |s: &Screen| s.window.ui.rect_now(s.one("#new-tab")).raw().x;
    let mut way = vec![at(&s)];
    for picture in 0..60 {
        if picture < 12 && picture % 4 == 0 {
            by_w(&mut s);
        }
        s.pictures.invalidate();
        s.frame_at(s.now + PICTURE);
        way.push(at(&s));
    }
    assert_eq!(s.window.nova.desk.tabs().len(), 1);
    assert!(way.windows(2).all(|two| two[1] <= two[0] + 0.1), "always the same way: {way:?}");
    assert!(way[40..].iter().all(|x| (x - way[60]).abs() < 0.1), "250 ms after the last all stands: {way:?}");
    // Whoever types at once is heard in the page that comes, before there was any picture of it.
    by_t(&mut s);
    s.does(InputEvent::Text("hello".into()));
    s.frame();
    let field = s.one(".pane.on .field");
    assert_eq!(s.window.ui.focused(), Some(field));
    assert_eq!(s.window.ui.input_value(field), "hello");
}

/// How much one still sees of the tab that goes. Nothing once it is gone.
fn fades(s: &Screen) -> f32 {
    let goes = s.all(".tab-place.bye").into_iter();
    goes.filter_map(|it| s.window.ui.node(it).style().computed.get(Property::Opacity).to_string().parse().ok())
        .fold(0.0, f32::max)
}

/// When one tab went, all others set out once more, also those that stay on their way to the same place. Each goes on by its own
/// clock, picture for picture as if nothing had changed behind it.
#[test]
fn a_tab_on_its_way_does_not_set_out_again_when_another_goes() {
    let way = |more: bool| {
        let mut s = Screen::new();
        many(&mut s, 7);
        sized(&mut s, 2000.0, 900.0);
        s.window.rate.screen = 120.0;
        let ids = order(&s);
        s.window.nova.act(|d| d.go_tab(ids[1]));
        s.run(600.0);
        s.over_nothing();
        s.window.ui.toggle_class(s.window.ui.root(), "by-key", false);
        let mut way = vec![];
        for picture in 0..40 {
            if picture == 0 {
                s.window.nova.act(|d| d.close_tab(ids[0]));
            } else if more && picture % 4 == 0 && picture <= 16 {
                s.window.nova.act(|d| d.close_tab(ids[7 - picture / 4]));
            }
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            let tab = s.one(&format!("#tab-{}", ids[1]));
            let second = s.window.ui.parent(tab).unwrap();
            way.push(seen(&mut s, second)[0]);
        }
        way
    };
    let (alone, among) = (way(false), way(true));
    assert!(alone[0] - alone[39] > 100.0, "it has a way to go: {alone:?}");
    let off = alone.iter().zip(&among).position(|(a, b)| (a - b).abs() > 0.1);
    assert!(off.is_none(), "from picture {off:?} on it goes another way: {alone:?} and {among:?}");
}

/// Drawn anew every few pictures while a tab is on its way, with the pointer still there: it stands after 250 ms all the same.
#[test]
fn a_row_that_is_drawn_again_and_again_stands_after_250_ms() {
    const PICTURE: f64 = 1000.0 / 120.0;
    for by_key in [false, true] {
        let mut s = Screen::new();
        many(&mut s, 5);
        sized(&mut s, 1800.0, 900.0);
        s.window.rate.screen = 120.0;
        s.run(600.0);
        for what in ["#new-tab", ".tab-place.front:not(.bye) .cross"] {
            tap(&mut s, what, PointerButton::Primary);
            let (mut way, mut out) = (vec![], 0.0);
            for picture in 0..60 {
                if picture > 0 && picture % 4 == 0 {
                    s.window.ui.toggle_class(s.window.ui.root(), "by-key", by_key);
                    s.window.nova.changed(nova_desk::Show::Tabs);
                }
                s.pictures.invalidate();
                s.frame_at(s.now + PICTURE);
                if picture == 1 {
                    out = s.now;
                }
                let mut all = vec![s.window.ui.rect_now(s.one("#new-tab")).raw().x];
                all.extend(s.all(".tab-place:not(.bye)").into_iter().map(|it| seen(&mut s, it)[1]));
                way.push((s.now - out, all));
            }
            let end = way[59].1.clone();
            let still = way
                .iter()
                .skip(2)
                .filter(|it| it.0 >= 250.0)
                .find(|it| it.1.len() != end.len() || it.1.iter().zip(&end).any(|(at, to)| (at - to).abs() > 0.1));
            assert!(still.is_none(), "{what}, by key {by_key}: still on its way: {still:?}, and it ends at {end:?}");
            assert!(s.all(".tab-place.bye").is_empty(), "{what}: what went is gone");
        }
    }
}

/// The edge waited for a picture that came late and the fading did not: nobody saw the tab go, only the plus. Both have one
/// clock, however late a picture is.
#[test]
fn a_tab_that_goes_is_seen_as_long_as_the_row_is_on_its_way() {
    const PICTURE: f64 = 1000.0 / 120.0;
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let mut s = Screen::new();
    many(&mut s, 4);
    sized(&mut s, 1800.0, 900.0);
    s.window.rate.screen = 120.0;
    for late in [&[][..], &[(1, 300.0)], &[(2, 300.0)], &[(1, 300.0), (3, 45.0)], &[(5, 1200.0)]] {
        for by_key in [false, true] {
            // An empty one, for one window is enough for all of them.
            tap(&mut s, "#new-tab", PointerButton::Primary);
            s.over_nothing();
            s.run(700.0);
            let at = |s: &Screen| s.window.ui.rect_now(s.one("#new-tab")).raw().x;
            let from = at(&s);
            if by_key {
                s.does(InputEvent::KeyDown {
                    key: Key::Char('w'),
                    mods: ctrl,
                    repeat: false,
                    physical: Default::default(),
                });
            } else {
                tap(&mut s, ".tab-place.front:not(.bye) .cross", PointerButton::Primary);
            }
            let mut way = vec![];
            for picture in 0..60 {
                let more = late.iter().find(|it| it.0 == picture).map_or(0.0, |it| it.1);
                s.pictures.invalidate();
                s.frame_at(s.now + PICTURE + more);
                way.push((at(&s), fades(&s)));
            }
            let to = way[59].0;
            let of = |x: f32| (x - to) / (from - to);
            let between: Vec<_> = way.iter().filter(|it| (0.02..0.98).contains(&of(it.0))).collect();
            // It has set out with the second picture and stands after 250 ms: one that is later than that shows the end.
            let least = if late.iter().any(|it| it.0 > 1 && it.1 >= 250.0) { 1 } else { 7 };
            assert!(between.len() >= least, "{late:?}: {way:?}");
            let lost = between.iter().find(|it| (it.1 - of(it.0)).abs() > 0.05);
            assert!(
                lost.is_none(),
                "{late:?}, by key {by_key}: the tab and the edge say two things: {lost:?} in {way:?}"
            );
            assert!(s.all(".tab-place.bye").is_empty(), "{late:?}: and then it is gone");
        }
    }
}

/// The next one goes while the last still fades: that one fades on and is not whole once more, though its place moves again.
#[test]
fn one_that_goes_fades_once_also_when_the_next_goes() {
    let mut s = Screen::new();
    many(&mut s, 6);
    sized(&mut s, 1800.0, 900.0);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let mut seen: std::collections::HashMap<NodeId, Vec<f32>> = Default::default();
    for picture in 0..60 {
        if picture < 12 && picture % 4 == 0 {
            s.does(InputEvent::KeyDown {
                key: Key::Char('w'),
                mods: ctrl,
                repeat: false,
                physical: Default::default(),
            });
        }
        s.pictures.invalidate();
        s.frame_at(s.now + 1000.0 / 120.0);
        for it in s.all(".tab-place.bye") {
            let now = s.window.ui.node(it).style().computed.get(Property::Opacity).to_string();
            seen.entry(it).or_default().push(now.parse().unwrap());
        }
    }
    assert_eq!(seen.len(), 3);
    for way in seen.values() {
        assert!(way.len() >= 15 && way.windows(2).all(|two| two[1] <= two[0] + 0.001), "{way:?}");
    }
    assert!(s.all(".tab-place.bye").is_empty());
}

/// One closes a tab, and before it is gone one to its left. The first goes along with its neighbours, and its edge ends with its
/// fading. The edge began anew. And in the middle of the row it changed sides with the next one, which then slid over it.
#[test]
fn the_edge_and_the_fading_of_one_that_goes_end_together_when_another_goes() {
    const PICTURE: f64 = 1000.0 / 120.0;
    for closed in [6, 4] {
        let mut s = Screen::new();
        many(&mut s, 7);
        sized(&mut s, 2000.0, 900.0);
        s.window.rate.screen = 120.0;
        s.run(600.0);
        let ids = order(&s);
        let place = |s: &Screen, at: usize| s.window.ui.parent(s.one(&format!("#tab-{}", ids[at]))).unwrap();
        let (it, before, next) =
            (place(&s, closed), place(&s, closed - 1), ids.get(closed + 1).map(|_| place(&s, closed + 1)));
        let wide = s.rect(s.one(&format!("#tab-{}", ids[closed])))[2];
        let closes = |s: &mut Screen, id: u64| {
            s.over(s.one(&format!("#tab-{id}")));
            tap(s, &format!("#tab-{id} .cross"), PointerButton::Primary);
        };
        closes(&mut s, ids[closed]);
        let mut way = vec![];
        for picture in 0..60 {
            if picture == 3 {
                closes(&mut s, ids[1]);
            }
            s.pictures.invalidate();
            s.frame_at(s.now + PICTURE);
            if s.all(".tab-place.bye").contains(&it) {
                let [from, to] = seen(&mut s, it);
                let faint = s.window.ui.node(it).style().computed.get(Property::Opacity).to_string();
                // It is less than nothing by its gap when it is over.
                way.push((faint.parse::<f32>().unwrap(), (to - from + super::GAP) / (wide + super::GAP)));
                let ends = seen(&mut s, before)[1];
                assert!(
                    ends < from + 0.5,
                    "{closed}, picture {picture}: the one before it ends at {ends}, it begins at {from}"
                );
                if let Some(next) = next {
                    let begins = seen(&mut s, next)[0];
                    assert!(
                        to < begins + 0.5,
                        "{closed}, picture {picture}: it ends at {to}, the next begins at {begins}"
                    );
                }
            }
        }
        assert!(way.len() > 14 && way[0].0 > 0.9 && way.last().unwrap().0 < 0.05, "it fades: {way:?}");
        // One curve and one clock: they are the same to the dot.
        let off = way.iter().position(|(faint, edge)| (faint - edge).abs() > 0.01);
        assert!(off.is_none(), "{closed}: from its picture {off:?} on they say two things: {way:?}");
        assert_eq!(order(&s).len(), 5);
    }
}

/// A tab goes, and before it is gone one goes to another by key. In a full row that makes others wider and narrower: all go on
/// from where they are. The others jumped, and the name of the one that went lay over the next.
#[test]
fn another_tab_by_key_while_one_goes_lays_none_over_another() {
    const PICTURE: f64 = 1000.0 / 120.0;
    let mut s = Screen::new();
    many(&mut s, 9);
    sized(&mut s, 1240.0, 700.0);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let key = |s: &mut Screen, key: char| {
        s.does(InputEvent::KeyDown { key: Key::Char(key), mods: ctrl, repeat: false, physical: Default::default() });
    };
    for after in [2, 5, 9] {
        key(&mut s, '3');
        s.run(400.0);
        key(&mut s, '2');
        s.run(400.0);
        let wide: Vec<_> = rects(&mut s).iter().map(|it| it[2]).collect();
        assert!(wide[1] > wide[2] + 4.0, "the one in front is wider: {wide:?}");
        let last = char::from_digit(order(&s).len() as u32 - 1, 10).unwrap();
        key(&mut s, 'w');
        let mut row = vec![];
        for picture in 0..60 {
            if picture == after {
                key(&mut s, last);
            }
            s.pictures.invalidate();
            s.frame_at(s.now + PICTURE);
            let mut all = vec![];
            for place in s.all(".tab-place") {
                let faint = s.window.ui.node(place).style().computed.get(Property::Opacity).to_string();
                if faint.parse::<f32>().unwrap() > 0.02 {
                    all.push(seen(&mut s, place));
                }
            }
            all.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let over = all.windows(2).find(|two| two[1][0] < two[0][1] - 1.0);
            assert!(over.is_none(), "{after}, picture {picture}: one over another, {over:?} in {all:?}");
            row.push(all);
        }
        assert!(row[after + 32..].iter().all(|it| *it == row[59]), "{after}: 250 ms after the key all stands: {row:?}");
        assert!(s.all(".tab-place.bye").is_empty());
        s.press("#new-tab");
        s.say("say One more session in the row");
        s.run(700.0);
    }
}

/// One that is lifted fades out of the row. Put back before it is gone it is there whole, and does not fade on and then come back.
#[test]
fn a_tab_that_is_dropped_back_at_once_is_whole() {
    let mut s = Screen::new();
    many(&mut s, 4);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let before = rects(&mut s);
    let y = before[3][1] + 12.0;
    let to = (before[1][0] + 60.0, y);
    s.carries((before[3][0] + 50.0, y), to);
    s.pictures.invalidate();
    s.frame_at(s.now + 1000.0 / 120.0);
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
    for picture in 0..40 {
        s.pictures.invalidate();
        s.frame_at(s.now + 1000.0 / 120.0);
        let place = s.one(".tab-place.front:not(.bye)");
        let faint = s.window.ui.node(place).style().computed.get(Property::Opacity).to_string();
        let [from, end] = seen(&mut s, place);
        assert!(
            faint == "1" && (end - from - before[1][2]).abs() < 0.6,
            "picture {picture}: {faint} of it, and {} of {} wide",
            end - from,
            before[1][2]
        );
    }
}

/// The hand is not the only way: a tab that has the keyboard goes past its neighbour, and whoever does not see it hears where it
/// is now, as after the hand.
#[test]
fn a_tab_is_moved_by_key_and_is_heard_where_it_stands() {
    let mut s = Screen::new();
    many(&mut s, 3);
    page(&mut s, "The harbour bakery");
    let was = order(&s);
    let stands = |s: &Screen, id: u64, at: usize| {
        !s.all(&format!("#tab-{id}[aria-posinset=\"{at}\"][aria-setsize=\"4\"]")).is_empty()
    };
    assert!((0..4).all(|at| stands(&s, was[at], at + 1)));
    let tab = s.one(&format!("#tab-{}", was[2]));
    s.window.ui.focus(tab);
    let mods = Modifiers { primary: true, shift: true, ..Modifiers::default() };
    // The page keeps its side, so there is no place behind the last session.
    for (key, stand, says) in [
        (Key::Right, [0, 1, 2], None),
        (Key::Left, [0, 2, 1], Some("2 of 4")),
        (Key::Left, [2, 0, 1], Some("1 of 4")),
        (Key::Left, [2, 0, 1], Some("1 of 4")),
        (Key::Right, [0, 2, 1], Some("2 of 4")),
    ] {
        s.key(key, mods);
        s.run(32.0);
        let now: Vec<_> = stand.iter().map(|at| was[*at]).chain([was[3]]).collect();
        assert_eq!(order(&s), now, "{key:?}");
        assert_eq!(s.window.ui.focused(), Some(tab), "it keeps the keyboard");
        let heard = s.says("[role=status].heard");
        assert!(says.map_or(heard.is_empty(), |it| heard.ends_with(&format!("moved to tab {it}"))), "{key:?}: {heard}");
    }
    assert!(stands(&s, was[2], 2));
    // By hand it is said, too.
    let all = rects(&mut s);
    let y = all[0][1] + 12.0;
    s.pulls((all[1][0] + 40.0, y), (all[0][0] + 10.0, y));
    s.run(400.0);
    assert_eq!(order(&s)[0], was[2]);
    assert!(s.says("[role=status].heard").ends_with("moved to tab 1 of 4"), "{}", s.says("[role=status].heard"));
}

/// Lifted, put back and lifted again before the first fading would have been over: the second goes its whole way too. The end of
/// the first took it out at once.
#[test]
fn a_tab_that_is_lifted_again_at_once_fades_once_more() {
    let way = |again: bool| {
        let mut s = Screen::new();
        many(&mut s, 4);
        s.window.rate.screen = 120.0;
        s.run(600.0);
        let r = rects(&mut s)[3];
        let (from, y, pointer, mods) = (r[0] + 50.0, r[1] + 12.0, Pointer::default(), Modifiers::default());
        let picture = |s: &mut Screen| {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            fades(s)
        };
        let button = PointerButton::Primary;
        let lifts = |s: &mut Screen| {
            s.does(InputEvent::PointerMove { x: from, y, pointer, mods });
            s.does(InputEvent::PointerDown { x: from, y, button, clicks: 1, pointer, mods });
            s.does(InputEvent::PointerMove { x: from - 12.0, y, pointer, mods });
        };
        lifts(&mut s);
        if again {
            (0..5).for_each(|_| _ = picture(&mut s));
            s.does(InputEvent::PointerUp { x: from - 12.0, y, button, pointer, mods });
            (0..4).for_each(|_| _ = picture(&mut s));
            assert!(s.all(".tab-place.bye").is_empty(), "it was put back");
            lifts(&mut s);
        }
        (0..36).map(|_| picture(&mut s)).collect::<Vec<_>>()
    };
    let (once, again) = (way(false), way(true));
    assert!(once.iter().filter(|it| (0.02..0.98).contains(*it)).count() >= 7, "the first is seen: {once:?}");
    let off = once.iter().zip(&again).position(|(a, b)| (a - b).abs() > 0.05);
    assert!(off.is_none(), "from picture {off:?} on it is another: {once:?} and {again:?}");
}

/// Each move of the hand left the clocks of the one before, and every picture moved all of them on.
#[test]
fn many_moves_of_a_tab_in_a_row_leave_no_clock_behind() {
    let row = moves_in_a_row(12, 1440.0);
    // A place and what is in it have three, and there is the plus.
    assert!(row.iter().all(|it| it[3] <= 3.0 * 13.0), "{row:?}");
}

/// A tab in the hand is gone from the row, and stays gone when another one closes meanwhile and its place moves: it fades once.
#[test]
fn a_tab_in_the_hand_is_seen_no_second_time_in_the_row() {
    let mut s = Screen::new();
    many(&mut s, 5);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let (ids, before) = (order(&s), rects(&mut s));
    let y = before[4][1] + 12.0;
    s.carries((before[4][0] + 50.0, y), (before[3][0] + 60.0, y));
    s.run(500.0);
    let x = |s: &mut Screen| {
        let place = s.one(".tab-place.bye");
        s.rect(place)[0]
    };
    let (stood, mut most) = (x(&mut s), 0.0_f32);
    s.window.nova.act(|d| d.close_tab(ids[0]));
    for _ in 0..40 {
        s.pictures.invalidate();
        s.frame_at(s.now + 1000.0 / 120.0);
        let place = s
            .all(".tab-place.bye")
            .into_iter()
            .find(|it| s.window.ui.query_all_in(*it, &format!("#tab-{}", ids[4])).is_ok_and(|it| !it.is_empty()));
        let faint = s.window.ui.node(place.unwrap()).style().computed.get(Property::Opacity).to_string();
        most = most.max(faint.parse().unwrap());
    }
    assert!((x(&mut s) - stood).abs() > 50.0, "its place moves");
    assert_eq!(most, 0.0, "so much of it was seen again");
}

/// Another tab by key while a new one is still on its way, and then a picture that comes late: nothing that was ended sets out
/// once more.
#[test]
fn what_was_ended_on_its_way_stays_where_it_ends_however_late_the_next_picture_is() {
    const PICTURE: f64 = 1000.0 / 120.0;
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    for before in [1, 3, 9] {
        let mut s = Screen::new();
        many(&mut s, 5);
        sized(&mut s, 1800.0, 900.0);
        s.window.rate.screen = 120.0;
        s.run(600.0);
        let mut way = vec![];
        for (key, pictures) in [('t', before), ('3', 60)] {
            s.does(InputEvent::KeyDown {
                key: Key::Char(key),
                mods: ctrl,
                repeat: false,
                physical: Default::default(),
            });
            for picture in 0..pictures {
                let more = if key == '3' && picture == 1 { 300.0 } else { 0.0 };
                s.pictures.invalidate();
                s.frame_at(s.now + PICTURE + more);
                way.push(s.window.ui.rect_now(s.one("#new-tab")).raw().x);
            }
        }
        let back = &way[before..];
        assert!(back.windows(2).skip(1).all(|two| two[1] <= two[0] + 0.1), "{before}: one way back: {way:?}");
        assert!(back[34..].iter().all(|x| (x - back[59]).abs() < 0.1), "{before}: and there it stands: {way:?}");
        let ends: Vec<_> = s.all(".tab-place").into_iter().map(|it| (seen(&mut s, it)[1], it)).collect();
        for (end, it) in ends {
            let tab = s.part(it, ".tab");
            let [x, _, wide, _] = s.rect(tab);
            assert_eq!(end, x + wide, "{before}: each is whole");
        }
    }
}

/// The strip is held for the next press as long as the pointer is there, and no longer, also when it leaves the window
/// at the top. When all are closed there is nothing to hold for the new chat that comes.
#[test]
fn nothing_is_held_for_the_next_press_once_the_pointer_has_left_the_window() {
    for (count, closed) in [(9, 2), (3, 3)] {
        let mut s = Screen::new();
        sized(&mut s, 1716.0, 900.0);
        many(&mut s, count);
        s.press_with(s.all(".tab")[0], PointerButton::Primary);
        s.over_nothing();
        s.run(80.0);
        let full = rects(&mut s);
        for _ in 0..closed {
            s.press(".tab-place:not(.bye) .tab.on .cross");
            s.run(80.0);
        }
        let left = order(&s).len();
        assert_eq!(left, (count - closed).max(1));
        let held = rects(&mut s);
        s.does(InputEvent::PointerLeave);
        s.run(200.0);
        let now = rects(&mut s);
        let wide = |all: &[[f32; 4]]| all.last().map(|it| it[0] + it[2]).unwrap();
        assert!(
            left == 1 || wide(&held) < wide(&full) - 30.0 && (wide(&now) - wide(&full)).abs() < 1.5,
            "{count}: the others take the room: {full:?} {held:?} {now:?}"
        );
        assert!(left > 1 || now[0][2] == 200.0, "{now:?}");
    }
}

#[test]
fn the_last_tab_closed_leaves_a_new_chat_to_type_in() {
    let mut s = Screen::new();
    many(&mut s, 1);
    let was = order(&s);
    s.press(".tab.on .cross");
    s.run(80.0);
    assert!(order(&s).len() == 1 && order(&s) != was && matches!(s.window.nova.desk.front(), View::New(_)));
    assert_eq!(s.window.ui.focused(), Some(s.one(".pane.on .field")), "the caret is in its box");
}

#[test]
fn a_page_that_is_closed_in_the_list_makes_room_at_once() {
    let mut s = Screen::new();
    many(&mut s, 8);
    page(&mut s, "a");
    sized(&mut s, 2000.0, 700.0);
    s.run(64.0);
    let first = s.all(".tab")[0];
    let was = s.rect(first)[2];
    s.press(".opened-shut");
    s.run(80.0);
    assert_eq!(order(&s).len(), 8);
    assert!(s.rect(first)[2] > was + 5.0, "{was} wide before and {} after", s.rect(first)[2]);
}

/// Those that are there, without one that is on its way out.
/// Where one sees them, also on the way.
fn rects(s: &mut Screen) -> Vec<[f32; 4]> {
    let its = |s: &mut Screen, it| {
        let [x, y, wide, high] = s.rect(it);
        [x, y, crate::glide::shown(&s.window.ui, it, wide), high]
    };
    s.all(".tab-place:not(.bye) .tab").into_iter().map(|it| its(s, it)).collect()
}

/// Whatever the window is: no tab is cut, none lies over another, the one in front is there with its cross, and the number
/// at the end says how many more there are.
#[test]
fn forty_never_scroll_and_what_has_no_room_stands_in_a_list_at_the_end() {
    let mut s = Screen::new();
    many(&mut s, 40);
    page(&mut s, "a");
    for wide in [900.0, 1280.0, 1728.0, 2560.0, 700.0, 460.0] {
        sized(&mut s, wide, 700.0);
        s.run(80.0);
        for key in ['1', '6', '9'] {
            s.key(Key::Char(key), Modifiers { primary: true, ..Modifiers::default() });
            s.run(200.0);
            let (strip, all) = (s.one("#tabs"), rects(&mut s));
            let (strip, front, plus, cross) =
                (s.rect(strip), s.one(".tab.on"), s.one("#new-tab"), s.one(".tab.on .cross"));
            let [front, plus, cross] = [front, plus, cross].map(|it| s.rect(it));
            let ends = |it: [f32; 4]| it[0] + it[2];
            assert!(all.windows(2).all(|two| ends(two[0]) <= two[1][0]), "{wide}: {all:?}");
            assert!(
                all[0][0] >= strip[0] - 0.5 && ends(*all.last().unwrap()) <= ends(strip) + 0.5,
                "{wide}: {all:?} in {strip:?}"
            );
            assert!(
                all.iter().all(|it| it[2] >= 34.0) && front[2] >= 95.9 && cross[2] == 20.0,
                "{wide}: {front:?} {cross:?} {all:?}"
            );
            assert!(ends(plus) <= wide, "{wide}: the plus is always there: {plus:?}");
            let more = s.says("#more-tabs").parse().unwrap_or(0);
            assert_eq!(more + all.len(), 41, "{wide}: the number says how many stand in the list");
            assert!(
                more == 0 || plus[0] - ends(*all.last().unwrap()) < 48.0 + 38.0,
                "{wide}: and there is no room left for one of them"
            );
        }
    }
}

#[test]
fn what_is_chosen_in_the_list_at_the_end_comes_into_the_row() {
    let mut s = Screen::new();
    many(&mut s, 30);
    // So high that the whole list is in sight.
    sized(&mut s, 900.0, 1200.0);
    s.key(Key::Char('1'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(80.0);
    let shown = rects(&mut s).len();
    s.press("#more-tabs");
    s.run(200.0);
    assert_eq!((s.all(".all-go").len(), order(&s).len()), (30, 30), "all of them stand there");
    s.types("number 25");
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert_eq!((rects(&mut s).len(), s.window.nova.desk.tab().map(|it| it.id)), (shown, Some(order(&s)[25])));
}

/// Opens an address in a tab of its own.
fn page(s: &mut Screen, name: &str) {
    let before = s.window.nova.desk.tabs().len();
    s.window.nova.act(|d| {
        let new = d.new_tab(Strip::Browser);
        d.start(new, Kind::Page { url: format!("https://example.com/{name}"), profile: Profile::Mine }, name);
    });
    s.until("the page", |s| s.window.nova.desk.tabs().len() == before + 1);
    s.run(64.0);
}

#[test]
fn tabs_are_200_wide_while_there_is_room_then_narrower_together_as_long_as_they_can_be_read() {
    let mut s = Screen::new();
    many(&mut s, 3);
    let wide = |s: &mut Screen| rects(s).into_iter().map(|it| it[2]).collect::<Vec<_>>();
    sized(&mut s, 1280.0, 800.0);
    s.run(64.0);
    assert_eq!(wide(&mut s), [200.0; 3]);
    many_more(&mut s, 3);
    let six = wide(&mut s);
    let (front, others) = six.split_last().unwrap();
    assert!(
        others.iter().all(|it| (it - others[0]).abs() < 0.1 && (72.0..200.0).contains(it))
            && (others[0]..200.1).contains(front),
        "{six:?}"
    );
    let parts = |s: &mut Screen, of: &str| {
        let all = [".sign", ".fades", ".cross"].map(|part| s.all(&format!(".tab{of} {part}"))[0]);
        all.map(|it| s.rect(it)[2])
    };
    let [sign, name, cross] = parts(&mut s, ".on");
    assert!(sign == 16.0 && name > 40.0 && cross == 20.0, "its picture, its name and its cross: {sign} {name} {cross}");
    many_more(&mut s, 14);
    let twenty = wide(&mut s);
    let (front, others) = twenty.split_last().unwrap();
    assert!(
        (140.0..200.1).contains(front)
            && others.iter().all(|it| (it - others[0]).abs() < 0.1 && (72.0..100.0).contains(it)),
        "{twenty:?}"
    );
    assert_eq!(twenty.len() + s.says("#more-tabs").parse::<usize>().unwrap(), 20, "the rest stands in the list");
    let [sign, name, cross] = parts(&mut s, ".on");
    assert!(
        sign == 16.0 && name >= 60.0 && cross == 20.0,
        "the one in front keeps a word and its cross: {sign} {name} {cross}"
    );
    // With less room the one in front stands alone, and says its name.
    sized(&mut s, 360.0, 800.0);
    s.run(200.0);
    assert!(wide(&mut s).len() == 1 && !s.says(".tab.on .fades").is_empty());
    // So narrow that no name fits, of the others only the picture is there, in the middle.
    let mut s = Screen::new();
    many(&mut s, 3);
    let other = as_signs(&mut s)[0];
    let ([x, _, w, _], sign) = (s.rect(other), s.part(other, ".sign"));
    let [left, _, sign, _] = s.rect(sign);
    assert!(w == 34.0 && sign == 16.0 && (left + 8.0 - x - w / 2.0).abs() < 2.5, "{left} in {x} {w}");
}

#[test]
fn pages_stand_behind_the_one_line_however_they_came() {
    let mut s = Screen::new();
    many(&mut s, 1);
    page(&mut s, "Stripe docs");
    assert_eq!(s.all(".parts").len(), 1);
    many_more(&mut s, 1);
    let kinds = |s: &Screen| s.window.nova.desk.tabs().iter().map(|t| t.strip).collect::<Vec<_>>();
    assert_eq!(
        kinds(&s),
        [Strip::Agent, Strip::Agent, Strip::Browser],
        "a session that began later stands before them"
    );
    let [session, web] = [1, 2].map(|at| {
        let node = s.all(".tab")[at];
        s.rect(node)
    });
    assert_eq!(web[0] - session[0] - session[2], 17.0, "8, the line, 8");
    // Pulled over there it stays on its side.
    let (from, to) = ((web[0] + 20.0, web[1] + 10.0), (session[0] + 4.0, session[1] + 10.0));
    s.pulls(from, to);
    assert_eq!(kinds(&s), [Strip::Agent, Strip::Agent, Strip::Browser]);
    s.press(".parts .tab");
    s.until("the page itself", |s| s.says(".pane.on .page-address").starts_with("example.com"));
    let page = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        d.go(nova_desk::View::Plan(page));
        d.choose_tool(nova_desk::View::Plan(page));
    });
    s.run(64.0);
    assert_eq!(s.all(".pane.on .pl-title").len(), 1);
}

#[test]
fn a_tab_is_pulled_to_another_place_and_beside_the_talk() {
    let mut s = Screen::new();
    many(&mut s, 3);
    let was = order(&s);
    let place = |s: &mut Screen, at: usize, part: f32| {
        let node = s.all(".tab")[at];
        let [x, y, w, h] = s.rect(node);
        (x + w * part, y + h / 2.0)
    };
    // Before the first one.
    let (from, to) = (place(&mut s, 2, 0.5), place(&mut s, 0, 0.1));
    s.carries(from, to);
    assert!(s.all(".carried.in-row").len() == 1 && s.says(".carried").contains("number 2"), "{}", s.says(".carried"));
    assert_eq!(order(&s), was, "not before it is let go");
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
    s.run(200.0);
    assert_eq!(order(&s), [was[2], was[0], was[1]]);
    assert!(s.all(".carried, .lands").is_empty());
    // A press that hardly moves is a press.
    let at = place(&mut s, 1, 0.5);
    s.pulls(at, (at.0 + 3.0, at.1));
    assert_eq!((order(&s), s.window.nova.desk.tab().map(|t| t.id)), (vec![was[2], was[0], was[1]], Some(was[0])));
    // Beside the talk that was in front, though the press brought its tab there.
    let pane = s.one(".pane");
    let [x, y, w, h] = s.rect(pane);
    let from = place(&mut s, 2, 0.5);
    s.pulls(from, (x + w * 0.9, y + h / 2.0));
    assert_eq!(s.window.nova.desk.tabs().len(), 2);
    assert_eq!(s.all(".pane").len(), 2, "both stand side by side");
    let tab = s.window.nova.desk.tab().unwrap();
    assert_eq!(tab.id, was[0]);
    // And its pane out of there again, onto the strip.
    let head = s.all(".pane-head h2")[1];
    let (from, plus) = (s.middle(head), s.one("#new-tab"));
    let [px, py, pw, _] = s.rect(plus);
    s.pulls(from, (px + pw + 40.0, py + 10.0));
    assert_eq!((s.window.nova.desk.tabs().len(), s.all(".pane").len()), (3, 1));
}

/// All of it between two pictures, as a quick hand does it on a computer that is busy.
#[test]
fn a_tab_that_is_flicked_onto_the_talk_lands_there_as_well() {
    let mut s = Screen::new();
    many(&mut s, 3);
    let was = order(&s);
    let front = s.window.nova.desk.tab().unwrap().id;
    let (tab, pane) = (s.all(".tab")[0], s.one(".pane"));
    let (from, [x, y, w, h]) = (s.middle(tab), s.rect(pane));
    let (pointer, mods, button) = (Default::default(), Modifiers::default(), PointerButton::Primary);
    let to = (x + w * 0.9, y + h / 2.0);
    s.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks: 1, pointer, mods });
    for part in [0.5, 1.0] {
        let (x, y) = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
    }
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
    s.run(200.0);
    assert_eq!((order(&s), s.all(".pane").len()), (was[1..].to_vec(), 2), "it stands beside the one that was in front");
    assert_eq!(s.window.nova.desk.tab().unwrap().id, front);
    let right = s.all(".pane")[1];
    assert!(s.rect(right)[0] > x + 100.0 && s.says(".pane-head").ends_with("number 0"), "{}", s.says(".pane-head"));
    assert!(s.all(".carried, .lands").is_empty());
}

#[test]
fn somebody_without_a_mouse_goes_to_a_tab_and_closes_it() {
    for key in [Key::Enter, Key::Space] {
        let mut s = Screen::new();
        many(&mut s, 3);
        let was = order(&s);
        let second = s.all(".tab")[1];
        s.window.ui.focus(second);
        s.key(key, Modifiers::default());
        assert_eq!(s.window.nova.desk.tab().map(|t| t.id), Some(was[1]));
        assert_eq!(s.window.ui.focused(), Some(s.one(".pane.on .field")), "and types there at once");
        let cross = s.all(".tab .cross")[1];
        s.window.ui.focus(cross);
        s.key(key, Modifiers::default());
        assert_eq!(order(&s), [was[0], was[2]]);
    }
}

/// What is in the hand is the tab, as large as it is and in the row, and there is a gap where it will stand.
#[test]
fn a_tab_in_the_hand_is_the_tab_and_the_others_make_room_for_it() {
    let mut s = Screen::new();
    many(&mut s, 4);
    let (was, before) = (order(&s), rects(&mut s));
    let y = before[3][1] + 12.0;
    s.carries((before[3][0] + 50.0, y), (before[1][0] + 60.0, y));
    s.run(400.0);
    let node = s.one(".carried");
    let held = s.rect(node);
    assert!((held[0] - before[1][0] - 10.0).abs() < 1.0, "it is held where it was taken: {held:?}");
    assert_eq!(
        (held[1], held[2].round(), held[3]),
        (before[3][1], before[3][2].round(), before[3][3]),
        "a whole tab, in the row"
    );
    let others = rects(&mut s);
    assert_eq!(others.len(), 3, "it stands there once, in the hand");
    let at: Vec<_> = others.iter().map(|it| it[0].round()).collect();
    assert_eq!(at, [before[0][0], before[2][0], before[3][0]].map(f32::round), "the second place is free");
    // Up and down it goes nowhere, and past the end no further than the row.
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerMove { x: 20.0, y: y + 8.0, pointer, mods });
    s.run(400.0);
    let node = s.one(".carried");
    let held = s.rect(node);
    assert!(held[1] == before[3][1] && held[0] >= before[0][0] - 9.0, "{held:?}");
    s.does(InputEvent::PointerMove { x: before[1][0] + 60.0, y, pointer, mods });
    s.does(InputEvent::PointerUp { x: before[1][0] + 60.0, y, button: PointerButton::Primary, pointer, mods });
    // The engine says something before the next picture, and the row is drawn once more for it.
    s.window.nova.my::<super::Closing>();
    s.frame();
    assert_eq!(order(&s), [was[0], was[3], was[1], was[2]]);
    let lands = rects(&mut s)[1];
    assert!(lands[0] > before[1][0] + 2.0, "it goes into its place from where the hand let it go: {lands:?}");
    s.run(400.0);
    assert_eq!(
        rects(&mut s).iter().map(|it| it[0].round()).collect::<Vec<_>>(),
        before.iter().map(|it| it[0].round()).collect::<Vec<_>>()
    );
}

/// Out of the row and back in one hand: over the talk it would stand beside that, and in the row it is a tab again.
#[test]
fn a_tab_goes_out_of_the_row_and_back_in_one_hand() {
    let mut s = Screen::new();
    many(&mut s, 3);
    let (was, before) = (order(&s), rects(&mut s));
    let (from, pane) = ((before[0][0] + 50.0, before[0][1] + 12.0), s.one(".pane"));
    let ([x, y, w, h], (pointer, mods)) = (s.rect(pane), Default::default());
    s.carries(from, (x + w * 0.9, y + h / 2.0));
    s.run(400.0);
    assert!(s.all(".carried:not(.in-row)").len() == 1 && s.all(".lands.in-pane").len() == 1);
    assert_eq!(
        (s.window.nova.desk.tab().unwrap().id, rects(&mut s).len()),
        (was[2], 2),
        "the talk that was in front is there again"
    );
    for part in [0.5, 1.0] {
        let to = (before[2][0] + 60.0, from.1);
        let (x, y) = (x + w * 0.9 + (to.0 - x - w * 0.9) * part, y + h / 2.0 + (to.1 - y - h / 2.0) * part);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(64.0);
    }
    assert!(s.all(".carried.in-row").len() == 1 && s.all(".lands").is_empty());
    assert_eq!(s.window.nova.desk.tab().unwrap().id, was[0], "and itself in front");
    s.does(InputEvent::PointerUp { x: before[2][0] + 60.0, y: from.1, button: PointerButton::Primary, pointer, mods });
    s.run(400.0);
    assert_eq!((order(&s), s.all(".pane").len()), (vec![was[1], was[2], was[0]], 1));
}

/// As in the list: what needs the person has the sign in the place of its picture, and what one has not read is bright.
#[test]
fn a_tab_says_that_it_needs_the_person_or_has_new_words_and_has_no_dot() {
    let mut s = Screen::new();
    let bright = |s: &Screen| s.each(".tab.bright");
    s.say("called Which red\nchoose Red, Green");
    s.until("it asks", |s| !s.all(".question").is_empty());
    s.press("#new-tab");
    s.say("called Slow one\nhold\nsay It is done");
    s.until("it works", |s| s.each(".tab").contains(&"Slow one".into()));
    s.press("#new-tab");
    s.until("the first one calls", |s| s.all(".tab .needs").len() == 1);
    let asks = s.all(".tab")[0];
    assert_eq!(
        (s.window.ui.query_all_in(asks, ".rests").unwrap().len(), bright(&s)),
        (0, vec!["Which red".to_owned(), "Slow one".into()]),
        "what works is bright too"
    );
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("new words", |s| s.all(".tab .done").len() == 1);
    assert_eq!(bright(&s).len(), 2);
    let color = |s: &Screen, at: usize| {
        s.window.ui.node(s.all(".tab")[at]).style().computed.color(stencil_ui::css::Property::Color)
    };
    assert_eq!(color(&s, 0), color(&s, 2), "as bright as the one in front");
    let slow = s.all(".tab")[1];
    s.press_with(slow, PointerButton::Primary);
    s.press("#new-tab");
    s.run(100.0);
    assert_eq!((bright(&s), s.all(".tab .done").len()), (vec!["Which red".to_owned()], 0), "it was read");
}

#[test]
fn after_a_close_two_presses_on_a_name_do_not_close_another_tab() {
    let mut s = Screen::new();
    many(&mut s, 4);
    let tab = s.all(".tab")[1];
    s.over(tab);
    s.run(200.0);
    let cross = s.part(tab, ".cross");
    s.press_with(cross, PointerButton::Primary);
    s.run(300.0);
    let left = order(&s);
    assert_eq!(left.len(), 3);
    let next = s.all(".tab")[1];
    s.press_with(next, PointerButton::Primary);
    s.run(300.0);
    let from = s.middle(next);
    s.carries(from, (700.0, 400.0));
    assert_eq!(s.all(".carried").len(), 1);
    s.key(Key::Escape, Modifiers::default());
    assert_eq!(order(&s), left);
}

#[test]
fn escape_cancels_a_drag_before_the_terminal_gets_it() {
    let mut s = Screen::new();
    many(&mut s, 1);
    s.press("#new-tab");
    s.press("#new-terminal");
    s.until("the terminal", |s| !s.all(".term-keys").is_empty());
    s.run(300.0);
    let from = s.middle(s.one(".tab.on"));
    s.carries(from, (700.0, 400.0));
    assert_eq!(s.all(".carried").len(), 1);
    s.key(Key::Escape, Modifiers::default());
    // In no hand any more, and gone when it is home.
    assert!(s.all(".carried:not(.returns)").is_empty());
    s.run(400.0);
    assert!(s.all(".carried").is_empty());
}

#[test]
fn escape_puts_it_back() {
    let mut s = Screen::new();
    many(&mut s, 2);
    let was = order(&s);
    let [a, b] = [0, 1].map(|at| {
        let node = s.all(".tab")[at];
        s.rect(node)
    });
    s.carries((b[0] + 40.0, b[1] + 10.0), (a[0] + 4.0, a[1] + 10.0));
    s.key(Key::Escape, Modifiers::default());
    assert!(s.all(".carried").is_empty());
    s.run(400.0);
    assert_eq!(rects(&mut s), [a, b], "each is where it was");
    let (pointer, mods) = Default::default();
    s.does(InputEvent::PointerUp { x: a[0] + 4.0, y: a[1] + 10.0, button: PointerButton::Primary, pointer, mods });
    s.run(64.0);
    assert_eq!(order(&s), was);
}

#[test]
fn a_session_is_pulled_out_of_the_list_beside_the_talk_and_into_a_group() {
    let mut s = Screen::new();
    many(&mut s, 2);
    let other = s.all(".session:not(.on) .what")[0];
    let (from, pane) = (s.middle(other), s.one(".pane"));
    let [x, y, w, h] = s.rect(pane);
    // Over the box itself it would be a chip in that, so it is let go above the box.
    s.pulls(from, (x + w / 2.0, y + h * 0.75));
    assert_eq!(s.all(".pane").len(), 2, "one over the other");
    s.window.nova.act(|d| d.make_group("Launch"));
    s.until("the group", |s| !s.all(".group").is_empty());
    let group = s.window.ui.get_element_by_id("group-Launch").unwrap();
    let line = s.all(".session .what")[0];
    let (from, to) = (s.middle(line), s.middle(group));
    s.pulls(from, to);
    let desk = &s.window.nova.desk;
    let there = (0..).map_while(|at| desk.group(at)).find(|g| g.name == "Launch").map(|g| g.count);
    assert_eq!(there, Some(1));
    assert!(matches!(desk.front(), View::Thing(_)));
}

/// A Mac draws its own three at the left, and in full screen they are gone. Elsewhere they are ours, at the right.
#[test]
fn a_mac_has_its_own_buttons_and_nothing_lies_under_them_however_large_all_is() {
    let mut s = Screen::new();
    assert_eq!(s.all(".system button").len(), if cfg!(target_os = "macos") { 0 } else { 3 });
    let root = s.window.ui.root();
    for (size, theirs) in [(100, 80.0), (80, 80.0), (150, 80.0), (150, 0.0)] {
        s.window.ui.set_style(root, format!("--tl-inset: {theirs}px"));
        s.window.nova.act(|d| {
            while d.size() != size {
                d.resize(if d.size() < size { 1 } else { -1 });
            }
        });
        s.run(400.0);
        let first = s.one("#control");
        let ([x, ..], least) = (s.rect(first), 8.0 * f32::from(size) / 100.0);
        assert!((x - least.max(theirs)).abs() <= 1.0, "at {size} % it begins at {x} beside {theirs}");
    }
}

/// The whole name where it fits, and one or two words of it where it does not, so that all of them can be read. Nothing is
/// cut as long as the short one fits.
#[test]
fn a_tab_says_its_whole_name_where_that_fits_and_else_the_short_one() {
    let mut s = Screen::new();
    many(&mut s, 3);
    let all: Vec<_> = s.window.nova.desk.tabs().iter().filter_map(|it| it.main.thing()).collect();
    let names = ["Launch page", "Fix the checkout page", "Move the shop to the new address before Monday"];
    all.iter().zip(names).for_each(|(it, name)| s.window.nova.act(|d| d.rename(*it, name)));
    s.over_nothing();
    let says = |s: &mut Screen, wide: f32| {
        sized(s, wide, 700.0);
        s.run(300.0);
        s.each(".tab .fades")
    };
    assert_eq!(says(&mut s, 1240.0), ["Launch page", "Fix the checkout page", "Shop"]);
    assert_eq!(says(&mut s, 700.0), ["Launch page", "Checkout page", "Shop"]);
    let ends = s.all(".tab").into_iter().map(|tab| s.part(tab, ".fades")).collect::<Vec<_>>();
    assert!(ends.into_iter().all(|it| s.window.ui.max_scroll(it).x < 1.0), "none of them is cut");
}

/// A press on a tab takes no word from its name: the cross lies over the end of that (#747). In a crowded row the one in front is
/// wider than the others, and may say more.
#[test]
fn a_press_on_a_tab_makes_its_name_no_shorter() {
    let mut s = Screen::new();
    many(&mut s, 5);
    let all: Vec<_> = s.window.nova.desk.tabs().iter().filter_map(|it| it.main.thing()).collect();
    let names = [
        "The checkout is slow",
        "Refund the double charge",
        "Put in the spring prices",
        "Clean up the order form",
        "Make the photos small",
    ];
    all.iter().zip(names).for_each(|(it, name)| s.window.nova.act(|d| d.rename(*it, name)));
    s.over_nothing();
    let mut same = 0;
    for wide in [1440.0, 1340.0, 1240.0, 1100.0, 1000.0, 900.0] {
        sized(&mut s, wide, 700.0);
        s.window.nova.act(|d| d.go(View::Thing(all[4])));
        s.run(300.0);
        for (at, it) in all.iter().enumerate() {
            let was = s.each(".tab .fades").swap_remove(at);
            s.window.nova.act(|d| d.go(View::Thing(*it)));
            s.run(300.0);
            let is = s.says(".tab.on .fades");
            assert!(is.chars().count() >= was.chars().count(), "at {wide} a press made {was:?} into {is:?}");
            same += usize::from(is == was);
            let tab = s.one(".tab.on");
            let (cross, tab) = (s.rect(s.part(tab, ".cross")), s.rect(tab));
            assert!(cross[0] + cross[2] <= tab[0] + tab[2], "the cross is in it at {wide}");
        }
    }
    assert!(same > 5, "with room each keeps the name it had: {same}");
}

/// The cross has room only while one sees it.
#[test]
fn a_name_goes_to_the_end_of_its_tab_until_its_cross_comes() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.rename(thing, "A name that is longer than any tab has room for"));
    s.press("#new-tab");
    s.over_nothing();
    s.run(300.0);
    let ends = |s: &mut Screen, what: &str| {
        let node = s.all(&format!(".tab:not(.on) {what}"))[0];
        let [x, _, w, _] = s.rect(node);
        [x, x + w]
    };
    let whole = {
        let node = s.all(".tab:not(.on)")[0];
        s.rect(node)
    };
    // What fades reaches 8 further than the room it has.
    assert_eq!(ends(&mut s, ".fades")[1] - 8.0, whole[0] + whole[2] - 10.0);
    let tab = s.all(".tab:not(.on)")[0];
    s.over(tab);
    s.run(100.0);
    let cross = ends(&mut s, ".cross");
    assert_eq!((ends(&mut s, ".fades")[1], cross[1]), (cross[0], whole[0] + whole[2] - 10.0));
    // Nor does its name grow once more while it goes.
    s.tap(".tab:hover .cross");
    s.frame();
    assert!(!s.all(".tab-place.bye").is_empty() && ends(&mut s, ".fades")[1] <= cross[0]);
}

/// Where the short name is how the whole one begins, more of its words stand there as long as they fit: no hole beside it,
/// no word cut, and none at the end that waits for the next.
#[test]
fn a_short_name_goes_on_by_whole_words_where_there_is_room() {
    let mut s = Screen::new();
    many(&mut s, 2);
    let all: Vec<_> = s.window.nova.desk.tabs().iter().filter_map(|it| it.main.thing()).collect();
    let whole = "Weekly prices of all the shops in Europe by Monday";
    all.iter().for_each(|it| s.window.nova.act(|d| d.rename(*it, whole)));
    s.over_nothing();
    s.run(300.0);
    let says = s.each(".tab:not(.on) .fades");
    assert_eq!(says, ["Weekly prices of all"]);
    let end = s.one(".tab:not(.on) .fades");
    assert!(s.window.ui.max_scroll(end).x < 1.0, "it is not cut");
    many_more(&mut s, 8);
    s.over_nothing();
    // At 1440 they are under 100 now, and a word may fade there.
    sized(&mut s, 1700.0, 900.0);
    s.run(300.0);
    for name in s.all(".tab:not(.on) .fades") {
        assert!(s.window.ui.max_scroll(name).x < 1.0, "{:?} is cut", s.window.ui.text_content(name));
        assert!(!s.window.ui.text_content(name).is_empty());
    }
}

/// A page called "How did last week go?" said "last", where there was room for four words.
#[test]
fn the_name_of_a_page_gets_shorter_word_by_word() {
    let name = "How did last week go?";
    let all: Vec<_> = super::Said::new(name, name).ways().collect();
    assert_eq!(all[..2], [name, "How did last week"]);
    assert!(all.iter().all(|it| name.contains(it)) && all.last().unwrap().split(' ').count() == 1, "{all:?}");
    let session: Vec<_> = super::Said::new("Weekly prices of all the shops", "Weekly prices").ways().collect();
    assert_eq!(session[..3], ["Weekly prices of all the shops", "Weekly prices of all", "Weekly prices"]);
}

/// Half an hour with ten tabs: "Lamp 3" beside "Lamp 7" said "3". That tells which one it is, and not what.
#[test]
fn what_differs_only_by_its_number_says_what_it_is_too() {
    let names = ["Lamp 3", "Lamp 7 with a very long name", "Lamp and Linen", "Page 12 of the order"];
    let said = names.map(|it| super::Said::new(it, it.split(" with").next().unwrap()));
    let ways = |at: usize| said[at].from_there(&said).map(|it| it.ways().collect::<Vec<_>>());
    assert_eq!(ways(0).unwrap().first(), Some(&"Lamp 3"));
    assert_eq!(ways(0).unwrap().last(), Some(&"3"), "where nothing else fits");
    let seven = ways(1).unwrap();
    assert!(seven.contains(&"Lamp 7") && seven.iter().all(|it| it.contains('7')), "{seven:?}");
    assert_eq!(ways(2).unwrap().first(), Some(&"Linen"), "a word says enough");
    assert_eq!(ways(3), None);
}

/// "Results - 2025" beside "Results - 2026" said "- 2025", and "Week of 3" said "of 3". A dash and a small word say as little
/// as nothing.
#[test]
fn the_word_before_a_number_is_one_that_says_what_it_is() {
    let first = |names: [&'static str; 2]| {
        let said = names.map(|it| super::Said::new(it, it));
        said[0].from_there(&said).unwrap().ways().next().unwrap().to_owned()
    };
    assert_eq!(first(["Results - 2025", "Results - 2026"]), "Results - 2025");
    assert_eq!(first(["Plan for the week of 3", "Plan for the week of 10"]), "week of 3");
    assert_eq!(first(["Lamp 3 4", "Lamp 3 5"]), "Lamp 3 4");
    assert_eq!(first(["The lamps 3", "The lamps 4"]), "lamps 3");
    assert_eq!(first(["3 - 1", "3 - 2"]), "1", "nothing there says what it is");
}

/// Read an hour with 25 tabs: "This week -", "Accounts -", and "Harbour" for three new letters.
#[test]
fn a_page_says_what_it_is_about_before_its_site_and_never_ends_with_a_dash() {
    use crate::pages::tests::{page, says};
    use nova_pages::News;
    let mut s = Screen::new();
    page(&mut s);
    let mut wrong = vec![];
    for (name, at, about, last) in [
        ("Inbox (3) - Harbour Mail", "https://mail.example/", "Inbox (3)", "Inbox"),
        ("This week - Fieldwork", "https://tickets.example/", "This week", "week"),
        ("Accounts | Riverside Bank", "https://bank.example/", "Accounts", "Accounts"),
        ("Lamp 3 \u{2013} Lamp and Linen", "https://shop.example/", "Lamp 3", "Lamp"),
        ("Tides \u{2014} The Open Book", "https://wiki.example/", "Tides", "Tides"),
        ("The export stops at 10,000 rows - Fieldwork", "https://tickets.example/311", "The export", "export"),
        // The site stands in front.
        ("Fieldwork - The export stops", "https://fieldwork.example/311", "The export stops", "export"),
        ("The Morning Sheet", "https://news.example/", "The Morning", "Morning"),
    ] {
        says(&mut s, News::Address(at.into()));
        says(&mut s, News::Title(name.into()));
        says(&mut s, News::Loaded { ok: true });
        s.until("its name", |s| s.window.nova.desk.tabs().iter().any(|it| it.look.name == name));
        let tabs = s.window.nova.desk.tabs();
        let tab = tabs.iter().find(|it| it.look.name == name).unwrap();
        let ways: Vec<_> = super::Said::new(tab.look.name, &tab.short).ways().collect();
        let less = &ways[1..];
        let ends = less.iter().any(|it| it.ends_with([' ', '-', '|', '\u{2013}', '\u{2014}']));
        if ways[0] != name || ends || !less.contains(&about) || !less.last().is_some_and(|it| it.contains(last)) {
            wrong.push((name, ways.join(" / ")));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The one in front is what one looks at: a word of it stands whole, while those beside it get narrower.
#[test]
fn the_one_in_front_keeps_a_whole_word_when_it_gets_tight() {
    let mut s = Screen::new();
    many(&mut s, 9);
    let home = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.rename(home, "Cleaning"));
    s.over_nothing();
    for wide in [1440.0, 1280.0, 1100.0, 1000.0] {
        sized(&mut s, wide, 700.0);
        s.run(300.0);
        let name = s.one(".tab.on .fades");
        assert!(s.window.ui.max_scroll(name).x < 1.0, "it is cut at {wide}");
    }
}

/// Names as people have them: none is one word, and some begin alike.
const WORK: [&str; 16] = [
    "Refund twice in March",
    "Opening hours on Sundays",
    "Invoice 2041 for the bakery",
    "Move the shop to Postgres",
    "Login breaks on Safari 19",
    "Photos for the spring menu",
    "Login page in Dutch",
    "Why is checkout slow",
    "Newsletter for the harbour fair",
    "Delivery map for Tuesday",
    "Stock count after Christmas",
    "Payroll for the new drivers",
    "Reply to the tax office",
    "Price list for wholesale",
    "Backup of the till",
    "Van booked twice on Friday",
];

/// So many of them stand in tabs, and the last one is in front.
fn work(s: &mut Screen, count: usize) {
    many(s, 1);
    let front = s.window.nova.here().unwrap();
    let (space, now) = (s.window.nova.desk.thing(front).unwrap().workspace, s.window.nova.desk.now());
    let all: Vec<_> = WORK[1..count]
        .iter()
        .map(|name| {
            let mut it = Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, (*name).into(), now);
            it.rev = 1;
            it
        })
        .collect();
    s.window.nova.act(|d| {
        d.rename(front, WORK[0]);
        d.hear(
            nova_desk::HERE,
            Down::Rows { rev: 0, rows: all.iter().cloned().map(Row::Thing).collect(), anew: false },
        );
        all.iter().for_each(|it| {
            d.new_tab(Strip::Agent);
            d.go(View::Thing(it.id));
        });
    });
    s.over_nothing();
    s.run(300.0);
}

/// Seven stood in the row and eight in the list at 1440: "you can press a decent amount before you have drop-downs".
#[test]
fn twelve_stand_in_the_row_at_1440_and_eight_at_900_before_a_list_comes() {
    let mut s = Screen::new();
    work(&mut s, 12);
    // At 900 the whole list at the left leaves 530 for the tabs: that is six of 72. With the slim one there are eight.
    for (wide, least, slim) in [(1440.0, 12, false), (900.0, 6, false), (900.0, 8, true)] {
        sized(&mut s, wide, 800.0);
        if slim {
            s.window.nova.act(|d| d.run(Command::List));
        }
        s.run(300.0);
        let (all, front) = (rects(&mut s), s.one(".tab.on"));
        assert!(all.len() >= least, "{} at {wide}", all.len());
        assert_eq!(s.all("#more-tabs").is_empty(), all.len() == 12);
        assert!(s.rect(front)[2] >= 139.9, "the one in front keeps its room at {wide}");
        for tab in s.all(".tab:not(.on)") {
            let ([x, _, w, _], word) = (s.rect(tab), s.part(tab, ".fades"));
            let ([left, _, long, _], says) = (s.rect(word), s.window.ui.text_content(word));
            // What is not seen of it fades away over its last points, before the next one begins.
            assert!(says.chars().count() >= 3 && long >= 40.0 && w >= 71.9, "{says:?} has {long} of {w} at {wide}");
            assert!(left >= x && left + long <= x + w + super::GAP + 0.1, "{says:?} runs into the next at {wide}");
        }
    }
    let first = s.all(".tab")[0];
    let [x, y, w, h] = s.rect(first);
    s.press_at(x + w / 2.0, y + h / 2.0, PointerButton::Primary);
    s.run(300.0);
    let front = s.one(".tab.on .fades");
    assert!(
        s.says(".tab.on .fades").starts_with("Refund") && s.window.ui.max_scroll(front).x < 1.0,
        "whole words in front"
    );
}

/// Out over the edge of the window the hand still has it. Let go at the edge nothing happened, and back in the row it lands.
/// Farther out it gets a window of its own: `over::tests::a_tab_that_is_let_go_outside_gets_a_window_of_its_own`.
#[test]
fn a_tab_that_leaves_the_window_in_the_hand_is_not_lost() {
    let mut s = Screen::new();
    sized(&mut s, 1440.0, 800.0);
    work(&mut s, 6);
    let (was, before, front) = (order(&s), rects(&mut s), s.window.nova.desk.tab().unwrap().id);
    let from = (before[1][0] + 30.0, before[1][1] + 12.0);
    let (pointer, mods, button) = (Default::default(), Modifiers::default(), PointerButton::Primary);
    // On Windows it is wider by its three buttons: there 1460 was a place in it, and the tab landed beside the talk.
    let body = s.window.ui.body();
    let right = s.rect(body)[2] + 20.0;
    for out in [(700.0, -20.0), (-20.0, 400.0), (right, 300.0), (700.0, 820.0)] {
        s.carries(from, out);
        s.run(200.0);
        s.does(InputEvent::PointerUp { x: out.0, y: out.1, button, pointer, mods });
        s.run(400.0);
        assert_eq!((order(&s).len(), s.all(".pane").len()), (6, 1), "let go at {out:?}");
        assert!(s.all(".carried, .lands").is_empty(), "nothing stays in the air at {out:?}");
        assert!(s.window.nova.desk.tab().is_some());
    }
    let (now, there) = (order(&s), rects(&mut s));
    let from = (there[0][0] + 30.0, from.1);
    s.carries(from, (1700.0, 400.0));
    s.run(100.0);
    let to = (there[3][0] + 40.0, from.1);
    s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
    s.run(100.0);
    assert_eq!(s.all(".carried.in-row").len(), 1, "back in the row it is a tab again");
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
    s.run(400.0);
    let end = order(&s);
    assert!(end.len() == was.len() && end != now && end[0] == now[1], "{now:?} {end:?} {front}");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_tab_in_the_hand() {
    let mut s = Screen::new();
    work(&mut s, 14);
    s.shots("work-14", &[(1440.0, 800.0), (900.0, 700.0)], 300.0);
    s.window.nova.act(|d| d.run(Command::List));
    s.shots("work-14-slim", &[(900.0, 700.0)], 300.0);
    s.window.nova.act(|d| d.run(Command::List));
    sized(&mut s, 1440.0, 800.0);
    s.run(300.0);
    let (tabs, pane) = (rects(&mut s), s.one(".pane"));
    let ([x, y, w, h], up) = (s.rect(pane), tabs[2][1] + 12.0);
    let (pointer, mods, button) = (Default::default(), Modifiers::default(), PointerButton::Primary);
    let way = [
        ("along", tabs[7][0] + 30.0, up),
        ("beside", x + w * 0.9, y + h / 2.0),
        ("below", x + w / 2.0, y + h * 0.9),
        ("out", 1600.0, 300.0),
        ("back", tabs[5][0] + 30.0, up),
    ];
    s.carries((tabs[2][0] + 30.0, up), (way[0].1, way[0].2));
    for (name, x, y) in way {
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(48.0);
        s.shot(&format!("hand-{name}-moves"));
        s.run(300.0);
        s.shot(&format!("hand-{name}"));
    }
    s.does(InputEvent::PointerUp { x: way[4].1, y: up, button, pointer, mods });
    s.run(300.0);
    s.shot("hand-landed");
}

/// The one in front takes from the others what its whole name needs. They share what is left alike, down to their
/// pictures, and it glides there from where it was.
#[test]
fn the_one_in_front_has_its_whole_name_before_the_others_have_theirs() {
    let mut s = Screen::new();
    many(&mut s, 7);
    let all: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| (it.id, it.main.thing().unwrap())).collect();
    let names =
        ["Refund rules", "Launch page", "Mend the login", "Which colour", "Old invoices", "Sum", "Faster search"];
    all.iter().zip(names).for_each(|(it, name)| s.window.nova.act(|d| d.rename(it.1, name)));
    s.over_nothing();
    for wide in [1440.0, 1200.0, 1000.0, 900.0] {
        sized(&mut s, wide, 700.0);
        for at in [6, 2, 5] {
            s.window.nova.act(|d| d.go_tab(all[at].0));
            s.run(300.0);
            // Where not all have more than 72 it keeps 140, and says as many whole words as that holds.
            if wide > 900.0 {
                assert_eq!(s.each(".tab.on .fades"), [names[at]], "at {wide}");
            }
            assert!(names[at].starts_with(&s.says(".tab.on .fades")) && !s.says(".tab.on .fades").is_empty());
            let cut = s.one(".tab.on .fades");
            assert!(s.window.ui.max_scroll(cut).x < 1.0, "{} is cut at {wide}", names[at]);
            let front = s.one(".tab.on");
            let front = s.rect(front)[2];
            let others = s.all(".tab:not(.on)").into_iter().map(|it| s.rect(it)[2]).collect::<Vec<_>>();
            assert!(others.iter().all(|it| (it - others[0]).abs() < 0.1 && *it >= 71.9), "{others:?} at {wide}");
            assert!(front >= others[0] && front <= 200.1, "{front} beside {others:?}");
        }
    }
    sized(&mut s, 1440.0, 700.0);
    s.run(300.0);
    let before = rects(&mut s);
    s.window.nova.act(|d| d.go_tab(all[2].0));
    let way: Vec<_> = films(&mut s, 14).into_iter().map(|it| it[6]).collect();
    assert!(
        way.windows(2).all(|two| two[1] >= two[0] - 0.1 && two[1] - two[0] < 60.0),
        "one glide: {before:?} {way:?}"
    );
    assert_eq!(way[10], way[13], "and it stands after 160 ms: {way:?}");
}

/// How a session can stand, and what it is called.
const STANDS: [(&str, &str); 7] = [
    ("asks", "Which red"),
    ("done", "Launch page"),
    ("failed", "Mend the login"),
    ("works", "Faster search"),
    ("waits", "Nightly build"),
    ("limit", "Old invoices"),
    ("read", "Refund rules"),
];

/// So many sessions in their tabs, and only then each of them stands in one of these ways: whatever is in front is read.
fn standing(s: &mut Screen, count: usize) -> Vec<ThingId> {
    s.say("say Hello");
    // Else its end comes while another one is in front, and its tab says "done" too.
    s.until("an answer, and its end", |s| !s.says(".answer").is_empty() && s.window.nova.desk.running().is_empty());
    let (front, now) = (s.window.nova.here().unwrap(), s.window.nova.desk.now());
    let space = s.window.nova.desk.thing(front).unwrap().workspace;
    let mut all: Vec<_> = (0..count)
        .map(|n| {
            let name = STANDS[n % STANDS.len()].1;
            let mut it =
                Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - n as i64 * 60_000);
            it.rev = 1;
            it
        })
        .collect();
    let rows = |s: &mut Screen, all: &[Thing]| {
        let rows = all.iter().cloned().map(Row::Thing).collect();
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
        s.run(64.0);
    };
    rows(s, &all);
    for it in &all {
        s.window.nova.act(|d| {
            d.new_tab(Strip::Agent);
            d.go(View::Thing(it.id));
        });
        s.run(32.0);
    }
    s.window.nova.act(|d| d.go(View::Thing(front)));
    for (n, it) in all.iter_mut().enumerate() {
        it.rev = 2;
        it.mark = match STANDS[n % STANDS.len()].0 {
            "asks" => Mark::Asks,
            "done" => Mark::Fresh,
            "failed" | "limit" => Mark::Stopped,
            "works" => Mark::Working { work: Work::Run },
            _ => Mark::Seen,
        };
        match STANDS[n % STANDS.len()].0 {
            "waits" => {
                it.background =
                    Some(nova_model::Background { count: 1, names: vec!["npm run build".into()], serves: false })
            }
            "limit" => it.limit = Some(nova_model::AtLimit { until: Some(now + 3 * 3_600_000) }),
            _ => {}
        }
        it.times.note(&it.mark, now - 95_000);
    }
    rows(s, &all);
    s.over_nothing();
    s.run(400.0);
    all.into_iter().map(|it| it.id).collect()
}

fn tab_of(s: &Screen, id: ThingId) -> NodeId {
    let at = s.window.nova.desk.tabs().iter().position(|it| it.main.thing() == Some(id)).unwrap();
    s.all(".tab")[at]
}

/// How far a session is one sees on its tab as well as in the list: the same sign in the same colour.
#[test]
fn a_tab_has_the_sign_that_its_session_has_in_the_list() {
    let mut s = Screen::new();
    sized(&mut s, 1900.0, 900.0);
    let all = standing(&mut s, STANDS.len());
    let color = |s: &Screen, node: NodeId| s.window.ui.node(node).style().computed.color(Property::Color);
    let mut signs = vec![];
    for (id, (how, name)) in all.iter().zip(STANDS) {
        let (tab, row) = (tab_of(&s, *id), s.window.ui.get_element_by_id(&format!("side-{id}")).unwrap());
        assert_eq!(s.window.ui.text_content(s.part(tab, ".fades")), name);
        let sign = |of: NodeId, at: &str| s.window.ui.query_all_in(of, at).unwrap().first().copied();
        let (here, there) = (
            sign(tab, ".sign :is(.mark > :not(.rests) .ico, .glyph)"),
            sign(row, ".stands :is(.ico:not(.idle), .glyph)"),
        );
        let looks = |it: Option<NodeId>| it.map(|it| (color(&s, it), s.window.ui.has_class(it, "glyph")));
        assert_eq!(looks(here), looks(there), "{how}");
        signs.extend(here.map(|it| (how, color(&s, it))));
    }
    assert_eq!(
        signs.iter().map(|it| it.0).collect::<Vec<_>>(),
        ["asks", "done", "failed", "works", "waits", "limit"],
        "{signs:?}"
    );
}

/// One looks at it, so it is no news that it is done.
#[test]
fn a_tab_in_front_never_says_done() {
    let mut s = Screen::new();
    let all = standing(&mut s, 3);
    let done = |s: &Screen| s.all(".tab .sign .done").len();
    assert_eq!(done(&s), 1);
    let tab = tab_of(&s, all[1]);
    s.press_with(tab, PointerButton::Primary);
    assert_eq!(done(&s), 0, "in the first picture");
    let mut it = s.window.nova.desk.thing(all[1]).unwrap().clone();
    (it.rev, it.mark) = (9, Mark::Fresh);
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false }));
    for _ in 0..20 {
        s.frame();
        assert_eq!(done(&s), 0, "nor when it ends while one looks at it");
    }
}

/// "Old invoi" and "Which r" stood there. Where nothing that a tab can say fits, it says one word, and only that fades.
#[test]
fn a_name_that_does_not_fit_is_never_cut_behind_its_first_word() {
    let mut s = Screen::new();
    standing(&mut s, 11);
    for wide in [1440.0, 1200.0, 900.0] {
        sized(&mut s, wide, 660.0);
        s.over_nothing();
        s.run(400.0);
        let all = s.all(".tab:not(.on):not(.tiny) .fades");
        assert!(all.len() > 2, "{wide}");
        for it in all {
            let says = s.window.ui.text_content(it);
            assert!(!says.contains(' ') || s.window.ui.max_scroll(it).x < 1.0, "{wide}: {says} is cut");
        }
    }
}

/// The list of forty tabs is longer than its place: it goes on under a soft end, and its last row stands there whole.
#[test]
fn a_menu_that_is_longer_than_its_place_ends_softly() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 660.0, 2.0);
    standing(&mut s, 39);
    s.press("#more-tabs");
    s.run(400.0);
    let menu = s.one(".all-open");
    let [x, y, w, h] = s.rect(menu);
    assert!(s.window.ui.scroll_size(menu).h > h, "there is more to scroll to");
    // How far the lightest dot of a name is from the darkest one. Names have one color, and signs have many.
    let strong = |s: &mut Screen, y: f32, high: f32| {
        let all: Vec<_> =
            crate::tests::dots(&s.image(), [x + 40.0, y, w / 2.0 - 24.0, high]).iter().map(|it| it.0[0]).collect();
        all.iter().max().unwrap() - all.iter().min().unwrap()
    };
    let (row, end) = (strong(&mut s, y + 100.0, 32.0), strong(&mut s, y + h - 10.0, 9.0));
    assert!(row > 150 && end < row / 2, "{row} in the middle, {end} at the end");
    s.window.ui.scroll_to(menu, 0.0, 9000.0, stencil_ui::ScrollBehavior::Auto);
    s.run(400.0);
    let last = *s.all(".all-open .all-go").last().unwrap();
    let [_, top, _, high] = s.rect(last);
    assert!(top + high <= y + h && strong(&mut s, top, high) > row - 30, "the last one is there, whole");
}

/// The ring of one at work is smaller than the other signs. In the list of all tabs its name began further left than theirs (#747).
#[test]
fn in_the_list_of_all_tabs_every_name_begins_at_one_place() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 660.0, 1.0);
    standing(&mut s, 12);
    s.press("#more-tabs");
    s.run(400.0);
    let mut at: Vec<_> =
        s.all(".all-open .all-go > .fades").into_iter().map(|it| s.rect(it)[0].round() as i32).collect();
    assert!(at.len() > 8 && !s.all(".all-open .all-go > .glyph").is_empty(), "one of them works: {at:?}");
    at.dedup();
    assert_eq!(at.len(), 1, "{at:?}");
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_tabs() {
    for count in [3, 9, 12, 20, 40] {
        let mut s = Screen::new();
        sized(&mut s, 1440.0, 900.0);
        standing(&mut s, count - 1);
        s.shots(&format!("tabs-{count}"), &[(1920.0, 660.0), (1440.0, 660.0), (900.0, 660.0)], 500.0);
        if count == 40 {
            s.press("#more-tabs");
            s.run(400.0);
            s.shot("tabs-more-900");
        }
    }
}

/// The names of all but the one in front.
fn names(s: &Screen) -> Vec<String> {
    s.each(".tab-place:not(.bye) .tab:not(.on) .fades")
}

/// "Never squeeze words": each that stands in the row can be read, and the rest is in the list. Only where not even one name
/// fits beside the one in front they are signs, side by side.
#[test]
fn a_tab_in_the_row_says_its_name_and_the_rest_stands_in_the_list() {
    let mut s = Screen::new();
    standing(&mut s, 11);
    page(&mut s, "a");
    let mut fewest = (f32::MAX, 13);
    for wide in (380..=2300).rev().step_by(40) {
        sized(&mut s, wide as f32, 700.0);
        s.run(200.0);
        assert!(!s.says(".tab.on .fades").is_empty(), "the one in front has its name at {wide}");
        let (says, all) = (names(&s), rects(&mut s));
        let others: Vec<_> = s.all(".tab:not(.on)").into_iter().map(|it| s.rect(it)[2]).collect();
        let more = s.says("#more-tabs").parse().unwrap_or(0);
        assert_eq!(all.len() + more, 13, "each stands in one of the two at {wide}");
        if wide >= 560 {
            // Where the list at the left goes away the tabs have more room in a narrower window.
            let (tabs, hold) = (s.one("#tabs"), s.one("#hold"));
            let room = s.rect(tabs)[2] + s.rect(hold)[2] + if more > 0 { 48.0 } else { 0.0 };
            assert!(all.len() > 1 && (room > fewest.0 || all.len() <= fewest.1), "{} in {room} at {wide}", all.len());
            fewest = (room, all.len());
            assert!(says.iter().all(|it| !it.is_empty()), "{says:?} at {wide}");
            assert!(others.iter().all(|it| *it >= 71.9), "{others:?} at {wide}");
        } else if says.iter().all(String::is_empty) {
            assert!(others.iter().all(|it| *it == 34.0), "{others:?} at {wide}");
            // The line before the pages is the only other thing between them.
            assert!(all.windows(2).all(|two| two[1][0] - two[0][0] - two[0][2] <= 17.0), "no gap: {all:?} at {wide}");
        }
    }
    assert!(names(&s).iter().all(String::is_empty), "at last they are signs: {:?}", names(&s));
}

/// Which tabs stand in the row.
fn stand(s: &Screen) -> Vec<String> {
    s.all(".tab-place:not(.bye) .tab")
        .into_iter()
        .map(|it| s.window.ui.attr(it, "id").unwrap().text().unwrap().into_owned())
        .collect()
}

/// Whoever goes from tab to tab has the same ones before them, also when one came out of the list. One more puts one into it,
/// in one movement, and what is closed with the pointer changes no width until that leaves.
#[test]
fn the_same_tabs_stand_in_the_row_while_one_goes_from_one_to_the_next() {
    let mut s = Screen::new();
    standing(&mut s, 6);
    // The narrowest window in which all stand.
    let border = (900..2400)
        .step_by(10)
        .find(|wide| {
            sized(&mut s, *wide as f32, 700.0);
            s.run(200.0);
            stand(&s).len() == 7
        })
        .unwrap();
    let all = stand(&s);
    for tab in order(&s) {
        s.window.nova.act(|d| d.go_tab(tab));
        s.run(200.0);
        assert_eq!(stand(&s), all, "at {border}");
    }
    s.press("#new-tab");
    let way = films(&mut s, 14);
    // An empty one would go when it is left.
    s.types("Half a sentence");
    let third: Vec<_> = way.iter().map(|it| it[2]).collect();
    assert!(third.windows(2).all(|two| (two[1] - two[0]).abs() < 12.0) && third[10] == third[13], "{third:?}");
    s.run(200.0);
    let new = stand(&s);
    assert!(new.len() < 8 && new[..new.len() - 1] == all[..new.len() - 1], "the new one is there: {new:?}");
    for id in new.iter().rev().chain(&new) {
        s.press(&format!("#{id}"));
        s.run(200.0);
        assert_eq!(stand(&s), new, "nothing comes or goes at {border}");
    }
    // Closed with the pointer: those before it stay where they are.
    let was = rects(&mut s);
    let last = new.len() - 1;
    s.press(&format!("#{} .cross", new[last]));
    s.run(300.0);
    assert_eq!(rects(&mut s)[..last], was[..last], "nothing slides away from the hand");
    s.over_nothing();
    s.run(300.0);
    assert_eq!(stand(&s), all, "and all have room again");
}

/// All of its name is said to whoever rests on it, however narrow it is.
#[test]
fn a_tab_without_its_name_tells_it_whole_under_the_pointer() {
    let mut s = Screen::new();
    standing(&mut s, 2);
    let tab = as_signs(&mut s)[0];
    assert_eq!(s.window.ui.text_content(s.part(tab, ".fades")), "");
    let says = |what| s.window.ui.attr(tab, what).and_then(|it| it.text()).unwrap().into_owned();
    let (id, title) = (says("id"), says("title"));
    let desk = &s.window.nova.desk;
    let its = desk.tabs().into_iter().find(|it| format!("tab-{}", it.id) == id).unwrap();
    let whole = its.main.thing().and_then(|it| desk.thing(it)).map_or("New tab", |it| &it.name);
    assert!(title.starts_with(whole), "{title} for {whole}");
}

/// Those without room are tabs too: their lines have the same signs, in their colours.
#[test]
fn the_list_of_those_without_room_says_how_each_of_them_stands() {
    let mut s = Screen::new();
    standing(&mut s, 28);
    sized(&mut s, 900.0, 700.0);
    s.run(200.0);
    s.press("#more-tabs");
    s.run(200.0);
    let all = |what: &str| s.all(&format!(".all-go {what}"));
    for (what, color) in
        [(".needs .ico", "--ask"), (".done .ico", "--good"), (".cut .ico", "--stopped"), (".held .ico", "--step")]
    {
        let style = &s.window.ui.node(*all(what).first().unwrap_or_else(|| panic!("no {what}"))).style().computed;
        assert_eq!(Some(style.color(Property::Color)), style.var_color(color), "{what}");
    }
    assert!(all("> .glyph").len() >= 2, "and what works its ring");
}

/// For each tab all others were asked for the word that tells them, those in the list too. So the work grew with the square
/// of how many there are.
#[test]
fn four_times_as_many_tabs_are_no_more_than_five_times_the_work() {
    let mut s = Screen::new();
    let mut told = vec![];
    for many in [40, 160] {
        for n in told.len() * 40..many {
            let kind = Kind::Page { url: format!("https://page-{n}.example/"), profile: Profile::Mine };
            s.window.nova.act(|d| {
                let new = d.new_tab(Strip::Browser);
                d.start(new, kind, &format!("Login page {n} of the harbour bakery"));
            });
        }
        s.run(300.0);
        let first = s.window.nova.desk.tabs()[many - 3].id;
        super::TOLD.set(0);
        s.window.nova.act(|d| d.go_tab(first));
        s.run(100.0);
        assert_eq!(s.window.nova.desk.tabs().len(), many);
        told.push(super::TOLD.get());
    }
    assert!(told[0] >= 40 && told[1] <= 5 * told[0], "{told:?} for 40 and 160");
}

/// "No project" stood behind each of them and told nobody which is which.
#[test]
fn two_of_one_name_in_the_list_say_their_project_or_when_they_were_used() {
    let mut s = Screen::new();
    standing(&mut s, 28);
    sized(&mut s, 900.0, 700.0);
    s.run(200.0);
    s.press("#more-tabs");
    s.run(200.0);
    let (all, names) = (s.each(".all-go"), STANDS.map(|it| it.1));
    assert!(!all.iter().any(|it| it.contains("No project")), "{all:?}");
    let alike = |name: &str| all.iter().filter(|it| it.starts_with(name)).collect::<Vec<_>>();
    let several: Vec<_> = names.into_iter().map(alike).filter(|it| it.len() > 1).collect();
    assert!(!several.is_empty(), "{all:?}");
    for lines in several {
        let apart: std::collections::HashSet<_> = lines.iter().collect();
        assert_eq!(apart.len(), lines.len(), "{lines:?}");
    }
}

/// With more than twelve the first ones had to come from the engine again, and their page was empty until then.
#[test]
fn an_old_tab_of_twenty_shows_what_one_saw_there_in_the_next_picture() {
    let mut s = Screen::new();
    s.say("say Session number 0 of a long row");
    s.until("its answer", |s| s.says(".answer").contains("Session number 0"));
    many_more(&mut s, 19);
    let first = order(&s)[0];
    s.window.nova.act(|d| d.go_tab(first));
    s.frame();
    assert!(s.says(".pane.on .answer").contains("Session number 0"), "{:?}", s.says(".pane.on"));
}

/// Each name was laid along the ruler by itself, with a layout of the whole window for each, and none was ever forgotten.
#[test]
fn ten_new_names_are_measured_in_one_layout_and_those_of_closed_tabs_are_forgotten() {
    let mut s = Screen::new();
    let long = "This talk is long and has many words in each of its lines. ".repeat(20);
    let (it, words) = (s.window.nova.here().unwrap(), format!("say {}", vec![long; 20].join(" ")));
    s.window.nova.act(|d| {
        d.typed(it, &words);
        d.send(it, None);
    });
    s.until("a long talk", |s| s.says(".answer").len() > 20_000 && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let talk = s.window.nova.desk.front();
    let named = |s: &mut Screen, from: usize| {
        for n in from..from + 10 {
            let (name, kind) = (
                format!("Page{n} about bread number {n} from the harbour bakery"),
                Kind::Page { url: format!("https://page-{n}.example/"), profile: Profile::Mine },
            );
            s.window.nova.act(|d| {
                let new = d.new_tab(Strip::Browser);
                d.start(new, kind, &name);
            });
        }
        s.window.nova.act_then_type(|d| d.go(talk));
    };
    let strip = s.window.ui.parent(s.one("header.top")).unwrap();
    let mut top = super::Top::new(strip);
    s.run(100.0);
    top.measures(&mut s.window.ui, &s.window.nova);
    named(&mut s, 0);
    s.window.ui.rect(strip);
    let measures = |s: &mut Screen, top: &mut super::Top| {
        s.window.ui.take_flush_times();
        let at = std::time::Instant::now();
        assert!(top.measures(&mut s.window.ui, &s.window.nova), "there are new ones");
        (at.elapsed().as_secs_f64() * 1000.0, s.window.ui.take_flush_times())
    };
    let (ms, took) = measures(&mut s, &mut top);
    println!("{} names in {ms:.2} ms: {took:?}", top.names.len());
    // The whole name of each, and the short one.
    assert!(top.names.values().filter(|it| **it > 20.0).count() >= 20, "each has its width: {:?}", top.names);
    assert!(took.flushes <= 2, "{} layouts for ten tabs", took.flushes);
    // One by one, as it was, to compare.
    let ruler = s.one(".ruler");
    s.window.ui.take_flush_times();
    let at = std::time::Instant::now();
    for name in top.names.keys() {
        s.window.ui.set_text(ruler, name);
        s.window.ui.rect(ruler);
    }
    let one_by_one = s.window.ui.take_flush_times();
    println!("one by one in {:.2} ms: {one_by_one:?}", at.elapsed().as_secs_f64() * 1000.0);
    assert!(one_by_one.flushes > 10 * took.flushes);
    // The first ten go, and ten others come.
    s.run(300.0);
    let old: Vec<_> =
        s.window.nova.desk.tabs().iter().filter(|it| it.strip == Strip::Browser).map(|it| it.id).collect();
    s.window.nova.act(|d| old.into_iter().for_each(|id| d.close_tab(id)));
    named(&mut s, 10);
    s.window.ui.rect(strip);
    measures(&mut s, &mut top);
    assert!(!top.names.keys().any(|it| it.starts_with("Page3 ")), "{:?}", top.names.keys());
    assert!(top.names.keys().any(|it| it.starts_with("Page13 ")));
}

/// A talk as one has them all day: many words, code and a drawing.
fn long_talk(n: usize) -> String {
    let part = |m: usize| {
        format!(
            "Part {m} of talk {n}. The till takes the order once now, and a second press while it is on its way does nothing, \
             which is what the shop asked for in the letter of Monday.\\n\\n```rust\\nfn pays(order: &Order) -> bool {{\\n    \
             order.paid.swap(true, Relaxed)\\n}}\\n```\\n\\n"
        )
    };
    let drawing = "```mermaid\\nflowchart LR\\n  A[Shop] -->|pays| B{Paid once?}\\n  B -->|yes| C[Oven]\\n  B -->|no| D[Money back]\\n```\\n\\nThat is all.";
    format!("say {}{drawing}", (0..30).map(part).collect::<String>())
}

/// What tabs cost that come and go, at 120 pictures a second: a line for each picture. The first counts from the press. Then: how many boxes were laid out, what was worked out, what drawing took until the graphics card was ready,
/// where the last tab ends, and of these what laying out and the card took.
/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "numbers to look at"]
fn measures_of_the_row() {
    measures("row.tsv", [1440.0, 900.0], false, &[3, 12]);
}

/// The same in a window of 3600 by 2182 points of the screen, with long talks and a page beside: `row-large-3.tsv`.
#[test]
#[ignore = "numbers to look at"]
fn measures_of_the_row_at_full_size() {
    measures("row-large-3.tsv", [1800.0, 1091.0], true, &[3]);
}

#[test]
#[ignore = "numbers to look at"]
fn measures_of_twelve_tabs_at_full_size() {
    measures("row-large-12.tsv", [1800.0, 1091.0], true, &[12]);
}

fn measures(file: &str, [wide, high]: [f32; 2], long: bool, counts: &[usize]) {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut out = String::new();
    for &count in counts {
        let mut s = Screen::new();
        if long {
            for n in 0..count {
                s.press("#new-tab");
                s.say(&long_talk(n));
                s.until("it is all there", |s| {
                    s.says(".pane.on .answer").contains("That is all") && s.window.nova.desk.running().is_empty()
                });
            }
        } else {
            many(&mut s, count);
        }
        s.window.ui.set_viewport(wide, high, 2.0);
        s.window.rate.screen = 120.0;
        if long {
            let talk = s.window.nova.here().unwrap();
            let page = Kind::Page { url: "https://example.test/start".into(), profile: Profile::Mine };
            s.window.nova.act(|d| d.page_beside(talk, page, "Example"));
        }
        s.run(1500.0);
        // A drawing and new letters take their time once, and not because of a tab.
        (0..30).for_each(|_| _ = s.moment());
        let mut films = |s: &mut Screen, scene: &str, does: &mut dyn FnMut(&mut Screen, usize) -> bool| {
            for n in 0..34 {
                s.pictures.invalidate();
                let it = s.moment_of(|s| _ = does(s, n));
                let ends = s.all(".tab-place:not(.bye)").last().map_or(0.0, |it| {
                    let at = s.seen(*it);
                    at[0] + at[2]
                });
                out += &format!(
                    "{count} {scene}\t{n}\t{}\t{:.2}\t{:.2}\t{ends:.2}\t{:.2}\t{:.2}\n",
                    it.laid, it.works, it.draws, it.lays, it.card
                );
            }
            s.run(500.0);
        };
        let first = |n: usize| n == 0;
        films(&mut s, "opens by +", &mut |s, n| first(n) && tap(s, "#new-tab", PointerButton::Primary));
        films(&mut s, "closes by its cross", &mut |s, n| {
            first(n) && tap(s, ".tab-place.front .cross", PointerButton::Primary)
        });
        films(&mut s, "closes one in the middle", &mut |s, n| {
            first(n) && tap(s, ".tab-place:not(.bye) .tab:not(.on)", PointerButton::Auxiliary)
        });
        films(&mut s, "opens from the list", &mut |s, n| {
            first(n) && {
                let tabs = s.window.nova.desk.tabs();
                let open: Vec<_> =
                    tabs.iter().flat_map(|it| it.inside.iter().chain([&it.main])).filter_map(|it| it.thing()).collect();
                let all: Vec<_> = s.window.nova.desk.things().map(|it| it.id).collect();
                let there = |id: &ThingId| !open.contains(id) && !s.all(&format!("#side-{id}")).is_empty();
                let gone = all.into_iter().find(there).expect("one has no tab");
                tap(s, &format!("#side-{gone}"), PointerButton::Primary)
            }
        });
        films(&mut s, "opens by key", &mut |s, n| {
            first(n) && {
                s.window.nova.act(|d| d.run(Command::New(Strip::Agent)));
                true
            }
        });
        films(&mut s, "closes by key", &mut |s, n| {
            first(n) && {
                s.window.nova.act(|d| d.run(Command::Close));
                true
            }
        });
        for n in 0..5 {
            s.press("#new-tab");
            s.say(&if long { long_talk(20 + n) } else { format!("say One more, {n}") });
            s.until("it is done", |s| s.window.nova.desk.running().is_empty());
        }
        s.run(800.0);
        // The next goes while the one before is on its way.
        films(&mut s, "five go one after another", &mut |s, n| {
            n % 6 == 0 && n < 30 && tap(s, ".tab-place.front:not(.bye) .cross", PointerButton::Primary)
        });
        films(&mut s, "opens and closes at once", &mut |s, n| match n {
            0 => tap(s, "#new-tab", PointerButton::Primary),
            6 => tap(s, ".tab-place.front:not(.bye) .cross", PointerButton::Primary),
            _ => false,
        });
    }
    std::fs::write(folder.join(file), out).unwrap();
}

/// "Tab closing or opening doesn't seem too smooth." The picture after the press builds the page, and the row had set out before
/// that: the longer that picture took, the more of the way was gone with the next one.
#[test]
fn the_row_sets_out_once_the_new_page_is_drawn() {
    let mut s = Screen::new();
    many(&mut s, 5);
    // Beside the three buttons of Windows five of them fill the row, and then what stands behind them stays.
    s.window.ui.set_viewport(1800.0, 900.0, 1.0);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    for (what, button) in [
        ("#new-tab", PointerButton::Primary),
        (".tab-place.front .cross", PointerButton::Primary),
        (".tab-place:not(.bye) .tab:not(.on)", PointerButton::Auxiliary),
    ] {
        let at = |s: &Screen| s.window.ui.rect_now(s.one("#new-tab")).raw().x;
        let from = at(&s);
        tap(&mut s, what, button);
        // As a window does for a second after each touch: what moves is drawn anew in every picture.
        let policy = s.window.ui.frame_policy();
        s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
        let mut way = vec![from];
        // The first one takes four times as long as there is.
        for ms in std::iter::once(8.0).chain([33.0]).chain([1000.0 / 120.0; 40]) {
            s.pictures.invalidate();
            s.frame_at(s.now + ms);
            way.push(at(&s));
        }
        let whole = way[way.len() - 1] - from;
        assert!(whole.abs() > 10.0, "{what}: it moves: {way:?}");
        for two in way.windows(2) {
            let step = (two[1] - two[0]) / whole;
            assert!((-0.01..=0.25).contains(&step), "{what}: a step of {step:.2} of the way: {way:?}");
        }
        s.over_nothing();
        s.run(600.0);
    }
}

/// A tab that opens, one in front and one in the middle that close, and one that is carried to another place, at 120 a second
/// as they are seen. The picture after a press takes four times as long as there is: so long one goes on seeing the one before.
/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures"]
fn film_of_the_row() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Screen::new();
    // Names that begin alike are cut to where they differ once there is less room, and one would look at that.
    for (n, words) in ["Look at the till", "Prices of flour", "A letter to the oven maker", "What is left to do"]
        .into_iter()
        .enumerate()
    {
        if n > 0 {
            s.press("#new-tab");
        }
        s.say(words);
        s.until("it is there", |s| s.window.nova.desk.tabs().len() == n + 1 && s.window.nova.desk.running().is_empty());
    }
    s.window.ui.set_viewport(1200.0, 640.0, 2.0);
    s.window.rate.screen = 120.0;
    s.run(700.0);
    // As a window does for a second after each touch.
    let policy = s.window.ui.frame_policy();
    s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    const PICTURE: f64 = 1000.0 / 120.0;
    let mut count = 0;
    let mut films = |s: &mut Screen, late: bool, many: usize| {
        for n in 0..many {
            if n > 0 || !late {
                s.frame_at(s.now + if late && n == 1 { 4.0 * PICTURE } else { PICTURE });
                s.picture(&folder.join(format!("{count:04}.png")));
                count += 1;
                continue;
            }
            for _ in 0..4 {
                std::fs::copy(folder.join(format!("{:04}.png", count - 1)), folder.join(format!("{count:04}.png")))
                    .unwrap();
                count += 1;
            }
            s.frame_at(s.now + PICTURE);
            s.picture(&folder.join(format!("{count:04}.png")));
            count += 1;
        }
    };
    films(&mut s, false, 24);
    for (what, button) in [
        ("#new-tab", PointerButton::Primary),
        (".tab-place.front .cross", PointerButton::Primary),
        (".tab-place:not(.bye) .tab:not(.on)", PointerButton::Auxiliary),
        ("#new-tab", PointerButton::Primary),
    ] {
        tap(&mut s, what, button);
        films(&mut s, true, 60);
    }
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let all = rects(&mut s);
    let (y, from, to) = (all[0][1] + 12.0, all[0][0] + 50.0, all[2][0] + 60.0);
    s.does(InputEvent::PointerMove { x: from, y, pointer, mods });
    s.does(InputEvent::PointerDown { x: from, y, button, clicks: 1, pointer, mods });
    films(&mut s, false, 6);
    for step in 1..=40 {
        let x = from + (to - from) * step as f32 / 40.0;
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        films(&mut s, false, 1);
    }
    films(&mut s, false, 24);
    s.does(InputEvent::PointerUp { x: to, y, button, pointer, mods });
    films(&mut s, true, 60);
}

/// A press on the last of these, and no picture came between.
fn tap(s: &mut Screen, what: &str, button: PointerButton) -> bool {
    let node = *s.all(what).last().unwrap_or_else(|| panic!("no {what} in {}", s.says(".tabs")));
    let ((x, y), pointer, mods) = (s.middle(node), Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    true
}

/// The row still slides when one presses again: an empty tab is there, so there is no second one, and what one types has a box. In a row that is full "+"
/// stays where it is: so it was on Windows, where the buttons of the window take some of the room.
#[test]
fn new_tab_pressed_again_while_the_row_slides_is_still_one_and_what_one_types_is_said() {
    let stays = [1440.0, 900.0].map(presses_twice);
    assert_eq!(stays, [false, true], "it goes along in the one row and stays in the other");
}

/// Whether "+" was still under the hand at the end.
fn presses_twice(wide: f32) -> bool {
    let mut s = Screen::new();
    sized(&mut s, wide, 900.0);
    let mut stays = false;
    for moves_with_it in [true, false] {
        s.press("#new-tab");
        s.say("say One");
        s.until("it is done", |s| s.says(".pane.on .answer").contains("One"));
        s.run(500.0);
        let many = s.window.nova.desk.tabs().len();
        let plus = s.one("#new-tab");
        let first = s.middle(plus);
        s.press("#new-tab");
        let (now, half) = (s.middle(plus), s.rect(plus)[2] / 2.0);
        stays = (now.0 - first.0).abs() < half;
        let (x, y) = if moves_with_it { now } else { first };
        s.press_at(x, y, PointerButton::Primary);
        assert_eq!(s.window.nova.desk.tabs().len(), many + 1, "{wide}, {moves_with_it}: {first:?} {now:?}");
        s.say("say Two");
        s.until("an answer", |s| s.says(".pane.on .answer").contains("Two"));
    }
    stays
}

/// So many tabs, and one of them is carried along the row and back, a place further with each picture. For each third of the
/// way: what a picture takes to be worked out, how much of that is styles and places, and what drawing it takes, in
/// milliseconds. And how many clocks run at the end of each.
fn moves_in_a_row(count: usize, wide: f32) -> [[f64; 4]; 3] {
    const EACH: usize = 20;
    let mut s = Screen::new();
    for n in 0..count {
        let kind = Kind::Page { url: format!("https://page-{n}.example/"), profile: Profile::Mine };
        s.window.nova.act(|d| {
            let new = d.new_tab(Strip::Browser);
            d.start(new, kind, &format!("Page {n} of the harbour bakery"));
        });
    }
    sized(&mut s, wide, 900.0);
    s.window.rate.screen = 120.0;
    s.run(600.0);
    let all = rects(&mut s);
    let (y, pointer, mods, button) =
        (all[0][1] + 12.0, Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let at = |n: usize| {
        let last = all.len() - 1;
        let n = n % (2 * last);
        all[if n > last { 2 * last - n } else { n }][0] + 30.0
    };
    s.does(InputEvent::PointerMove { x: at(0), y, pointer, mods });
    s.does(InputEvent::PointerDown { x: at(0), y, button, clicks: 1, pointer, mods });
    s.frame();
    let mut n = 0;
    let row = std::array::from_fn(|_| {
        let mut sum = [0.0; 4];
        for _ in 0..EACH {
            n += 1;
            s.pictures.invalidate();
            let it = s.moment_of(|s| s.does(InputEvent::PointerMove { x: at(n), y, pointer, mods }));
            [it.works, it.lays, it.draws].iter().zip(&mut sum).for_each(|(it, sum)| *sum += it / EACH as f64);
        }
        sum[3] = crate::glide::clocks(&s.window.ui) as f64;
        sum
    });
    assert_eq!(s.all(".carried.in-row").len(), 1, "it is in the hand all the while");
    row
}

/// The numbers stand in the words of this test, which are kept: `.config/nextest.toml`.
#[test]
fn what_many_moves_of_a_tab_in_a_row_cost() {
    for (count, wide) in [(6, 1440.0), (60, 1440.0), (60, 5000.0)] {
        for (part, [works, lays, draws, clocks]) in moves_in_a_row(count, wide).into_iter().enumerate() {
            println!(
                "{count} tabs in {wide}, pictures {} to {}: {works:.2} ms to work out, {lays:.2} of them styles and places, {draws:.2} to draw, {clocks} clocks",
                part * 20 + 1,
                part * 20 + 20
            );
        }
    }
}

/// The row at rest, in the middle of a drag, and while a tab comes: `look-size-what.png`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_row_and_of_a_drag() {
    if std::env::var_os("NOVA_PICTURES").is_none() {
        return;
    }
    let mut s = Screen::new();
    for (n, words) in
        ["Look at the till", "Prices of flour", "A letter to the oven maker", "What is left to do", "Bread"]
            .into_iter()
            .enumerate()
    {
        if n > 0 {
            s.press("#new-tab");
        }
        s.say(&format!("say {words}"));
        s.until("it is there", |s| s.window.nova.desk.tabs().len() == n + 1 && s.window.nova.desk.running().is_empty());
    }
    page(&mut s, "The harbour bakery");
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    for (look, key) in [("night", "night"), ("black", "ultra"), ("dusk", "dusk"), ("ultra-black", "black")] {
        s.window.nova.act(|d| d.set("frame", key));
        for (wide, high) in [(1440.0, 900.0), (700.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(500.0);
            s.shot(&format!("{look}-{wide}-rests"));
            let all = rects(&mut s);
            let y = all[0][1] + 12.0;
            let (from, to) = (all[1][0] + 30.0, all[(all.len() - 1).min(3)][0] + 30.0);
            s.carries((from, y), (to, y));
            s.shot(&format!("{look}-{wide}-carried"));
            s.run(400.0);
            s.shot(&format!("{look}-{wide}-held"));
            s.key(Key::Escape, mods);
            s.does(InputEvent::PointerUp { x: to, y, button, pointer, mods });
            s.over_nothing();
            s.run(400.0);
            tap(&mut s, "#new-tab", PointerButton::Primary);
            s.over_nothing();
            for _ in 0..5 {
                s.pictures.invalidate();
                s.frame_at(s.now + 1000.0 / 120.0);
            }
            s.shot(&format!("{look}-{wide}-comes"));
            s.run(400.0);
            tap(&mut s, ".tab-place.front:not(.bye) .cross", PointerButton::Primary);
        }
    }
}

/// "In tabs there is no room for a word: there the shape alone has to do it, and the hint says the word" (#730).
#[test]
fn the_hint_of_a_tab_says_for_whom_it_waits() {
    let mut s = Screen::new();
    s.say("behind npm run build => 3 files\nsay It builds.");
    s.until("it waits", |s| !s.all(".session.holds .stands .ico").is_empty());
    s.run(100.0);
    let tab = s.one(".tab.on");
    let says = |what: &str| s.window.ui.attr(tab, what).and_then(|it| it.text()).unwrap_or_default().into_owned();
    assert!(says("title").contains("\nWaiting for npm run build"), "{}", says("title"));
    assert!(says("aria-label").ends_with(", Waiting for npm run build"), "{}", says("aria-label"));
    assert_eq!(s.window.ui.query_all_in(tab, ".held .ico").unwrap().len(), 1, "and its shape");
    assert!(!s.window.ui.text_content(tab).contains("Waiting"), "no word on it");
}
