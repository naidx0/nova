//! Somebody who did not build the calm list tries to break it: thirty sessions on two computers ask, work, end and fail by
//! turns, while a hand moves over the list, presses and types.

use std::collections::HashMap;

use nova_desk::{Left as Line, Lines};
use nova_model::{
    Down, Host, HostId, Kind, Mark, Ms, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
};
use stencil_ui::{InputEvent, Key, Modifiers, NodeId};

use crate::tests::Screen;

const ROADS: [&str; 2] = ["ssh:mini", "ssh:book"];
const LONG: &str = "May I change the till too, and with it all of the receipts of the last year?";

struct Dice(u64);

impl Dice {
    fn to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

struct Crowd {
    all: Vec<(usize, Thing)>,
    rev: u64,
    now: Ms,
}

impl Crowd {
    fn new(s: &mut Screen, count: usize) -> Self {
        let now = s.window.nova.desk.now();
        let mut it = Self { all: vec![], rev: 1, now };
        let spaces = ROADS.map(|_| {
            let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
            space.rev = 1;
            space
        });
        for n in 0..count {
            let on = n % 2;
            let name = format!("Session {n} of the shop and all of its labels");
            let made = now - (n as Ms + 1) * 60_000;
            let mut one = Thing::new(ThingId::new(), spaces[on].id, Kind::Thread { pick: None }, name, made);
            (one.rev, one.mark) = (1, Mark::Seen);
            it.all.push((on, one));
        }
        for (on, road) in ROADS.into_iter().enumerate() {
            let host = Host {
                id: HostId::new(),
                name: ["Mac mini", "MacBook Pro"][on].into(),
                system: "macos".into(),
                laptop: on == 1,
                made: None,
                version: "1".into(),
            };
            let rows = it.all.iter().filter(|it| it.0 == on).map(|it| Row::Thing(it.1.clone()));
            let rows = [Row::Workspace(spaces[on].clone())].into_iter().chain(rows).collect();
            s.window.nova.act(|d| {
                d.link(road);
                d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
                d.hear(road, Down::Rows { rev: 1, rows, anew: true });
            });
        }
        s.run(400.0);
        it
    }

    fn change(&mut self, s: &mut Screen, at: usize, change: impl FnOnce(&mut Thing, Ms)) {
        (self.rev, self.now) = (self.rev + 1, self.now + 1_000);
        let (on, it) = &mut self.all[at];
        change(it, self.now);
        (it.rev, it.touched) = (self.rev, self.now);
        let rows = vec![Row::Thing(it.clone())];
        s.window.nova.act(|d| d.hear(ROADS[*on], Down::Rows { rev: self.rev, rows, anew: false }));
    }

