//! Random news, breaks, restarts, old copies and presses, and then: the desk that lived through all of it says the same
//! as one that has just been opened, and no word the person sent is gone.
//!
//! `cargo test --release -p nova-desk --test storm -- --nocapture`. `NOVA_ROUNDS` and `NOVA_SEED` choose the rounds,
//! `NOVA_TRACE=1` prints everything that is said.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_desk::*;
use nova_model::{
    Row as Fact,
    plans::{DoPlan, Set},
    *,
};
use std::{collections::BTreeSet, time::Instant};
use world::*;

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

#[test]
fn after_any_storm_the_desk_equals_a_fresh_one() {
    let (rounds, first) =
        (number("NOVA_ROUNDS", if cfg!(debug_assertions) { 1_000 } else { 10_000 }), number("NOVA_SEED", 1));
    let begun = Instant::now();
    let threads = 4;
    std::thread::scope(|scope| {
        let work: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    let mut sum = [0; 5];
                    for seed in (first..first + rounds).filter(|s| s % threads == t) {
                        match std::panic::catch_unwind(|| round(seed)) {
                            Ok(did) => sum.iter_mut().zip(did).for_each(|(s, d)| *s += d),
                            Err(e) => {
                                println!("seed {seed}: NOVA_ROUNDS=1 NOVA_SEED={seed}");
                                std::panic::resume_unwind(e);
                            }
                        }
                    }
                    sum
                })
            })
            .collect();
        let sums: Vec<_> = work.into_iter().map(|w| w.join().unwrap()).collect();
        let [steps, sent, deaths, breaks, holes] = [0, 1, 2, 3, 4].map(|i| sums.iter().map(|s| s[i]).sum::<usize>());
        println!(
            "seeds {first} to {}: {steps} steps, {sent} messages, {deaths} windows killed, {breaks} breaks, {holes} holes, {:.1} s",
            first + rounds - 1,
            begun.elapsed().as_secs_f64()
        );
    });
}

fn round(seed: u64) -> [usize; 5] {
    let mut rng = Rng(seed);
    let count = 1 + rng.to(3);
    let mut computers: Vec<_> = (0..count).map(|at| Engine::new(&format!("PC {at}"), seed * 8 + at as u64)).collect();
    // Every third round nothing is deleted and no old copy comes back. Then every message has to arrive. Half of these
    // begin with nothing at all.
    let keeps = seed.is_multiple_of(3);
    let empty = keeps && rng.one_in(2);
    for c in &mut computers {
        (c.part, c.page, c.keeps) = (1 + rng.to(6), 1 + rng.to(12), keeps);
        if seed.is_multiple_of(2) {
            c.make_nova();
        }
        (0..rng.to(if empty { 1 } else { 40 })).for_each(|_| chance(c, &mut rng));
    }
    let mut app = App::new(count, seed);
    app.look = seed.is_multiple_of(4);
    let mut sent: Vec<String> = vec![];
    let (mut deaths, mut breaks, mut drafts) = (0, 0, 0);
    // Someone types before anything is known.
    for _ in 0..if empty { 1 + rng.to(3) } else { 0 } {
        let new = app.desk.new_tab(Strip::Agent);
        let text = format!("message {}.", sent.len());
        app.desk.typed(new, &text);
        app.desk.send(new, None);
        sent.push(text);
    }
    let steps = 40 + rng.to(120);
    for _ in 0..steps {
        app.now += rng.to(3_000) as Ms;
        let at = rng.to(count);
        let front = app.desk.front().thing();
        let what = rng.to(100);
        match what {
            0..45 => drop(app.step(&mut computers, at, &mut rng)),
            45..70 if !empty || rng.one_in(9) => chance(&mut computers[at], &mut rng),
            70..73 => {
                breaks += 1;
                app.cut(&mut computers, at);
            }
            73 => computers[at].restart(),
            74 => computers[at].back_up(),
            75 if !keeps => computers[at].go_back(),
            76 if !keeps && rng.one_in(3) => computers[at].begin_new(),
            77 | 78 if what == 77 || empty => {
                deaths += 1;
                app.act(&mut computers);
                app.die();
            }
            78 => app.close_and_open(&mut computers),
            79 => app.link_anew(&mut computers, at),
            80..82 => app.flush(),
            82..94 => person(&mut app, &mut rng, &mut sent, &mut drafts, keeps),
            _ => app.settle(&mut computers, &mut rng),
        }
        app.act(&mut computers);
        // Only the person goes somewhere else. What is in front of them stays there as long as it exists.
        if let Some(thing) = front.filter(|_| !(77..79).contains(&what) && !(82..94).contains(&what))
            && app.desk.front().thing() != front
        {
            let there = computers.iter().flat_map(Engine::things).any(|t| t.id == thing);
            assert!(!there, "the person was taken away from {thing}");
        }
    }
    let holes = computers.iter().map(|it| it.holes).sum();
    end(app, computers, &sent, &mut rng, seed, keeps);
    [steps, sent.len(), deaths, breaks, holes]
}

