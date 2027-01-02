use nova_desk::{Area as Place, Opens, Pane, View};
use stencil_ui::{InputEvent, Key, Modifiers, PointerButton};

use stencil_ui::gfx::Rect;

use super::{comes_out, edge_of};
use crate::tests::Screen;

thread_local! {
    static DRAWS: std::cell::Cell<Option<(nova_model::ThingId, usize)>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// How often a talk was worked out anew.
    pub static WORKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One frame per resize. A crop of the old picture must fail even when the new image has the right dimensions.
#[test]
fn the_surround_follows_both_axes_of_a_resizing_split() {
    use std::ops::Range;

    use nova_desk::Side;
    use stencil_ui::gfx::Image;

    // The arrow cuts into the middle of the light Send disc.
    fn send_at(image: &Image, (x, y): (u32, u32)) -> bool {
        assert!(x >= 8 && y >= 8 && x + 8 <= image.width && y + 8 <= image.height);
        // The solid disc reads back as 245, and on some Windows computers without a card as 244. Check the dark arrow too.
        let white = 244..=245;
        let mut light = 0;
        let mut ink = 0;
        for row in y - 8..y + 8 {
            for col in x - 8..x + 8 {
                let pixel = image.pixel(col, row).0;
                if pixel[..3].iter().all(|it| white.contains(it)) && pixel[3] == 255 {
                    light += 1;
                } else if pixel[0] < 32 && pixel[3] == 255 {
                    ink += 1;
                }
            }
        }
        light > 180 && ink > 10
    }

    fn seam(image: &Image, xs: Range<u32>, ys: Range<u32>) -> Option<(u32, u32, [u8; 4])> {
        assert!(!xs.is_empty() && xs.end <= image.width && !ys.is_empty() && ys.end <= image.height);
        for y in ys {
            for x in xs.clone() {
                let pixel = image.pixel(x, y).0;
                if pixel != [7, 7, 7, 255] {
                    return Some((x, y, pixel));
                }
            }
        }
        None
    }

    let mut s = Screen::new();
    assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
    s.say("say Ready");
    s.until("a quiet talk", |s| s.says(".answer").contains("Ready") && s.window.nova.desk.running().is_empty());
    for side in [Side::Right, Side::Down] {
        s.window.nova.act(|d| d.split(side)).expect("split the focused pane");
    }
    s.does(InputEvent::PointerMove { x: 2.0, y: 2.0, pointer: Default::default(), mods: Modifiers::default() });
    s.run(600.0);

    let mut previous: Option<(Image, (u32, u32))> = None;
    for (w, h) in [
        (1440, 900),
        (1440, 852),
        (1344, 852),
        (1248, 804),
        (1152, 756),
        (1248, 716),
        (1344, 764),
        (1344, 812),
        (1440, 812),
        (1360, 860),
    ] {
        s.window.ui.set_viewport(w as f32, h as f32, 1.0);
        s.frame();
        let image = s.image();
        assert_eq!((image.width, image.height), (w, h));
        assert_eq!(image.pixels.len(), (w * h) as usize);
        let mut panes: Vec<_> = s.all(".pane").into_iter().map(|id| (s.rect(id), id)).collect();
        panes.sort_by_key(|([x, y, ..], _)| (*x as u32, *y as u32));
        assert_eq!(panes.len(), 3, "{w}x{h}");

        let [x, y, bw, bh] = s.rect(s.part(panes[0].1, ".send"));
        assert_eq!((bw, bh), (28.0, 28.0));
        let at = (x.round() as u32 + 14, y.round() as u32 + 14);
        if let Some(dir) = std::env::var_os("NOVA_PICTURES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).expect("a private image folder");
            stencil_image::write_png(&dir.join(format!("resize-{w}x{h}.png")), w, h, &image.pixels)
                .expect("the frame under test");
        }
        assert!(
            send_at(&image, at),
            "{w}x{h} missing Send at {at:?}, disc pixel {:?}",
            image.pixel(at.0 - 7, at.1 - 6)
        );
        if let Some((old, (ox, oy))) = &previous {
            // The left pane takes half the change in width and all the change in height.
            assert_eq!((at.0 + old.width / 2, at.1 + old.height), (*ox + w / 2, *oy + h), "{w}x{h}");
            assert!(!send_at(old, at), "{w}x{h} would accept a stale frame at {at:?}");
            assert!(!send_at(&image, (*ox, *oy)), "{w}x{h} left a second Send at {ox},{oy}");
        }

        let check = |name: &str, xs, ys| assert_eq!(seam(&image, xs, ys), None, "{w}x{h} {name} (x, y, RGBA)");
        let left = super::LIST as u32;
        let [_, _, _, tabs] = s.rect(s.one(".top"));
        let [fx, fy, fw, fh] = s.rect(s.one("#foot"));
        assert_eq!([fx, fy, fw, fh], [0.0, (h - 34) as f32, w as f32, 34.0]);
        let (top, right, bottom) = (tabs as u32 + 8, w - 8, fy as u32 - 4);
        let (mid_x, mid_y) = ((left + right) / 2, (top + bottom) / 2);
        check("top", 0..w, 0..8);
        check("left", 0..8, 0..h);
        check("right", right..w, 0..h);
        check("bottom", 0..w, h - 4..h);
        check("below tabs", left..right, top - 8..top);
        check("beside list", left - 8..left, top..bottom);
        check("above footer", left..right, bottom..bottom + 4);
        let [space, _, span, _] = s.rect(s.one(".foot-space"));
        let [ux, _, uw, _] = s.rect(s.one("#usage"));
        check("after footer buttons", (ux + uw).ceil() as u32..space.floor() as u32, fy as u32..h);
        check("footer", space.ceil() as u32..(space + span).floor() as u32, fy as u32..h);
        let [sx, sy, sw, sh] = s.rect(s.one("#settings")).map(|v| v as u32);
        assert!(sy >= fy as u32 && sy + sh <= h && sx + sw <= w);
        let lit = (sy..sy + sh).any(|row| (sx..sx + sw).any(|col| image.pixel(col, row).0[0] > 100));
        assert!(lit, "{w}x{h} missing Settings in footer");
        check("vertical split", mid_x - 4..mid_x + 4, top..bottom);
        check("horizontal split", mid_x + 4..right, mid_y - 4..mid_y + 4);

        let expected =
            [[left, top, mid_x - 4, bottom], [mid_x + 4, top, right, mid_y - 4], [mid_x + 4, mid_y + 4, right, bottom]];
        for ((rect, _), [l, t, r, b]) in panes.into_iter().zip(expected) {
            assert_eq!(rect, [l, t, r - l, b - t].map(|v| v as f32), "{w}x{h}");
            for x in [l, r - 4] {
                for y in [t, b - 4] {
                    check("rounded pane corner", x..x + 4, y..y + 4);
                }
            }
            assert_eq!(image.pixel(l + 4, t + 24).0, [17, 17, 17, 255], "{w}x{h} pane at {l},{t}");
        }
        println!("{w}x{h} Send {at:?}, split at {mid_x},{mid_y}, footer at {fy}");
        previous = Some((image, at));
    }

    let (mut last, _) = previous.expect("a rendered frame");
    let (w, h) = (last.width, last.height);
    last.pixels.last_mut().expect("bottom corner").0[0] -= 1;
    assert_eq!(seam(&last, 0..w, h - 4..h), Some((w - 1, h - 1, [6, 7, 7, 255])));
}

/// A hand moves an edge up to 144 times a second. What stands in the panes only gets another width.
#[test]
fn an_edge_that_is_pulled_works_out_no_talk_anew() {
    let mut s = Screen::new();
    s.say("say The price changed from three to four.");
    s.until("it rests", |s| s.says(".answer").contains("price changed") && s.window.nova.desk.running().is_empty());
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("two panes", |s| s.all(".pane").len() == 2);
    s.run(400.0);
    let (grip, pane) = (s.one(".between:not(.beside-list) .divider"), s.all(".pane")[0]);
    let (from, wide) = (s.middle(grip), s.rect(pane)[2]);
    let before = WORKED.get();
    s.pulls(from, (from.0 + 80.0, from.1));
    assert!((s.rect(pane)[2] - wide - 80.0).abs() < 2.0, "{wide} became {}", s.rect(pane)[2]);
    assert!(WORKED.get() - before <= 2, "eight movements worked out {} talks", WORKED.get() - before);
}

/// The width of a pane was handed down to all that stands in it, and four searches went through the window for every movement.
#[test]
fn an_edge_that_is_pulled_costs_no_more_beside_a_long_talk() {
    // How many elements the usual picture gave their style anew, and how often something was searched in all of them.
    let pulls = |s: &mut Screen, way: f32| {
        let grip = s.one(".between:not(.beside-list) .divider");
        let ((x, y), pointer, mods) = (s.middle(grip), Default::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
        s.frame();
        crate::press::LOOKED.set(0);
        let mut all: Vec<_> = (1..40)
            .map(|by| {
                s.window.ui.take_flush_times();
                s.does(InputEvent::PointerMove { x: x + way * by as f32, y, pointer, mods });
                s.frame();
                s.window.ui.take_flush_times().restyled
            })
            .collect();
        all.sort_unstable();
        s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
        s.run(300.0);
        (all[all.len() / 2], crate::press::LOOKED.get())
    };
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("two panes", |s| s.all(".pane").len() == 2);
    s.run(400.0);
    let few = s.all(".pane *").len();
    let (rests, _) = pulls(&mut s, 1.0);
    // The long one works, so this one does too: the line of what works has a few of its own.
    s.press(".pane .answer");
    s.does(InputEvent::Text("wait".into()));
    s.key(Key::Enter, Modifiers::default());
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    s.run(300.0);
    let (short, _) = pulls(&mut s, -1.0);
    let at = s.window.nova.desk.running()[0];
    s.window.nova.act(|d| d.stop(at));
    s.until("it stopped", |s| s.window.nova.desk.running().is_empty());
    let steps = |n| {
        (0..20).map(|it| format!("ran cargo test part-{n}-{it} => passed\n")).collect::<String>()
            + &format!("say Part {n}.\n")
    };
    s.does(InputEvent::Text((0..30).map(steps).collect::<String>() + "wait"));
    s.key(Key::Enter, Modifiers::default());
    s.until("a long one", |s| s.says(".answer").contains("Part 29."));
    s.run(300.0);
    // How many of its rows stay built depends on how its words came. The short one has not half as many.
    assert!(s.all(".pane *").len() > 2 * few, "{} nodes, and {few} of the short one", s.all(".pane *").len());
    let (long, looked) = pulls(&mut s, -1.0);
    println!(
        "{rests} styled at rest, {short} beside a short talk, {long} beside {} nodes, {looked} searches",
        s.all(".pane *").len()
    );
    assert!(long <= short, "{long} elements get their style anew beside a long talk, {short} beside a short one");
    assert!(looked < 40, "{looked} searches in 39 pictures");
}

pub fn drew(thing: nova_model::ThingId) {
    if let Some((id, count)) = DRAWS.get().filter(|(id, _)| *id == thing) {
        DRAWS.set(Some((id, count + 1)));
    }
}

#[test]
fn splitting_draws_the_new_body_once() {
    use crate::areas::Area;
    let mut s = Screen::new();
    let (doc, nova) = (&mut s.window.ui, &mut s.window.nova);
    let at = doc.create(stencil_ui::Tag::Div);
    doc.append(doc.root(), at);
    let mut panes = super::Panes::new(at);
    panes.draw(doc, nova, &super::News::first());
    let thing = nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
    DRAWS.set(Some((thing, 0)));
    let mut news = super::News::default();
    news.add(nova_desk::Show::Tabs);
    panes.draw(doc, nova, &news);
    assert_eq!(DRAWS.take(), Some((thing, 1)));
}

/// How wide the list stands, and where the first pane begins.
fn edges(s: &mut Screen) -> (f32, f32) {
    let (list, pane) = (s.one(".left"), s.all(".pane")[0]);
    (s.rect(list)[2], s.rect(pane)[0])
}

pub fn twice(s: &mut Screen, (x, y): (f32, f32)) {
    let (pointer, mods, button) = (Default::default(), Modifiers::default(), PointerButton::Primary);
    for clicks in [1, 2] {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }
    s.run(64.0);
}

#[test]
fn the_list_is_pulled_as_wide_as_one_likes_and_two_presses_put_it_back() {
    let mut s = Screen::new();
    s.run(64.0);
    assert_eq!(edges(&mut s), (super::LIST, super::LIST), "as tokens.css says it");
    let grip = s.one(".beside-list .divider");
    let from = s.middle(grip);
    s.pulls(from, (from.0 + 80.0, from.1 + 30.0));
    s.run(64.0);
    assert_eq!(edges(&mut s), (352.0, 352.0), "the panes begin where it ends");
    let foot = s.one(".foot-yours");
    let places = s.one(".places");
    assert_eq!((s.rect(foot)[2], s.rect(places)[2]), (352.0, 352.0), "what stands over and under it goes with it");
    // Never so narrow that no name is read, nor so wide that nothing is left.
    let at = s.middle(grip);
    s.pulls(at, (170.0, at.1));
    s.run(64.0);
    assert_eq!(edges(&mut s).0, 200.0);
    let at = s.middle(grip);
    s.pulls(at, (1400.0, at.1));
    s.run(64.0);
    assert_eq!(edges(&mut s).0, 480.0);
    s.window.ui.set_viewport(1000.0, 700.0, 1.0);
    s.run(64.0);
    assert_eq!(edges(&mut s).0, 400.0, "a smaller window takes some of it, and gives it back");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(64.0);
    assert_eq!(edges(&mut s).0, 480.0);
    let at = s.middle(grip);
    twice(&mut s, at);
    assert_eq!(edges(&mut s).0, super::LIST);
    // And by key.
    s.window.ui.focus(grip);
    s.key(Key::Right, Modifiers::default());
    s.key(Key::Right, Modifiers::default());
    s.run(64.0);
    assert_eq!(edges(&mut s).0, super::LIST + 32.0);
    s.key(Key::Home, Modifiers::default());
    s.run(64.0);
    assert_eq!(edges(&mut s).0, super::LIST);
}

#[test]
fn two_panes_are_pulled_and_two_presses_put_them_back() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let thing = s.window.nova.here().unwrap();
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(thing)).unwrap();
    s.window.nova.act(|d| d.open_tool(pane, Opens::Page));
    s.until("a page beside it", |s| s.all(".pane").len() == 2);
    s.run(300.0);
    let share = |s: &mut Screen| {
        let [a, b] = [0, 1].map(|at| s.all(".pane")[at]);
        let (a, b) = (s.rect(a), s.rect(b));
        assert!((b[0] - a[0] - a[2] - 8.0).abs() < 0.1, "8 between them");
        b[2] / a[2]
    };
    // The owner, 25 December. Before, it was wider than the talk.
    assert!((share(&mut s) - 46.0 / 54.0).abs() < 0.02, "the side begins with 46 of 100: {}", share(&mut s));
    let grip = s.one(".between:not(.beside-list) .divider");
    let from = s.middle(grip);
    s.pulls(from, (from.0 + 150.0, from.1));
    s.run(64.0);
    assert!(share(&mut s) < 0.6, "{}", share(&mut s));
    let at = s.middle(grip);
    twice(&mut s, at);
    s.run(300.0);
    assert!((share(&mut s) - 46.0 / 54.0).abs() < 0.02, "{}", share(&mut s));
}