    /// What an agent does by itself, and now and then it asks.
    fn goes_on(&mut self, s: &mut Screen, dice: &mut Dice) -> String {
        let (at, what) = (dice.to(self.all.len()), dice.to(6));
        self.change(s, at, |it, now| match what {
            0 | 1 => (it.mark, it.line, it.moment) = (Mark::Asks, [LONG, "Now?"][what].into(), Some(now)),
            2 => (it.mark, it.line) = (Mark::Working { work: Work::Write }, "Writing till.rs".into()),
            3 => (it.mark, it.line) = (Mark::Fresh, "All eight are ready.".into()),
            4 => (it.mark, it.line) = (Mark::Stopped, "No room left on the disk".into()),
            _ => (it.mark, it.line) = (Mark::Seen, String::new()),
        });
        format!("{at} does {what}")
    }
}

/// Where each session stands in the list, by its name.
fn rows(s: &mut Screen) -> Vec<(ThingId, [i32; 4])> {
    let lines: Vec<_> = s.window.nova.desk.left().to_vec();
    let ids = lines.into_iter().filter_map(|it| if let Line::One(id) | Line::In(id) = it { Some(id) } else { None });
    let found = |s: &Screen, id: ThingId| -> Option<NodeId> {
        let button = *s.all(&format!(".list #side-{id}, .list #in-{id}")).first()?;
        s.window.ui.closest(button, ".session")
    };
    ids.filter_map(|id| found(s, id).map(|row| (id, s.rect(row).map(|it| it.round() as i32)))).collect()
}

fn points_at(s: &mut Screen, x: f32, y: f32) {
    s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
    s.run(64.0);
}

fn storm(size: u32, wide: f32, lines: Lines, seed: u64) -> Vec<String> {
    let mut s = Screen::new();
    s.window.ui.set_viewport(wide, 900.0, 1.0);
    let mut crowd = Crowd::new(&mut s, 30);
    s.window.nova.act(|d| {
        d.show_lines(lines);
        d.show_size(size as _);
    });
    s.run(400.0);
    let (mut dice, mut bad) = (Dice(seed * 7_919 + 1), vec![]);
    let mut at: Option<(f32, f32)> = None;
    for step in 0..60 {
        let says = format!("{size} %, {wide} wide, {lines:?}, seed {seed}, step {step}");
        // In a narrow window it comes over the others, and goes with a press.
        if s.all(".list").is_empty() {
            crate::left::come(&mut s.window.nova);
            s.run(500.0);
            at = None;
        }
        // The hand.
        match (at, dice.to(8)) {
            (None, 0..=3) => {
                let list = s.one(".list");
                let [_, top, _, high] = s.rect(list).map(|it| it as i32);
                let inside = |it: &(ThingId, [i32; 4])| it.1[1] > top && it.1[1] + it.1[3] < top + high;
                let all: Vec<_> = rows(&mut s).into_iter().filter(inside).collect();
                if let Some((_, [x, y, w, h])) = all.get(dice.to(all.len().max(1))) {
                    let to = ((x + w / 3) as f32, (y + h / 2) as f32);
                    points_at(&mut s, to.0, to.1);
                    at = Some(to);
                }
            }
            (Some(_), 0) => {
                s.over_nothing();
                s.run(600.0);
                at = None;
            }
            (Some((x, y)), 1) => {
                s.press_at(x, y, stencil_ui::PointerButton::Primary);
                s.run(300.0);
                s.types("abc");
            }
            _ => {}
        }
        // It is alive: it moves a little.
        if let Some((x, y)) = at {
            points_at(&mut s, x + (step % 2) as f32, y);
        }
        let before = rows(&mut s);
        let did = crowd.goes_on(&mut s, &mut dice);
        s.run(400.0);
        let after = rows(&mut s);
        if at.is_some() {
            let now: HashMap<_, _> = after.iter().copied().collect();
            for (id, was) in &before {
                match now.get(id) {
                    Some(is) if is == was => {}
                    is => bad.push(format!("{says}, {did}: under the pointer {was:?} went to {is:?}")),
                }
            }
        }
        // One that goes to its new place goes over the others on the way.
        if after.windows(2).any(|it| it[0].1[1] + it[0].1[3] > it[1].1[1] + 1) {
            s.run(1_000.0);
        }
        let after = rows(&mut s);
        for pair in after.windows(2) {
            let ([_, y, _, h], [_, next, ..]) = (pair[0].1, pair[1].1);
            if y + h > next + 1 {
                bad.push(format!("{says}, {did}: one lies over the next, {pair:?}"));
            }
        }
        for row in s.all(".list .session") {
            let [_, y, _, h] = s.rect(row);
            for what in s.window.ui.query_all_in(row, ".name, .works-in, .wants, .end").unwrap_or_default() {
                let [_, top, w, high] = s.rect(what);
                if w > 0.0 && (top < y - 1.0 || top + high > y + h + 1.0) {
                    bad.push(format!("{says}, {did}: words at {top} {high} look out of a row at {y} {h}"));
                }
            }
        }
    }
    bad
}

fn every(wide: f32) {
    let mut bad = vec![];
    for size in [100, 125] {
        for lines in [Lines::Two, Lines::One, Lines::Three] {
            for seed in 1..=3 {
                bad.extend(storm(size, wide, lines, seed));
            }
        }
    }
    let count = bad.len();
    bad.truncate(12);
    assert!(bad.is_empty(), "{count} of them:\n{}", bad.join("\n"));
}

#[test]
fn in_a_storm_no_row_moves_under_a_hand_in_a_wide_window() {
    every(1440.0);
}

#[test]
fn in_a_storm_no_row_moves_under_a_hand_in_a_window_of_a_thousand() {
    every(1000.0);
}

#[test]
fn in_a_storm_no_row_moves_under_a_hand_in_a_narrow_window() {
    every(860.0);
}

/// #747: "A card of the list comes only when the pointer moved onto the row, never because the row moved."
#[test]
fn a_row_that_slides_under_a_pointer_that_lies_still_brings_no_card() {
    let mut s = Screen::new();
    let mut crowd = Crowd::new(&mut s, 30);
    let second = rows(&mut s)[1].1;
    let (x, y) = ((second[0] + 40) as f32, (second[1] + second[3] / 2) as f32);
    points_at(&mut s, x, y);
    s.press_at(x, y, stencil_ui::PointerButton::Primary);
    // The hand lies still on the mouse, and they type.
    s.run(3_000.0);
    assert!(s.all("#about").is_empty(), "pressed, so it is away");
    for at in [9, 12, 14] {
        crowd.change(&mut s, at, |it, now| (it.mark, it.line, it.moment) = (Mark::Asks, LONG.into(), Some(now)));
        s.types("a");
        s.run(3_000.0);
        assert!(s.all("#about").is_empty(), "nobody moved the pointer: {}", s.says("#about"));
    }
}

/// 8264804839, 2: "Not while the pointer or the keyboard is in the list: it goes when they are away."
#[test]
fn no_row_moves_while_the_keyboard_is_in_the_list() {
    let mut s = Screen::new();
    let mut crowd = Crowd::new(&mut s, 30);
    s.over_nothing();
    let third = rows(&mut s)[2].0;
    let line = s.one(&format!("#side-{third}, #in-{third}"));
    s.window.ui.focus(line);
    s.key(Key::Down, Modifiers::default());
    let before = rows(&mut s);
    let at = s.window.ui.focused().and_then(|it| s.window.ui.attr(it, "id")?.text().map(|it| it.to_string()));
    assert!(at.as_ref().is_some_and(|it| it.ends_with(&before[3].0.to_string())), "{at:?}");
    crowd.change(&mut s, 12, |it, now| (it.mark, it.line, it.moment) = (Mark::Asks, LONG.into(), Some(now)));
    s.run(600.0);
    let now = s.window.ui.focused().and_then(|it| s.window.ui.attr(it, "id")?.text().map(|it| it.to_string()));
    assert_eq!(now, at, "the keyboard stays with its session");
    let order = |all: &[(ThingId, [i32; 4])]| all.iter().map(|it| it.0).collect::<Vec<_>>();
    assert_eq!(order(&rows(&mut s)), order(&before), "the rows go from under the eye of who reads them by key");
}

/// The keys let go when they leave the list, and when nobody pressed one for half a minute: then the rows go to their places.
#[test]
fn the_rows_go_to_their_places_when_the_keyboard_leaves_the_list_or_rests_for_long() {
    for leaves in [true, false] {
        let mut s = Screen::new();
        let mut crowd = Crowd::new(&mut s, 30);
        s.over_nothing();
        let [second, third] = [1, 2].map(|at| rows(&mut s)[at].0);
        let line = s.one(&format!("#side-{second}, #in-{second}"));
        s.window.ui.focus(line);
        s.key(Key::Down, Modifiers::default());
        let asks = crowd.all[12].1.id;
        crowd.change(&mut s, 12, |it, now| (it.mark, it.line, it.moment) = (Mark::Asks, LONG.into(), Some(now)));
        // Somebody reads, and goes on with the next key.
        s.run(20_000.0);
        assert!(rows(&mut s)[0].0 != asks && rows(&mut s)[2].0 == third, "leaves: {leaves}");
        s.key(Key::Down, Modifiers::default());
        s.run(20_000.0);
        assert!(rows(&mut s)[0].0 != asks && rows(&mut s)[2].0 == third, "leaves: {leaves}");
        if leaves {
            s.press(".pane.on .field");
            s.over_nothing();
            s.run(600.0);
        } else {
            s.run(11_000.0);
        }
        assert_eq!(rows(&mut s)[0].0, asks, "leaves: {leaves}");
    }
}