/// The person does something.
fn person(app: &mut App, rng: &mut Rng, sent: &mut Vec<String>, drafts: &mut usize, keeps: bool) {
    let desk = &mut app.desk;
    let tabs: Vec<_> = desk.tabs().iter().map(|t| t.id).collect();
    if let Some(tab) = rng.of(&tabs).filter(|_| rng.one_in(6)) {
        desk.go_tab(tab);
    }
    let settled = rng.of(desk.settled()).filter(|_| rng.one_in(5));
    let thread = settled.or(rng.of(desk.threads())).filter(|_| !rng.one_in(3)).or(desk.front().thing());
    let thread = thread.filter(|t| desk.thing(*t).is_some());
    let front = desk.front().thing();
    if rng.one_in(10) {
        desk.hold(rng.one_in(2));
    }
    if rng.one_in(6) {
        elsewhere(desk, rng, thread);
    }
    if rng.one_in(3) {
        arrange(desk, rng, &tabs, thread);
    }
    match (rng.to(17), thread, front) {
        (0..3, Some(t), _) => desk.go(View::Thing(t)),
        (3..5, Some(t), _) => desk.visit(View::Thing(t)),
        (5..9, _, Some(t)) => {
            let is_page = |desk: &Desk| matches!(desk.thing(t).map(|t| &t.kind), Some(Kind::Page { .. }));
            // Nobody can say anything to a page.
            if is_page(desk) {
                return desk.went(t, "https://example.test/next", "Next");
            }
            let text = format!("message {}{}.", sent.len(), if rng.one_in(8) { " refuse" } else { "" });
            desk.typed(t, &text);
            desk.send(t, None);
            // On an empty page without any computer nothing can be sent, and the words stay in the box.
            // Among the pages they are looked for and are no message.
            if desk.paper(t).text.is_empty() && !is_page(desk) {
                sent.push(text);
            }
        }
        (9, ..) => drop(desk.new_tab(if rng.one_in(2) { Strip::Agent } else { Strip::Browser })),
        (10, _, Some(t)) => {
            *drafts += 1;
            desk.typed(t, &format!("draft {drafts}"));
        }
        (11, _, Some(t)) => {
            let folds = |at: &usize| desk.row(t, *at).filter(|r| r.id.part == Part::Fold).map(|r| r.id);
            if let Some(fold) = (0..desk.rows(t)).filter_map(|at| folds(&at)).next() {
                desk.unfold(t, fold);
            }
        }
        (12, _, Some(t)) => {
            desk.scrolled_up(t);
            // Not by the dice: the storms stay those that they were.
            desk.reads_above(t, sent.len().is_multiple_of(2));
        }
        (16, _, Some(t)) => {
            if let Some(from) = desk.stands_from(t, rng.to(desk.rows(t).max(1))) {
                desk.stand(t, from);
            }
        }
        (13, Some(t), _) => desk.rename(t, "By me"),
        (14, Some(t), _) if !keeps && rng.one_in(3) => desk.delete(t),
        (14, Some(t), _) => desk.settle(t, true),
        (15, ..) => {
            let all = [Command::Close, Command::Reopen, Command::LastTab, Command::LastTabBack, Command::Nova];
            desk.run(all[rng.to(5)]);
        }
        _ => {}
    }
}