#[test]
fn a_narrow_window_keeps_the_talk_readable_and_remembers_the_edge() {
    let mut s = Screen::new();
    s.say("say The price changed from three to four.");
    s.until("an answer", |s| s.says(".answer").contains("price changed"));
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(pane, Opens::Changes));
    s.until("changes beside the talk", |s| s.all(".pane").len() == 2);
    s.run(300.0);
    let widths = |s: &mut Screen, w| {
        s.window.ui.set_viewport(w, 800.0, 1.0);
        s.run(350.0);
        s.all(".pane").into_iter().map(|p| s.rect(p)[2]).collect::<Vec<_>>()
    };
    let grip = s.one(".between:not(.beside-list) .divider");
    let from = s.middle(grip);
    s.pulls(from, (from.0 - 100.0, from.1));
    let wide = widths(&mut s, 1440.0);
    assert!(wide[0] < 530.0);
    // The talk keeps its 480, and the list makes room where there is none for all three.
    for (w, list) in [(1120.0, true), (1000.0, false), (900.0, false)] {
        let middle = widths(&mut s, w);
        assert!(middle.len() == 2 && middle[0] >= 474.0 && middle[1] >= 320.0, "{w}: {middle:?}");
        assert_eq!(s.rect(s.one(".left"))[2] > 0.0 && s.all(".narrow").is_empty(), list, "{w}");
    }
    // Then the side lies over the talk, one press away from it either way.
    for w in [899.0, 700.0] {
        assert_eq!(widths(&mut s, w).len(), 1);
        assert!(s.all(".answer").is_empty());
        s.press(".pane-head .shuts");
        s.run(300.0);
        assert!(s.says(".answer").contains("price changed"));
        assert_eq!(s.says(".side-many"), "1");
        s.press(".side-turns");
        s.run(300.0);
        assert!(s.all(".answer").is_empty() && s.all(".tool").len() == 1);
    }
    assert_eq!(widths(&mut s, 1440.0), wide);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('d'), ctrl);
    assert!(widths(&mut s, 1440.0).iter().all(|w| *w >= 360.0));
    assert_eq!(s.all(".pane").len(), 3);
    // Without room for all the side goes first, because it is not to stand beside a session that is not its own. Both sessions
    // stay as long as each has the 368 it needs, and then the one with the keyboard.
    for (w, left) in [(900.0, 2), (899.0, 2), (700.0, 1)] {
        assert_eq!((widths(&mut s, w).len(), s.all(".tool").len()), (left, 0), "{w}");
    }
    s.key(Key::Char('w'), ctrl);
    assert_eq!(widths(&mut s, 1440.0), wide);
}