/// The person looks for something, or is in the command centre.
fn elsewhere(desk: &mut Desk, rng: &mut Rng, thread: Option<ThingId>) {
    let asks = desk.needs().iter().find_map(|n| if let Need::Asks(t) = n { Some(*t) } else { None });
    let memory = rng.of(&desk.memories().iter().map(|m| m.id).collect::<Vec<_>>());
    match (rng.to(10), thread) {
        (0..2, _) => {
            if let Some((thing, ask)) = asks.and_then(|t| Some((t, desk.questions(t).first()?.id))) {
                desk.answer(thing, ask, [Answer::Allow, Answer::Deny][rng.to(2)].clone());
            }
        }
        (2, _) => desk.find(["", "m", "mess", "message 1", "so"][rng.to(5)]),
        (3, _) => {
            let hit = desk.hits().nth(rng.to(3)).map(|h| (h.thing, h.item));
            hit.into_iter().for_each(|(thing, item)| desk.go_to(thing, item));
        }
        (4, _) if !desk.computers().is_empty() => drop(desk.remember(0, "By me", None)),
        (5, _) => memory
            .into_iter()
            .for_each(|id| if rng.one_in(2) { desk.reword(id, "New") } else { desk.forget_memory(id) }),
        (6, Some(t)) => {
            desk.follow(t, ["https://one.example", "https://two.example", "nova:000001"][rng.to(3)]);
        }
        (7..10, Some(t)) => plans(desk, rng, t),
        _ => {}
    }
}

/// The person writes a plan and starts it.
fn plans(desk: &mut Desk, rng: &mut Rng, thing: ThingId) {
    let steps = desk.plan(thing).map_or(vec![], |it| it.steps.iter().map(|s| (s.id, s.words.clone())).collect());
    let (one, other) = (rng.of(&steps), rng.of(&steps).map(|(id, _)| id));
    let Some((step, was)) = one.filter(|_| !rng.one_in(3)) else {
        desk.new_step(thing, other, "One more");
        return;
    };
    let set = match rng.to(5) {
        0 => Set::Words { words: format!("{was} and"), was },
        1 => Set::After(other),
        2 => Set::Needs(other.map(|other| vec![other])),
        3 => Set::Gone,
        _ => return desk.start_plan(thing),
    };
    desk.do_plan(DoPlan::Step { thing, step, set });
}

/// The person moves tabs and panes about.
fn arrange(desk: &mut Desk, rng: &mut Rng, tabs: &[TabId], thing: Option<ThingId>) {
    let side = [Side::Left, Side::Right, Side::Up, Side::Down][rng.to(4)];
    let (panes, dividers) = desk.tab().map_or((vec![], vec![]), |t| (t.panes(), t.dividers()));
    let (pane, other, tab) = (rng.of(&panes).map(|p| p.id), rng.of(&panes).map(|p| p.id), rng.of(tabs));
    let held = [thing.map(Hold::Thing), tab.map(Hold::Tab), pane.map(Hold::Pane)][rng.to(3)];
    let onto = [Some(Onto::Strip(rng.of(tabs))), rng.of(tabs).map(Onto::Tab), other.map(|p| Onto::Pane(p, side))];
    let tooled = desk.tab().map_or(vec![], |t| t.tooled_panes());
    let tool = rng.of(&tooled).map(|p| (p, desk.tab().map_or(vec![], |t| t.tools(p).to_vec())));
    if let Some((pane, all)) = tool.filter(|_| rng.one_in(3)) {
        match (rng.to(4), rng.of(&all)) {
            (0..2, _) => desk.open_tool(pane, [Opens::Changes, Opens::Page, Opens::Terminal][rng.to(3)]),
            (2, Some(view)) => desk.choose_tool(view),
            (3, Some(view)) => desk.shut_tool(view),
            _ => {}
        }
        return;
    }
    match (rng.to(12), pane, held.zip(onto[rng.to(3)])) {
        (0..2, ..) => drop(desk.split(side)),
        (2, Some(pane), _) => desk.close_pane(pane),
        (3, Some(pane), _) => desk.fill(pane),
        (4, Some(pane), _) => desk.focus_pane(pane),
        (5, ..) => desk.run(Command::Pane(side)),
        (6..10, _, Some((held, onto))) => desk.put_down(held, onto),
        (10, ..) => rng.of(&dividers).into_iter().for_each(|d| desk.share(d.id, rng.to(100) as f32 / 100.0)),
        (11, ..) => thing.into_iter().for_each(|t| desk.go([View::Plan(t), View::Changes(t)][rng.to(2)])),
        _ => {}
    }
}

/// What a thread shows, without what only this window knows: opened sentences and messages that wait here.
fn shown(app: &mut App, computers: &mut [Engine], rng: &mut Rng, thing: ThingId) -> Vec<String> {
    app.desk.go(View::Thing(thing));
    app.settle(computers, rng);
    while app.desk.around(thing).older {
        app.desk.scrolled_up(thing);
        app.settle(computers, rng);
    }
    // A step that came just now stands for a second, and who comes later has missed that.
    app.now += 1_000;
    app.settle(computers, rng);
    app.desk.stand(thing, u64::MAX);
    let opened = |d: &Desk, at| d.row(thing, at).filter(|r| matches!(r.is, Is::Fold { open: true, .. })).map(|r| r.id);
    while let Some(fold) = (0..app.desk.rows(thing)).find_map(|at| opened(&app.desk, at)) {
        app.desk.unfold(thing, fold);
    }
    app.act(computers);
    let theirs: BTreeSet<_> = computers.iter().flat_map(|c| c.file.items.values().flatten()).map(|i| i.id).collect();
    let rows = (0..app.desk.rows(thing)).map(|at| app.desk.row(thing, at).unwrap());
    rows.filter(|r| theirs.contains(&r.id.item)).map(|r| format!("{:?} {:?}", r.id, r.is)).collect()
}