/// A tab says what is in it, and the head of its pane said it again. A terminal says where it began instead, and the numbers
/// of usage need no head. Beside a session the tab has the name of that one, so there each head says its own.
#[test]
fn the_head_of_a_pane_does_not_say_again_what_its_tab_says() {
    let mut s = Screen::new();
    let folder = s.folder().to_string_lossy().into_owned();
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder.clone()));
        d.choose_project(thing, project);
    });
    crate::terminal::start(&mut s.window.nova, thing, None);
    s.until("a terminal", |s| !s.all(".term").is_empty() && !s.says(".pane-head h2").is_empty());
    s.run(200.0);
    assert_eq!(s.says(".tab.on .fades"), "Terminal");
    assert_eq!(s.says(".pane-head h2"), nova_desk::words::short_path(&folder));
    s.window.nova.act(|d| d.go(View::Usage));
    s.run(300.0);
    assert_eq!((s.says(".tab.on .fades"), s.says(".pane-head h2")), ("Usage".into(), String::new()));
    // A talk, and beside it one that the tab is not called after.
    s.press("#new-tab");
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    let beside = s.window.nova.here().unwrap();
    crate::terminal::start(&mut s.window.nova, beside, None);
    s.until("both", |s| s.all(".pane").len() == 2 && !s.all(".term").is_empty());
    s.run(300.0);
    assert_eq!(s.says(".pane.on .pane-head h2"), "Terminal");
}

/// In a small window one of two stands behind the other. The way back to it is where every way back is: at the left, with an
/// arrow, and the cross stands alone.
#[test]
fn the_way_back_to_the_pane_behind_is_first_in_the_head() {
    let mut s = Screen::new();
    for says in ["called Pay the till\nsay One", "called Water the plants\nsay Two"] {
        s.say(says);
        s.until("it rests", |s| s.all(".pane.on .answer").len() == 1 && s.window.nova.desk.running().is_empty());
        if says.starts_with("called Pay") {
            s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
            s.run(300.0);
        }
    }
    s.window.ui.set_viewport(700.0, 700.0, 1.0);
    s.run(400.0);
    s.shot("way-back");
    assert_eq!(s.all(".pane").len(), 1);
    let (way, name) = (s.one(".pane-head .other"), s.one(".pane-head h2"));
    assert_eq!(s.window.ui.query_all_in(way, ".ico").unwrap().len(), 1, "an arrow");
    let ([x, _, w, _], [left, ..]) = (s.rect(way), s.rect(name));
    assert!(x + w <= left, "{x} {w} before {left}");
    let cross = s.one(".pane-head .shuts");
    assert!(s.rect(cross)[0] - (x + w) > 200.0, "nobody closes one who wants to go back");
    s.press_with(way, PointerButton::Primary);
    s.run(300.0);
    assert!(s.says(".pane .answer").contains("One"), "{}", s.text());
}

/// However far one pulls, both stay: a talk that goes from under the hand looks lost.
#[test]
fn a_pane_gets_no_smaller_than_it_can_be_used() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(pane, Opens::Page));
    s.until("a page beside it", |s| s.all(".pane").len() == 2);
    s.run(300.0);
    // Leave a readable column on both sides, including the half-gap at each edge.
    for (by, small, least) in [(-900.0, 0, 480.0), (900.0, 1, 328.0)] {
        let grip = s.one(".between:not(.beside-list) .divider");
        let from = s.middle(grip);
        s.pulls(from, (from.0 + by, from.1));
        s.window.ui.focus(grip);
        s.key(if by < 0.0 { Key::Left } else { Key::Right }, Modifiers::default());
        s.run(300.0);
        let all = s.all(".pane");
        assert_eq!(all.len(), 2, "pulled by {by}");
        // 8 between them are of both.
        let wide = s.rect(all[small])[2];
        assert!((least - 9.0..least + 2.0).contains(&wide), "pulled by {by} it is {wide} wide");
    }
}