fn end(mut app: App, mut computers: Vec<Engine>, sent: &[String], rng: &mut Rng, seed: u64, keeps: bool) {
    app.desk.hold(false);
    app.settle(&mut computers, rng);
    app.desk.focus(false);
    // A last piece for everything that still streams: what was lost on the way shows now.
    for c in &mut computers {
        c.calm = true;
        for thing in c.things().iter().map(|t| t.id) {
            (1..=c.file.items.get(&thing).map_or(0, Vec::len) as u64).for_each(|n| c.grow(thing, n, "end"));
        }
    }
    app.settle(&mut computers, rng);

    // Every message stands in a thread, once, or waits here with its words. What a host took and forgot, it forgot.
    app.flush();
    let slips = app.disk.iter().filter(|(name, _)| name.starts_with("slip-"));
    let slips: String = slips.map(|(_, bytes)| String::from_utf8_lossy(bytes)).collect();
    for text in sent {
        let is = |i: &&Item| matches!(&i.body, Body::Said(s) if s.text == *text);
        let there = computers.iter().flat_map(|c| c.file.items.values().flatten()).filter(is).count();
        let taken = app.said.get(text).is_some_and(|item| computers.iter().any(|c| c.taken.contains(item)));
        assert!(there <= 1, "{text} is there {there} times");
        assert!(taken || slips.contains(text.as_str()), "{text} is lost");
        assert!(!keeps || there == 1 || text.contains("refuse"), "{text} never arrived");
    }

    // What is typed goes out once a second.
    app.now += 2_000;
    app.settle(&mut computers, rng);
    let mut fresh = App::new(computers.len(), seed + (1 << 40));
    fresh.desk.focus(false);
    fresh.now = app.now;
    fresh.settle(&mut computers, rng);
    // A computer that was replaced stays as it was seen last. A fresh desk never met it.
    let spaces: BTreeSet<_> = computers.iter().flat_map(Engine::spaces).collect();
    let things: BTreeSet<_> = computers.iter().flat_map(Engine::things).map(|t| t.id).collect();
    let left = |d: &Desk| {
        let mine = d.projects().into_iter().filter(|s| spaces.contains(&s.id));
        mine.map(|s| (s.id, s.name.to_owned(), s.away)).collect::<Vec<_>>()
    };
    assert_eq!(left(&app.desk), left(&fresh.desk), "the projects");
    assert_eq!(app.desk.running(), fresh.desk.running(), "what runs");
    let needs = |d: &Desk| {
        let theirs = |n: &&Need| match n {
            Need::Decision(id) => computers.iter().any(|c| c.file.rows.contains_key(&id.0)),
            Need::Asks(id) | Need::Waits(id) => things.contains(id),
            Need::Errand(id) => computers.iter().any(|c| c.file.rows.contains_key(&id.0)),
            Need::Typed(_) => false,
        };
        d.needs().iter().filter(theirs).copied().collect::<Vec<_>>()
    };
    assert_eq!(needs(&app.desk), needs(&fresh.desk), "what needs the person");
    let asked = |d: &Desk| {
        let one = |n: &Need| if let Need::Asks(t) = n { Some(format!("{t} {:?}", d.questions(*t))) } else { None };
        needs(d).iter().filter_map(one).collect::<Vec<_>>()
    };
    assert_eq!(asked(&app.desk), asked(&fresh.desk), "what is asked");
    let noted = |d: &Desk| {
        let has = |c: &Engine, id: MemoryId| matches!(c.file.rows.get(&id.0), Some((_, Fact::Memory(_))));
        let theirs = |id: MemoryId| computers.iter().any(|c| has(c, id));
        let all = d.memories().into_iter().filter(|m| theirs(m.id));
        let mut all: Vec<_> = all.map(|m| (m.folder.clone(), m.id, m.text.clone())).collect();
        all.sort();
        all
    };
    assert_eq!(noted(&app.desk), noted(&fresh.desk), "what is remembered");
    for it in &computers {
        assert_eq!(it.knows(), computers[0].knows(), "what is known about the person is one on all their computers");
    }
    for words in ["message", "so"] {
        let mut found = vec![];
        for app in [&mut app, &mut fresh] {
            app.desk.find(words);
            app.settle(&mut computers, rng);
            assert!(!app.desk.searching());
            let theirs = app.desk.hits().filter(|h| !h.away);
            let mut all: Vec<_> = theirs.map(|h| (h.thing, h.around.to_owned(), h.item)).collect();
            all.sort();
            found.push(all);
        }
        assert_eq!(found[0], found[1], "what is found for {words}");
    }
    // With every tab closed, both have the same lists.
    for app in [&mut app, &mut fresh] {
        app.desk.tabs().iter().map(|t| t.id).collect::<Vec<_>>().into_iter().for_each(|id| app.desk.close_tab(id));
        // Nova's own place is no tab and stays. In front of it its draft is not told.
        app.desk.go(View::Control);
        app.settle(&mut computers, rng);
    }
    let list = |all: &[ThingId]| all.iter().copied().filter(|t| things.contains(t)).collect::<Vec<_>>();
    assert_eq!(list(app.desk.threads()), list(fresh.desk.threads()), "the sessions and their order");
    assert_eq!(list(app.desk.settled()), list(fresh.desk.settled()), "what is settled");
    // A page or a terminal of a session is found there, unless it needs the person.
    let carried = |id: &&ThingId| {
        let is = |t: &Thing| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. }) && t.mark != Mark::Asks;
        let of = fresh.desk.thing(**id).filter(|t| is(t)).and_then(|t| t.with.or(t.from));
        of.is_some_and(|of| fresh.desk.thing(of).is_some())
    };
    // A settled helper stays under its parent even while the parent is active.
    // An unsettled one can also rest with an ancestor unless given a place of its own.
    let settled = |t: &Thing| t.settled && t.mark != Mark::Asks;
    let listed = fresh.desk.threads().iter().chain(fresh.desk.settled());
    let with_it = |id: &&ThingId| {
        let of = |id: &ThingId| fresh.desk.thing(*id).filter(|t| t.is_thread());
        let Some(it) = of(id).filter(|t| t.mark != Mark::Asks) else { return false };
        let above = std::iter::successors(it.from, |id| of(id)?.from).take(things.len());
        let rests =
            it.settled || !it.pinned && it.group.is_none() && above.clone().any(|id| of(&id).is_some_and(settled));
        if !rests {
            return false;
        }
        // The helpers list must lead all the way back to a visible session.
        let mut child = it.id;
        for parent in above {
            if computers.iter().any(|c| c.me.id.0 == parent.0)
                || !fresh.desk.helpers_of(parent).iter().any(|h| h.thing == Some(child))
                || of(&parent).is_none()
            {
                return false;
            }
            if listed.clone().any(|id| *id == parent) {
                return true;
            }
            child = parent;
        }
        false
    };
    let mut accounted: Vec<_> = listed.clone().copied().collect();
    accounted.extend(things.iter().filter(carried).copied());
    accounted.extend(things.iter().filter(with_it).copied());
    // A page or a terminal of its own that was closed is no session. It stands in no list.
    let closed = |id: &&ThingId| {
        let its = fresh.desk.thing(**id).is_some_and(|t| !t.is_thread() && settled(t));
        its && !carried(id) && !listed.clone().any(|it| it == *id)
    };
    accounted.extend(things.iter().filter(closed).copied());
    accounted.sort_unstable();
    let mut expected: Vec<_> = things.iter().copied().collect();
    expected.sort_unstable();
    assert_eq!(accounted, expected, "every session stands somewhere exactly once");
    let novas = computers.iter().map(|c| ThingId(c.me.id.0)).filter(|_| seed.is_multiple_of(2));
    let all: Vec<_> = things.into_iter().chain(novas).collect();
    // Before any of them is opened: that brings back what stood beside it, and in front no draft is told.
    for thing in &all {
        // One of them has met more computers, perhaps, and then says which one it is on.
        let entry = |d: &'_ Desk| d.entry(*thing).map(|e| format!("{:?}", Entry { computer: None, ..e }));
        assert_eq!(entry(&app.desk), entry(&fresh.desk), "how a session looks in the list");
    }
    for thing in all {
        assert_eq!(app.desk.plan(thing), fresh.desk.plan(thing), "its plan");
        let mine = shown(&mut app, &mut computers, rng, thing);
        let theirs = shown(&mut fresh, &mut computers, rng, thing);
        // What never left a window is known to nobody else.
        let known: BTreeSet<_> = computers.iter().flat_map(|c| c.file.items.values().flatten()).map(|i| i.id).collect();
        let waits = |d: &Desk| {
            let all = d.said_waiting(thing).into_iter().filter(|it| known.contains(&it.item));
            all.map(|it| (it.item, it.text.to_owned())).collect::<Vec<_>>()
        };
        assert_eq!(waits(&app.desk), waits(&fresh.desk), "what waits at the box");
        assert_eq!(mine, theirs, "what stands in a session");
    }
}