#[test]
fn a_talk_has_the_button_of_its_side_and_the_side_the_same_cross() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let signs = |s: &Screen, pane: usize| {
        let node = s.all(".pane-head")[pane];
        let all = s.window.ui.query_all(".pane-head .icon").unwrap();
        let of = |it: &_| s.window.ui.inclusive_ancestors(*it).any(|up| up == node);
        all.into_iter()
            .filter(of)
            .map(|it| s.window.ui.attr(it, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(signs(&s, 0), ["More", "Show side pane"]);
    let thing = s.window.nova.here().unwrap();
    let pane = s.window.nova.desk.tab().unwrap().pane_of(View::Thing(thing)).unwrap();
    s.window.nova.act(|d| d.open_tool(pane, Opens::Changes));
    s.until("the changes beside it", |s| s.all(".pane").len() == 2);
    assert_eq!(signs(&s, 0), ["More", "Hide side pane"], "the tab is this talk: its cross closes it");
    assert!(signs(&s, 1).contains(&"Hide side pane".to_owned()), "{:?}", signs(&s, 1));
    // Its menu closes this tab, and hides nothing: that has a button of its own.
    let side = s.window.nova.desk.tab().unwrap().tooled_panes()[0];
    s.press(&format!("#more-{side}"));
    let ends = s.each(".pop:not(.closing) .mi").into_iter().filter(|it| it.contains("Close") || it.contains("Hide"));
    assert_eq!(ends.collect::<Vec<_>>(), ["Close tab"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    // Two talks beside each other are equal, so each can go.
    s.window.nova.act(|d| d.close_pane(d.tab().unwrap().at));
    s.until("one again", |s| s.all(".pane").len() == 1);
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("two", |s| s.all(".pane").len() == 2);
    assert_eq!(signs(&s, 0), ["More", "Show side pane, 1 in it", "Close pane"]);
}

fn twelve_pages() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 850.0, 1.0);
    let links: String = (3100..3112).map(|port| format!("[Shop {port}](http://localhost:{port}) ")).collect();
    s.say(&format!("say {links}"));
    s.until("the links", |s| s.all(".answer a").len() == 12 && s.window.nova.desk.running().is_empty());
    for at in 0..12 {
        s.press_with(s.all(".answer a")[at], PointerButton::Primary);
        s.run(300.0);
    }
    s
}

fn more_by_key(s: &mut Screen, key: Key) {
    let mods = Modifiers::default();
    s.does(InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() });
    s.does(InputEvent::KeyUp { key, mods, physical: Default::default() });
    s.frame();
}

fn at_more_tools() -> Screen {
    let mut s = twelve_pages();
    let add = s.one(".tools [id^=adds-]");
    s.window.ui.focus(add);
    s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
    assert_eq!(s.window.ui.focused(), Some(s.one(".more-tools:focus-visible")));
    s
}

/// The list names all that is open once, and the keyboard is on its first line.
fn open_by_key(s: &mut Screen, key: Key) -> Vec<String> {
    more_by_key(s, key);
    let rows = s.all(".holds-go");
    let names = s.each(".holds-go");
    assert_eq!(names.len(), 12);
    for port in 3100..3112 {
        assert_eq!(names.iter().filter(|name| **name == format!("localhost:{port}")).count(), 1);
    }
    assert_eq!(s.window.ui.focused(), Some(rows[0]), "{key:?}");
    assert!(s.window.ui.matches(rows[0], ":focus-visible"));
    names
}

#[test]
fn a_live_page_leaves_the_keyboard_on_the_way_to_more_tabs_and_back() {
    use crate::pages;

    let mut s = twelve_pages();
    s.press(".page-lies");
    let thing = s.window.nova.here().unwrap();
    pages::tests::awake(&mut s, thing);
    let page = s.one(".pane.on .page-lies");
    s.window.ui.native_slot_or_embed(page, || Box::new(pages::tests::Lies));
    s.run(64.0);
    assert!(pages::paged(&s.window.ui) && pages::tests::has_keys(&s));

    pages::tests::types(&mut s, Key::Char('l'), Modifiers { primary: true, ..Modifiers::default() });
    assert_eq!(s.window.ui.focused(), Some(s.one(".page-types")));
    let opener = s.one(".more-tools");
    let mods = Modifiers::default();
    let doc = &s.window.ui;
    for _ in doc.tab_stops(doc.root()) {
        assert!(!pages::paged(&s.window.ui), "the page would take Shift+Tab");
        s.key(Key::Tab, Modifiers { shift: true, ..mods });
        if s.window.ui.focused() == Some(opener) {
            break;
        }
    }
    assert!(s.window.ui.matches(opener, ":focus-visible"));
    let current = s.says(".tool.on .tool-name");
    for _ in 0..2 {
        assert!(!pages::paged(&s.window.ui), "the page would take Enter");
        open_by_key(&mut s, Key::Enter);
        s.key(Key::Escape, mods);
        s.run(300.0);
        assert!(s.all(".holds-list").is_empty());
        assert!(s.window.ui.matches(opener, ":focus-visible"));
        assert_eq!(s.says(".tool.on .tool-name"), current);
        assert!(!pages::tests::has_keys(&s));
    }

    s.press(".pane.on .page-lies");
    s.run(64.0);
    assert!(pages::paged(&s.window.ui) && pages::tests::has_keys(&s));
}

#[test]
fn crowded_side_tabs_by_key() {
    let mut s = at_more_tools();
    let opener = s.one(".more-tools");
    let current = s.says(".tool.on .tool-name");
    let mods = Modifiers::default();
    let names = open_by_key(&mut s, Key::Enter);
    assert_eq!(s.says(".tool.on .tool-name"), current);
    s.key(Key::Escape, mods);
    assert_eq!(s.window.ui.focused(), Some(opener));
    assert!(s.window.ui.matches(opener, ":focus-visible"));
    assert_eq!(s.says(".tool.on .tool-name"), current);
    s.run(300.0);
    assert!(s.all(".holds-list").is_empty());

    assert_eq!(open_by_key(&mut s, Key::Space), names);
    s.key(Key::Down, mods);
    assert_eq!(s.window.ui.focused(), Some(s.all(".holds-go")[1]));
    assert_eq!(s.says(".holds-go:focus-visible"), names[1]);
    assert_eq!(s.says(".tool.on .tool-name"), current);
    s.key(Key::Enter, mods);
    s.run(400.0);
    assert_eq!(s.says(".tool.on .tool-name"), names[1]);
    assert!(s.all(".holds-list").is_empty());
}

/// Capture the same frames even when the first row does not receive focus.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "NOVA_PICTURES"]
fn pictures_of_more_tools_by_key() {
    let mut s = at_more_tools();
    s.shot("more-tools-opener");
    more_by_key(&mut s, Key::Enter);
    s.shot("more-tools-first-frame");
    s.run(300.0);
    s.shot("more-tools-open");
}

#[test]
fn crowded_side_tabs_leave_whole_names_and_reach_every_page() {
    let mut s = twelve_pages();
    for width in [1440.0, 1000.0, 480.0, 1700.0] {
        s.window.ui.set_viewport(width, 850.0, 1.0);
        s.run(500.0);
        s.shot(&format!("side-{width}"));
        let [left, _, w, _] = s.rect(s.one(".tools"));
        let names = s.all(".tools .tool-name");
        // Make use of the space between a full label and an unreadable sliver before using the menu.
        let fit = 1 + ((w - 250.0) / 100.0) as usize;
        assert!(names.len() >= fit.min(12), "only {} of {fit} fit in {w} at {width}", names.len());
        if w >= 480.0 {
            assert!(names.len() >= 3, "only {} tabs in {w} at {width}", names.len());
        }
        if w >= 385.0 {
            assert!(names.len() >= 2, "only the current tab in {w} at {width}");
        }
        let mut right = left;
        for place in s.all(".tools .tool-name") {
            let [x, _, size, _] = s.rect(place);
            assert!(
                x >= right - 0.5 && size >= 80.0 && x + size <= left + w + 0.5,
                "a tab at {x} of {size} in {w} at {width}"
            );
            right = x + size;
        }
        let add = s.one(".tools [id^=adds-]");
        let [x, _, size, _] = s.rect(add);
        assert!(x >= right && x + size <= left + w + 0.5);
        assert_eq!(s.says(".tool.on .tool-name"), "localhost:3111");
    }
    let shown = s.each(".tool-name");
    s.press(".more-tools");
    s.shot("side-more");
    let all = s.all(".holds-go");
    let at = all.iter().position(|it| !shown.contains(&s.window.ui.text_content(*it))).expect("some have no room");
    let hidden = [s.window.ui.text_content(all[at])];
    s.window.ui.click(all[at]);
    s.run(400.0);
    assert_eq!(s.says(".tool.on .tool-name"), hidden[0]);
    s.press(".tool.on .cross");
    s.run(400.0);
    assert_ne!(s.says(".tool.on .tool-name"), hidden[0]);
}

/// The owner, 25 December: "I'll just close them one by one. I see clicking the side pane adds you more panes."
#[test]
fn the_button_of_a_session_hides_and_shows_its_side_and_adds_no_empty_one() {
    let mut s = Screen::new();
    s.say("say See [the shop](http://localhost:3000) and [the docs](http://localhost:4000).");
    s.until("it rests", |s| s.all(".answer a").len() == 2 && s.window.nova.desk.running().is_empty());
    let names =
        |s: &Screen| s.all(".tools .tool-name").into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>();
    // With nothing in it, it begins with a new tab: a box for an address, and what else can be opened. Nothing runs, so
    // nobody says so. Hidden with nothing chosen it is nothing to come back to.
    for _ in 0..2 {
        s.press(".side-turns");
        s.run(300.0);
        assert_eq!((s.all(".pane").len(), s.all(".tool").len()), (2, 1));
        assert_eq!(
            (s.each(".in-side .kind"), s.all(".in-side .head").len()),
            (vec!["Terminal".to_owned(), "File".into()], 0)
        );
        s.press("[id^=\"adds-\"]");
        s.run(100.0);
        assert_eq!(s.all(".tool").len(), 1, "one new tab is enough");
        s.press(".side-turns");
        s.run(300.0);
        assert_eq!((s.all(".pane").len(), s.all(".side-many").len()), (1, 0));
    }
    // Two links: two tabs in the side, and none in the row on top.
    let top = s.all(".tab").len();
    for at in [0, 1, 0] {
        let link = s.all(".answer a")[at];
        s.press_with(link, PointerButton::Primary);
        s.run(300.0);
    }
    assert_eq!((names(&s), s.all(".tab").len()), (vec!["localhost:3000".to_owned(), "localhost:4000".into()], top));
    assert_eq!(s.says(".tool.on .tool-name"), "localhost:3000", "the one that is there came to the front");
    let row = s.all(".tool")[0];
    assert_eq!(s.rect(row)[3], 28.0);
    // Gone and back, by the button and by the cross, with the same in front.
    for hides in [".side-turns", ".shuts"] {
        s.press(&format!(".pane-head {hides}"));
        s.run(300.0);
        assert_eq!((s.all(".pane").len(), s.says(".side-many")), (1, "2".to_owned()), "{hides}");
        s.press(".side-turns");
        s.frame();
        assert_eq!(
            (s.all(".pane").len(), names(&s).len(), s.says(".tool.on .tool-name")),
            (2, 2, "localhost:3000".into())
        );
        s.run(300.0);
    }
    // The cross of a tab closes that one, and with the last one the side goes.
    s.press(".tool.on .cross");
    s.run(300.0);
    assert_eq!(names(&s), ["localhost:4000"]);
    s.press(".tool.on .cross");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.all(".side-many").len()), (1, 0));
    // As a tab on top, for who asks for it: with the key held, and by the menu.
    let link = s.all(".answer a")[0];
    let ((x, y), pointer, button) = (s.middle(link), Default::default(), PointerButton::Primary);
    let mods = Modifiers { primary: true, ..Modifiers::default() };
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.all(".tab").len()), (1, top + 1));
    s.key(Key::Char('1'), mods);
    s.run(200.0);
    let link = s.all(".answer a")[1];
    s.press_with(link, PointerButton::Secondary);
    s.run(200.0);
    s.choose("Open as a tab");
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), s.all(".tab").len()), (1, top + 2));
}

/// What is there moves aside, and the new half grows out of the edge with it. Its own things stand where they will be.
#[test]
fn splitting_is_one_movement_and_what_a_hand_pulls_is_where_the_hand_is() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    let ends = |s: &mut Screen, at: usize| {
        // Its edge is seen where it is on its way. It is laid out for where it ends.
        let pane = s.all(".pane")[at];
        let [x, _, w, _] = s.seen(pane);
        (x, x + w)
    };
    let (left, right) = ends(&mut s, 0);
    let middle = (left + right) / 2.0;
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    // By hand: by key it would stand there at once.
    s.tap(".answer");
    s.window.nova.act(|d| d.split(nova_desk::Side::Right));
    s.frame();
    assert_eq!(s.all(".pane").len(), 2);
    let tiles = |s: &mut Screen| s.all(".kind").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let first = tiles(&mut s);
    let mut was = right;
    for _ in 0..3 {
        s.frame();
        let now = ends(&mut s, 0).1;
        assert!(now < was && now > middle - 4.0, "{now} after {was}");
        let new = ends(&mut s, 1);
        assert!((new.0 - now - 8.0).abs() < 0.1 && new.1 == right, "it comes out of that edge: {new:?} at {now}");
        was = now;
    }
    s.run(200.0);
    assert_eq!((ends(&mut s, 0).1, tiles(&mut s)), (middle - 4.0, first));
    // By hand.
    let grip = s.one(".between:not(.beside-list) .divider");
    let from = s.middle(grip);
    s.carries(from, (from.0 + 80.0, from.1));
    s.frame();
    assert!((ends(&mut s, 0).1 - middle - 76.0).abs() < 1.0, "{:?}", ends(&mut s, 0));
    // Another tab, and back: nothing moves.
    s.does(InputEvent::PointerUp {
        x: from.0 + 80.0,
        y: from.1,
        button: PointerButton::Primary,
        pointer: Default::default(),
        mods: Modifiers::default(),
    });
    s.press("#new-tab");
    s.key(Key::Tab, ctrl);
    let there = ends(&mut s, 0).1;
    s.run(300.0);
    assert_eq!((s.all(".pane").len(), ends(&mut s, 0).1), (2, there), "nothing moves");
    // By key it is there with the next picture.
    s.does(InputEvent::KeyDown { key: Key::Char('w'), mods: ctrl, repeat: false, physical: Default::default() });
    s.frame();
    assert_eq!((s.all(".pane").len(), ends(&mut s, 0)), (1, (left, right)));
}

#[test]
fn a_new_half_comes_out_of_its_edge() {
    let of = |x, y, w, h| Place { x, y, w, h };
    let was = [Pane { id: 0, view: View::Control, area: of(0.0, 0.0, 1.0, 1.0) }];
    for (it, sides) in [
        (of(0.5, 0.0, 0.5, 1.0), [false, false, false, true]),
        (of(0.0, 0.0, 0.5, 1.0), [false, true, false, false]),
        (of(0.0, 0.7, 1.0, 0.3), [true, false, false, false]),
    ] {
        assert_eq!(comes_out(it, &was), Some((0, sides)));
    }
    assert_eq!(comes_out(was[0].area, &was), None, "it made no room for itself");
    // Half way it comes out of where that edge is just then. Where that has gone no way yet it begins behind the gap, so by
    // that much less than nothing: with nothing the two would touch at first, and the gap would only open on the way.
    let (new, old) = (Rect::new(504.0, 0.0, 496.0, 700.0), Rect::new(0.0, 0.0, 800.0, 700.0));
    assert_eq!(edge_of(new, old, [false, false, false, true], 8.0), Rect::new(808.0, 0.0, 192.0, 700.0));
    let whole = Rect::new(0.0, 0.0, 1000.0, 700.0);
    assert_eq!(edge_of(new, whole, [false, false, false, true], 8.0), Rect::new(1008.0, 0.0, -8.0, 700.0));
}

/// A page makes itself anew for each size it is told. It hears its last one at once, and what it got is uncovered.
#[test]
fn a_page_is_told_one_size_when_its_tab_is_split_and_when_it_gets_the_room_back() {
    let mut s = Screen::new();
    crate::pages::tests::page(&mut s);
    let room = |s: &mut Screen| {
        let at = s.one(".page-room");
        s.rect(at)
    };
    let edge = |s: &Screen| s.seen(s.all(".pane")[0])[2];
    let (whole, wide) = (room(&mut s), edge(&s));
    // A second time has to move like the first. By hand: by key it is there at once.
    for _ in 0..2 {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        s.window.nova.act(|d| d.split(nova_desk::Side::Right));
        s.run(32.0);
        let half = room(&mut s);
        assert!(half[2] < whole[2] / 2.0, "{half:?} of {whole:?}");
        assert!(edge(&s) > half[2] + 20.0 && edge(&s) < wide, "its edge is on its way: {}", edge(&s));
        s.run(300.0);
        assert_eq!(room(&mut s), half);
        let rests = edge(&s);
        s.window.nova.act(|d| d.run(nova_desk::Command::Close));
        s.run(32.0);
        assert_eq!((s.all(".pane").len(), room(&mut s)), (1, whole));
        assert!(edge(&s) > rests && edge(&s) < wide - 20.0, "it is uncovered: {}", edge(&s));
        s.run(300.0);
        assert_eq!((edge(&s), room(&mut s)), (wide, whole));
    }
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.holds(Key::Char('d'), ctrl, false);
    s.holds(Key::Char('w'), ctrl, false);
    assert_eq!((s.all(".pane").len(), edge(&s), room(&mut s)), (1, wide, whole));
}

#[test]
fn a_talk_wraps_once_as_the_pane_beside_it_opens() {
    for (width, height) in [(1000.0, 700.0), (1440.0, 900.0)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(width, height, 1.0);
        if width == 1000.0 {
            s.window.nova.act(|d| d.resize(1));
        }
        s.run(300.0);
        let answer = (1..48)
            .map(|i| format!("Step {i}. Read the result and check the totals for each day.\\n\\n"))
            .collect::<String>();
        s.say(&format!("read a.ts\nread b.ts\nsay {answer}"));
        s.until("it ended", |s| s.says(".answer").contains("Step 47") && s.all(".talk-does").is_empty());
        s.run(500.0);
        let text = s.one(".answer");
        // With its side open, and at the narrowest that has room for both.
        let pane = s.window.nova.desk.tab().unwrap().at;
        s.window.nova.act(|d| d.open_tool(pane, Opens::Changes));
        s.frame();
        assert_eq!(s.all(".pane").len(), 2);
        let heights: Vec<_> = (0..9)
            .map(|_| {
                let h = s.rect(text)[3];
                s.frame();
                h
            })
            .collect();
        assert!(heights.iter().all(|&h| h == heights[8] && h > 0.0), "{width} wide: {heights:?}");
    }
}

/// After everything was killed the window stands before its engine has said what is in it. The page beside the talk was then a
/// second talk without an agent for good, and what one sent there was never heard.
#[test]
fn a_page_that_is_known_late_is_no_talk() {
    use nova_model::{
        Down, Host, HostId, Kind, PROTOCOL, Profile, Row, StartId, Thing, ThingId, Workspace, WorkspaceId,
    };
    let (mut s, now, road, space) = (Screen::new(), crate::nova::now(), "ssh:tower", WorkspaceId::new());
    let thing = |kind, name: &str, from| Thing { from, ..Thing::new(ThingId::new(), space, kind, name.into(), now) };
    let home = thing(Kind::Thread { pick: None }, "The shop", None);
    let page = thing(Kind::Page { url: "http://localhost:3000".into(), profile: Profile::Mine }, "Shop", Some(home.id));
    let host = Host {
        id: HostId::new(),
        name: "Tower".into(),
        system: "linux".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let (talk, late) = (home.id, page.id);
    s.window.nova.act(|d| {
        d.link(road);
        d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(
            road,
            Down::Rows {
                rev: 9,
                rows: vec![Row::Workspace(Workspace::new(space, "shop".into(), None, now)), Row::Thing(home)],
                anew: true,
            },
        );
        d.go(View::Thing(talk));
        d.look_beside(talk, late);
    });
    s.run(300.0);
    assert_eq!(
        (s.all(".pane").len(), s.all(".page-room").len()),
        (2, 0),
        "its place is there, and nobody knows what it is"
    );
    s.window.nova.act(|d| d.hear(road, Down::Rows { rev: 10, rows: vec![Row::Thing(page)], anew: false }));
    s.run(300.0);
    assert_eq!((s.all(".page-room").len(), s.all(".talk").len()), (1, 1), "the page, and one talk");
}

/// So many pages beside a talk.
fn pages_beside(many: usize) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 850.0, 1.0);
    let links: String = (0..many).map(|n| format!("[Shop {n}](http://localhost:{}) ", 3100 + n)).collect();
    s.say(&format!("say {links}"));
    s.until("the links", |s| s.all(".answer a").len() == many && s.window.nova.desk.running().is_empty());
    for at in 0..many {
        s.press_with(s.all(".answer a")[at], PointerButton::Primary);
        s.run(300.0);
    }
    s
}

fn asks_tab(s: &mut Screen, name: &str, does: &str) {
    let tab = s.all(".tool-name").into_iter().find(|it| s.window.ui.text_content(*it) == name).expect("the tab");
    s.press_with(tab, PointerButton::Secondary);
    s.choose(does);
    s.run(300.0);
}

/// A menu with three open tabs, a heading "Put away", 36 older ones and a large button for all of it made sense to nobody.
#[test]
fn the_arrow_is_there_only_when_tabs_do_not_fit_and_lists_the_open_ones_with_a_cross_each() {
    for many in [1, 3] {
        let s = pages_beside(many);
        assert_eq!(
            (s.all(".tool").len(), s.all(".more-tools").len()),
            (many, 0),
            "{many} fit, so there is nothing more"
        );
    }
    let mut s = twelve_pages();
    let shown = s.all(".tool").len();
    assert_eq!(s.says(".more-tools"), format!("+{}", 12 - shown));
    s.press(".more-tools");
    s.run(300.0);
    assert_eq!(
        (s.all(".holds-one").len(), s.all(".holds-list button").len()),
        (12, 24),
        "a name and a cross, and no more"
    );
    for cross in s.all(".holds-one > .icon") {
        let look = s.window.ui.box_size(cross);
        assert!(look.w >= 24.0 && s.window.ui.visible(cross), "one sees that it can be closed");
    }
    // The cross closes that one, and the list stays.
    let cross = s.all(".holds-one > .icon")[3];
    s.window.ui.click(cross);
    s.run(300.0);
    let names = s.each(".holds-go");
    assert!(names.len() == 11 && !names.contains(&"localhost:3103".to_owned()), "{names:?}");
    // Down to those that fit: then nothing is left to say about more, and the list goes with its arrow.
    while !s.all(".holds-one").is_empty() {
        let cross = s.all(".holds-one > .icon")[0];
        s.window.ui.click(cross);
        s.run(400.0);
    }
    let left = s.window.nova.desk.tabs_beside(talk_here(&s)).len();
    assert_eq!((s.all(".tool").len(), s.all(".more-tools").len()), (left, 0));
    assert!(left >= 2, "all that are left have room: {left}");
}

fn talk_here(s: &Screen) -> nova_model::ThingId {
    s.window.nova.desk.talk_of(s.window.nova.desk.tab().unwrap().at).unwrap()
}

/// What was closed comes back with its key, the last one first, and no list says them.
#[test]
fn what_was_closed_stands_on_no_new_tab_and_its_key_opens_it_as_it_was() {
    let mut s = pages_beside(3);
    for port in [3101, 3102] {
        let name = format!("localhost:{port}");
        asks_tab(&mut s, &name, "Close");
    }
    s.press(".tools [id^=adds-]");
    s.run(300.0);
    let none = |s: &Screen| s.all(".closed").is_empty() && !s.text().contains("Recently closed");
    assert!(none(&s), "{}", s.text());
    s.press("#new-tab");
    s.run(300.0);
    assert!(none(&s), "{}", s.text());
    for port in [3102, 3101] {
        s.key(Key::Char('t'), Modifiers { primary: true, shift: true, ..Modifiers::default() });
        s.run(400.0);
        assert_eq!(s.says(".tool.on .tool-name"), format!("localhost:{port}"));
    }
}

/// Close, Close others and Close all are in the menu of the tab, and nowhere large. One press takes it back as it stood.
#[test]
fn others_and_all_close_from_the_menu_of_a_tab_and_undo_has_them_back() {
    use nova_model::{Act, ActId, Do, Down, Job, JobId, JobKind, JobState, Kind, Row, Thing, ThingId, Up};
    let mut s = twelve_pages();
    let talk = talk_here(&s);
    s.window.nova.act(|d| d.choose_tool(d.tabs_beside(talk)[0]));
    s.run(400.0);
    let stood =
        |s: &Screen| (s.window.nova.desk.tabs_beside(talk), s.says(".tool.on .tool-name"), s.each(".tool-name"));
    let before = stood(&s);
    assert_eq!((before.0.len(), before.1.as_str()), (12, "localhost:3100"));
    for (does, left, says) in [("Close others", 1, "11 pages closed"), ("Close all", 0, "12 pages closed")] {
        asks_tab(&mut s, "localhost:3100", does);
        assert_eq!(s.window.nova.desk.tabs_beside(talk).len(), left, "{does}");
        assert!(s.says(".note").starts_with(says), "{}", s.says(".note"));
        s.press("#note-undo");
        s.run(400.0);
        assert_eq!(stood(&s), before, "{does}");
        assert!(s.all(".note:not(.bye)").is_empty(), "{does}");
        s.window.nova.act(|d| d.run(nova_desk::Command::Reopen));
        s.run(400.0);
        assert_eq!(stood(&s), before, "{does}: nothing is left closed");
    }
    // A server runs in one more. It stays, and is told.
    // Its engine has to know it, or says of what one closes that it is not there.
    let id = ThingId::new();
    let workspace = s.window.nova.desk.thing(talk).unwrap().workspace;
    let kind = Kind::Terminal { shell: Some(crate::terminal::tests::SH.into()) };
    let act = Act::Make { id, workspace, kind, name: Some("Build".into()) };
    s.window.nova.ask(talk, Up::Do(Do { id: ActId::new(), act }));
    s.until("the terminal", |s| s.window.nova.desk.thing(id).is_some());
    let row = Thing { from: Some(talk), ..s.window.nova.desk.thing(id).unwrap().clone() };
    let job = Job {
        id: JobId::new(),
        thing: talk,
        kind: JobKind::Server,
        words: "npm run dev".into(),
        folder: String::new(),
        call: None,
        terminal: Some(id),
        ports: vec![],
        since: 1,
        state: JobState::Runs,
        settled: false,
        idle: None,
    };
    s.window.nova.act(|d| {
        d.look_beside(talk, id);
        d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(row)], anew: false });
        d.hear(nova_desk::HERE, Down::Jobs(vec![job]));
    });
    s.run(300.0);
    asks_tab(&mut s, "localhost:3100", "Close all");
    assert_eq!(s.window.nova.desk.tabs_beside(talk), [View::Thing(id)]);
    assert!(s.says(".note").starts_with("12 pages closed. One is still running and stays open"), "{}", s.says(".note"));
    // Closed by itself it goes on, which is said with the way to stop it.
    s.press(".tool .cross");
    s.run(300.0);
    assert!(s.window.nova.desk.tabs_beside(talk).is_empty());
    assert!(s.says(".note").contains("is still running.") && s.says("#note-undo") == "Stop", "{}", s.says(".note"));
}

/// Tabs, pages, drawings and files are closed, letters and questions wait for later, and a session is settled.
#[test]
fn nothing_a_person_reads_is_put_away() {
    fn found(source: &str) -> Vec<&str> {
        let said = |line: &&str| {
            let line = line.trim_start();
            let words = line.split('"').skip(1).step_by(2).collect::<String>().to_lowercase();
            !line.starts_with("//") && ["put away", "puts away", "put all away"].iter().any(|it| words.contains(it))
        };
        source.lines().filter(said).collect()
    }
    assert_eq!(found("    // \"Put away\"\n    <h3>\"Put away\"</h3>\n    gone(\"Closed\")").len(), 1, "it finds one");
    fn walk(folder: &std::path::Path, all: &mut Vec<std::path::PathBuf>) {
        for it in std::fs::read_dir(folder).unwrap().flatten().map(|it| it.path()) {
            if it.is_dir() {
                walk(&it, all);
            } else if it.extension().is_some_and(|it| it == "rs") && !it.to_string_lossy().contains("tests") {
                all.push(it);
            }
        }
    }
    let (here, mut all) = (std::path::Path::new(env!("CARGO_MANIFEST_DIR")), vec![]);
    for folder in ["src", "../crates/nova-desk/src", "../crates/nova-host/src"] {
        walk(&here.join(folder), &mut all);
    }
    assert!(all.len() > 200, "it read {} files", all.len());
    let wrong: Vec<_> = all
        .iter()
        .flat_map(|it| {
            let source = std::fs::read_to_string(it).unwrap();
            found(&source).into_iter().map(|line| format!("{}: {line}", it.display())).collect::<Vec<_>>()
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// With one tab, three and twelve, at every width and in both looks: the strip, the list, the menu of a tab and a new tab.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "NOVA_PICTURES"]
fn pictures_of_the_tabs_beside_a_talk() {
    for many in [1, 3, 12] {
        let mut s = pages_beside(many);
        for (look, name) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 700.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(400.0);
                s.shot(&format!("tabs-{many}-{name}-{wide}"));
                if !s.all(".more-tools").is_empty() {
                    s.press(".more-tools");
                    s.run(400.0);
                    s.shot(&format!("tabs-{many}-{name}-{wide}-list"));
                    let [x, y, w, h] = s.rect(s.one(".holds-list"));
                    assert!(x >= 0.0 && y >= 0.0 && x + w <= wide && y + h <= high, "{x} {y} {w} {h} in {wide}");
                    s.key(Key::Escape, Modifiers::default());
                    s.run(300.0);
                }
                let tab = s.one(".tool.on .tool-name");
                s.press_with(tab, PointerButton::Secondary);
                s.run(400.0);
                s.shot(&format!("tabs-{many}-{name}-{wide}-menu"));
                s.key(Key::Escape, Modifiers::default());
                s.run(300.0);
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        asks_tab(&mut s, &format!("localhost:{}", 3100 + many - 1), if many == 1 { "Close" } else { "Close all" });
        s.shot(&format!("closed-{many}-note"));
        s.window.nova.untell();
        s.press("[id^=turns-]");
        s.run(400.0);
        for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 700.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.shot(&format!("closed-{many}-{wide}"));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.press("#new-tab");
        s.run(400.0);
        s.shot(&format!("closed-{many}-new"));
    }
}

/// Told by a person, 27 December: panes side by side do not slide smoothly. The words in them trembled up and down in every
/// picture, and a pane that got its room back wrapped them anew twice on the way.
#[test]
fn what_one_reads_in_a_pane_slides_with_its_edge_and_is_wrapped_once() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let long: String = (1..60)
        .map(|n| format!("Part {n}. The till takes the order once now, and a second press while it is on its way does nothing, which is what the shop asked for in the letter of Monday.\\n\\n"))
        .collect();
    s.say(&format!("read a.ts\nsay {long}"));
    s.until("it ended", |s| s.says(".answer").contains("Part 59") && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let last = *s.all(".answer p").last().unwrap();
    // A half opens and closes, then the list at the left goes and comes.
    use nova_desk::{Command, Side};
    let does: [(&str, fn(&mut Screen)); 4] = [
        ("opens", |s| _ = s.window.nova.act(|d| d.split(Side::Right))),
        ("closes", |s| s.window.nova.act(|d| d.run(Command::Close))),
        ("the list goes", |s| s.window.nova.act(|d| d.run(Command::List))),
        ("the list comes", |s| s.window.nova.act(|d| d.run(Command::List))),
    ];
    for (what, does) in does {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        let pane = s.all(".pane")[0];
        let begins = s.seen(pane);
        does(&mut s);
        s.pictures.invalidate();
        let way: Vec<_> = (0..26)
            .map(|_| {
                s.moment();
                let [x, _, w, _] = s.seen(pane);
                (x, x + w, s.window.ui.rect_now(last).raw())
            })
            .collect();
        let end = way[25];
        for it in &way {
            assert_eq!((it.2.w, it.2.h), (end.2.w, end.2.h), "{what}: its lines are where they will be: {way:?}");
            assert!((it.2.y - end.2.y).abs() < 0.1, "{what}: no word goes up or down: {way:?}");
        }
        // Its column goes one way from where it began to where it begins. Up to 28 December it went with the middle of its
        // pane, and was cut at its left on the way.
        let starts = |it: &(f32, f32, stencil_ui::gfx::Rect)| it.2.x;
        let far = starts(&end) - starts(&way[0]);
        let steps = way.windows(2).map(|it| starts(&it[1]) - starts(&it[0]));
        assert!(steps.into_iter().all(|it| it * far >= -0.05), "{what}: the words go one way: {way:?}");
        assert!(way.iter().all(|it| starts(it) >= it.0), "{what}: they are never cut: {way:?}");
        // Both edges only get slower, and stand in no picture until they are there.
        let edges = |it: &(f32, f32, stencil_ui::gfx::Rect)| [it.0, it.1];
        for side in 0..2 {
            let steps: Vec<_> = way.windows(2).map(|it| (edges(&it[1])[side] - edges(&it[0])[side]).abs()).collect();
            let far = (edges(&end)[side] - [begins[0], begins[0] + begins[2]][side]).abs();
            assert!(steps.windows(2).all(|it| it[1] <= it[0] + 0.05), "{what}: it only gets slower: {steps:?}");
            assert!(far < 10.0 || steps[..10].iter().all(|it| *it > 0.0), "{what}: it stands: {steps:?}");
        }
        s.run(300.0);
    }
}

/// What two halves cost on their way and what one sees of it, on a screen of 120 pictures a second: a line for each moment.
/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "numbers to look at"]
fn measures_of_two_talks() {
    measures("talk");
}

#[test]
#[ignore = "numbers to look at"]
fn measures_of_a_talk_and_a_page() {
    measures("page");
}

fn measures(beside: &str) {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut out = String::new();
    let mut line = |s: &mut Screen, scene: &str, n: usize, it: &crate::tests::Moment| {
        let panes: Vec<_> = s.all(".pane").into_iter().map(|it| s.seen(it)).collect();
        let panes: Vec<_> = panes.iter().map(|r| format!("{:.2}+{:.2}", r[0], r[2])).collect();
        let words = s.all(".pane .answer p").last().map(|it| s.window.ui.rect_now(*it).raw());
        let words = words.map_or(String::new(), |r| format!("{:.2} {:.2} {:.2} {:.2}", r.x, r.y, r.w, r.h));
        out += &format!(
            "{scene}\t{n}\t{}\t{}\t{:.2}\t{:.2}\t{}\t{words}\n",
            u8::from(it.drawn),
            it.laid,
            it.works,
            it.draws,
            panes.join(" ")
        );
    };
    {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.window.rate.screen = 120.0;
        let long: String = (1..80).map(|n| format!("Part {n}. The till takes the order once now, and a second press while it is on its way does nothing, which is what the shop asked for in the letter of Monday.\\n\\n")).collect();
        s.say(&format!("read a.ts\nsay {long}"));
        s.until("it ended", |s| s.says(".answer").contains("Part 79") && s.window.nova.desk.running().is_empty());
        s.run(1500.0);
        s.image();
        let mut films = |s: &mut Screen, scene: &str, many: usize| {
            s.pictures.invalidate();
            for n in 0..many {
                let it = s.moment();
                line(s, &format!("{beside} {scene}"), n, &it);
            }
        };
        // By hand: by key it is there at once.
        s.tap(".pane.on .field");
        if beside == "page" {
            let talk = s.window.nova.here().unwrap();
            let page =
                nova_model::Kind::Page { url: "https://example.test/start".into(), profile: nova_model::Profile::Mine };
            s.window.nova.act(|d| d.page_beside(talk, page, "Example"));
        } else {
            s.window.nova.act(|d| d.split(nova_desk::Side::Right));
        }
        films(&mut s, "opens", 40);
        s.run(400.0);
        let grip = s.one(".between:not(.beside-list) .divider");
        let ((x, y), pointer, mods) = (s.middle(grip), Default::default(), Modifiers::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
        for by in 1..=60 {
            let x = x - by as f32 * 2.5;
            s.does(InputEvent::PointerMove { x, y, pointer, mods });
            films(&mut s, &format!("pulled to {x}"), 1);
        }
        s.does(InputEvent::PointerUp { x: x - 150.0, y, button: PointerButton::Primary, pointer, mods });
        s.run(400.0);
        let shuts = s.window.nova.desk.tab().unwrap().panes()[1].id;
        s.window.nova.act(|d| d.focus_pane(shuts));
        s.run(200.0);
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", false);
        s.window.nova.act(|d| d.run(nova_desk::Command::Close));
        films(&mut s, "closes", 40);
        s.run(400.0);
        // The list at the left goes and comes.
        for scene in ["list goes", "list comes"] {
            s.window.ui.toggle_class(root, "by-key", false);
            s.window.nova.act(|d| d.run(nova_desk::Command::List));
            films(&mut s, scene, 40);
            s.run(400.0);
        }
    }
    std::fs::write(folder.join(format!("halves-{beside}.tsv")), out).unwrap();
}

/// Two talks beside each other: the words, the box and what stands under it have one middle line, and it is that of their
/// own half, however wide the one or the other is.
#[test]
fn what_stands_in_a_half_has_its_middle_in_that_half() {
    let mut s = Screen::new();
    s.say("say The price changed from three to four.");
    s.until("an answer", |s| s.says(".answer").contains("price changed") && s.window.nova.desk.running().is_empty());
    s.key(Key::Char('d'), Modifiers { primary: true, ..Modifiers::default() });
    s.until("two", |s| s.all(".pane").len() == 2);
    let mut off = halves(&mut s, "new", &[".box", ".kinds", ".sites"]);
    s.say("say A second one stands here.");
    s.until("an answer", |s| s.says(".pane.on .answer").contains("second") && s.window.nova.desk.running().is_empty());
    off.extend(halves(&mut s, "both", &[".talk-row", ".box", ".foot-under-box"]));
    assert!(off.is_empty(), "{off:#?}");
}

/// How far each of these is beside the middle of its half, at every width.
fn halves(s: &mut Screen, name: &str, all: &[&str]) -> Vec<String> {
    let mut off = vec![];
    for (w, h) in [(1440.0, 900.0), (3600.0, 2182.0)] {
        s.window.ui.set_viewport(w, h, 1.0);
        for share in [50, 30, 70] {
            let id = s.window.nova.desk.tab().unwrap().dividers()[0].id;
            s.window.nova.act(|d| d.share(id, share as f32 / 100.0));
            s.run(700.0);
            s.shot(&format!("halves-{name}-{w}-{share}"));
            for (n, pane) in s.all(".pane").into_iter().enumerate() {
                let of = |[x, _, w, _]: [f32; 4]| x + w / 2.0;
                let middle = of(s.rect(pane));
                for what in all {
                    let Some(it) = s.window.ui.query_all_in(pane, what).unwrap().first().copied() else { continue };
                    let by = of(s.rect(it)) - middle;
                    if by.abs() > 0.6 {
                        off.push(format!("{w} {share} {n} {what}: {by}"));
                    }
                }
            }
        }
    }
    off
}

/// Something light stands before the first letter of the hint, as high as a line.
fn shows_caret(s: &mut Screen, field: stencil_ui::NodeId) -> bool {
    let [x, y, _, h] = s.rect(field).map(|it| it as u32);
    let image = s.image();
    let light = |x| (y..y + h).filter(|y| image.pixel(x, *y).0[0] > 200).count();
    let most = (x + 4..x + 15).map(light).max().unwrap();
    most >= 12
}

/// One name for it in the three places, and each does the same: a session in the other half, in the same project, and what
/// one types goes there.
#[test]
fn a_session_begins_beside_another_from_the_box_the_dots_and_a_key() {
    const CTRL: Modifiers = Modifiers { primary: true, secondary: false, shift: false, alt: false, alt_right: false };
    for way in ["plus", "dots", "key"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        let folder = s.folder().to_string_lossy().into_owned();
        let one = s.window.nova.here().unwrap();
        let project = s.window.nova.act(|d| {
            let project = d.make_project(0, "Shop", Some(folder));
            d.choose_project(one, project);
            project
        });
        s.say("say Hello");
        s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
        match way {
            "plus" => s.press(".pane.on .with-plus"),
            "dots" => s.press(".pane.on [aria-label=More]"),
            _ => s.key(Key::Char('d'), CTRL),
        }
        if way != "key" {
            s.run(300.0);
            assert!(s.each(".pop:not(.closing) .mi").iter().any(|it| it.contains(super::BESIDE_IT)), "{way}");
            s.choose(super::BESIDE_IT);
        }
        s.run(16.0);
        let new = s.window.nova.here().unwrap();
        assert!(new != one && s.window.nova.desk.thing(new).is_none(), "{way}");
        assert_eq!(s.window.nova.desk.project_of(new), Some(project), "{way}");
        // It blinks: half a second there, half a second not.
        s.run(300.0);
        let field = s.window.ui.get_element_by_id(&crate::nova::box_id(new)).unwrap();
        assert_eq!(s.window.ui.focused(), Some(field), "{way}: the caret is there");
        assert_eq!(s.all(".pane").len(), 2, "{way}");
        assert!(shows_caret(&mut s, field), "{way}: and one sees it");
        assert!(s.all(".bring-first").is_empty(), "{way}: nobody sets up Nova there");
        s.shot(&format!("beside-from-{way}"));
        s.types("Hi there");
        assert_eq!((s.window.nova.desk.paper(new).text, s.window.nova.desk.paper(one).text), ("Hi there", ""), "{way}");
    }
}

/// A third one comes only where each keeps its room. Else nothing happens, and nothing is said.
#[test]
fn a_third_session_beside_two_needs_room_for_each() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    for _ in 0..3 {
        s.key(Key::Char('d'), ctrl);
        s.run(400.0);
        assert_eq!((s.all(".pane").len(), s.all(".note").len()), (2, 0));
    }
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.run(300.0);
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    let wide: Vec<_> = s.all(".pane").into_iter().map(|it| s.rect(it)[2]).collect();
    assert!(wide.len() == 3 && wide.iter().all(|it| *it >= 420.0), "{wide:?}");
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    assert_eq!((s.all(".pane").len(), s.all(".note").len()), (3, 0));
}

/// Where there is no room for it, a press at the other session does not even take the caret there.
#[test]
fn a_session_that_does_not_begin_leaves_the_caret_where_it_is() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    let (front, field) = (s.window.nova.here(), s.window.ui.focused());
    assert!(field.is_some());
    // As the menu of the other half and the key ask for it, whatever was pressed before.
    let tab = s.window.nova.desk.tab().unwrap();
    let other = tab.panes().iter().find(|it| it.id != tab.at).unwrap().id;
    for pane in [Some(other), None] {
        s.window.nova.act_then_type(|d| d.begin_beside(pane));
        s.run(400.0);
        assert_eq!(s.window.nova.here(), front);
    }
    assert_eq!((s.all(".pane").len(), s.window.nova.here()), (2, front));
    assert_eq!(s.window.ui.focused(), field);
    // The key leaves also what is open over it.
    crate::reach::come(&mut s.window.nova);
    s.run(400.0);
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    assert!(!s.all(".from-nova:not(.bye)").is_empty(), "nothing began, so nothing goes");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    // And no menu offers what would not begin.
    let mut offers = |s: &mut Screen, opens: &str| {
        let at = s.all(opens)[0];
        s.press_with(at, PointerButton::Primary);
        s.run(400.0);
        let all = s.each(".pop:not(.closing) .mi");
        assert!(!all.is_empty(), "{opens}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        all.iter().any(|it| it.contains(super::BESIDE_IT))
    };
    for opens in [".pane [aria-label=More]", ".pane.on .with-plus"] {
        assert!(!offers(&mut s, opens), "{opens}");
    }
    s.window.ui.set_viewport(1700.0, 900.0, 1.0);
    s.run(400.0);
    for opens in [".pane [aria-label=More]", ".pane.on .with-plus"] {
        assert!(offers(&mut s, opens), "{opens}");
    }
}

/// Four columns would have the room that is least for each, and three sessions not theirs.
#[test]
fn a_page_beside_three_sessions_takes_no_room_from_them() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(2400.0, 900.0, 1.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act_then_type(|d| d.open_tool(pane, nova_desk::Opens::Page));
    s.run(400.0);
    let all = |s: &Screen| s.window.nova.desk.tab().unwrap().panes().into_iter().map(|it| it.id).collect::<Vec<_>>();
    let page = all(&s).into_iter().find(|it| *it != pane).unwrap();
    for _ in 0..2 {
        s.window.nova.act_then_type(|d| d.begin_beside(Some(pane)));
        s.run(400.0);
    }
    assert_eq!(s.all(".pane").len(), 4, "with room for all of them");
    let mut without = 0;
    for wide in (1560..2400).step_by(20) {
        s.window.ui.set_viewport(wide as f32, 900.0, 1.0);
        s.run(300.0);
        let of = |s: &mut Screen, id| s.window.ui.get_element_by_id(&format!("pane-{id}")).map(|it| s.rect(it)[2]);
        let there = of(&mut s, page).is_some();
        without += usize::from(!there);
        let sessions = all(&s).into_iter().filter(|it| *it != page).collect::<Vec<_>>();
        let long: Vec<_> = sessions.into_iter().filter_map(|it| of(&mut s, it)).collect();
        assert_eq!(long.len(), 3, "{wide}: a page goes before a session");
        assert!(!there || long.iter().all(|it| *it >= 419.5), "{wide}: {long:?}");
    }
    assert!(without > 0, "in the narrower ones it waits");
}

/// The others are only behind it, and need their room again.
#[test]
fn a_session_that_fills_the_room_is_counted_with_those_behind_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    let fills = Modifiers { shift: true, ..ctrl };
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    s.key(Key::Enter, fills);
    s.run(400.0);
    assert_eq!(s.all(".pane").len(), 1);
    for _ in 0..2 {
        s.key(Key::Char('d'), ctrl);
        s.run(400.0);
        assert_eq!(s.window.nova.desk.tab().unwrap().views().len(), 2, "no third one behind it");
    }
    // With room for three it stands beside the others, and none of them fills the room.
    s.window.ui.set_viewport(1700.0, 900.0, 1.0);
    s.run(300.0);
    s.key(Key::Char('d'), ctrl);
    s.run(400.0);
    let wide: Vec<_> = s.all(".pane").into_iter().map(|it| s.rect(it)[2]).collect();
    assert!(wide.len() == 3 && wide.iter().all(|it| *it >= 420.0), "{wide:?}");
}

/// Who wants a session there gets it. The pages wait behind their session, as in a window that gets narrower.
#[test]
fn a_side_gives_way_to_a_new_session_and_comes_back() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1240.0, 900.0, 1.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let one = s.window.nova.here().unwrap();
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act_then_type(|d| d.open_tool(pane, nova_desk::Opens::Page));
    s.run(400.0);
    assert_eq!(s.window.nova.desk.aside(pane), Some(nova_desk::Aside::Shown));
    s.window.nova.act_then_type(|d| d.begin_beside(Some(pane)));
    s.run(500.0);
    let new = s.window.nova.here().unwrap();
    assert!(new != one && s.window.nova.desk.thing(new).is_none());
    // Two sessions have their room, and the page waits.
    let wide = |s: &mut Screen| s.all(".pane").into_iter().map(|it| s.rect(it)[2]).collect::<Vec<_>>();
    let two = wide(&mut s);
    assert!(two.len() == 2 && two.iter().all(|it| *it >= 367.0), "{two:?}");
    assert_eq!(s.window.nova.desk.tab().unwrap().views().len(), 3, "nothing of it was closed");
    s.window.ui.set_viewport(1800.0, 900.0, 1.0);
    s.run(500.0);
    assert_eq!(wide(&mut s).len(), 3, "with room it is there again");
}

/// Changes, a plan or the Inbox beside a session are no things of their own, and what was given was the whole session.
#[test]
fn a_tab_beside_a_session_is_given_only_when_it_is_a_thing_of_its_own() {
    use crate::float::Under;
    use crate::gives::{Below, held_over};
    let (mut s, all) = crate::table::tests::sessions(&["Till", "Receipt"]);
    let talk = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(talk, Opens::Changes));
    s.until("changes beside the talk", |s| s.all(".pane").len() == 2);
    s.run(300.0);
    let view = View::Changes(all[1]);
    let side = s.window.nova.desk.tab().unwrap().panes().iter().find(|it| it.view == view).unwrap().id;
    let gives = |s: &mut Screen| {
        s.run(300.0);
        let all = s.each(".pop:not(.closing) .mi");
        assert!(!all.is_empty(), "{}", s.text());
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        all.iter().any(|it| it.starts_with("Send to"))
    };
    super::holds::menu(&mut s.window.nova, view, all[1], Under::Node("tabs".into()));
    assert!(!gives(&mut s), "the menu of its tab");
    super::more(&mut s.window.nova, side, Under::Node("tabs".into()));
    assert!(!gives(&mut s), "the menu of its pane");
    let row = Below::Line(all[0], [0.0; 4]);
    assert!(held_over(&s.window.nova, nova_desk::Hold::Pane(side), &row, None).is_none(), "by hand");
    super::more(&mut s.window.nova, talk, Under::Node("tabs".into()));
    assert!(gives(&mut s), "the session itself");
}
