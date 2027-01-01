//! A storm: agents open pages and terminals while the person switches from one session to the next. What an agent opened
//! stands beside its own session and nowhere else, and nothing that an agent does takes the person anywhere.
//!
//! `NOVA_ROUNDS` and `NOVA_SEED` choose the rounds.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;
use nova_model::*;

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

fn tool(kind: &Kind) -> bool {
    matches!(kind, Kind::Page { .. } | Kind::Terminal { .. })
}

/// The same for what is drawn in a window that is too narrow for all of it.
fn narrow(desk: &Desk) -> Option<String> {
    let tab = desk.tab()?;
    [0.2, 0.3, 0.45].into_iter().find_map(|least| {
        let (shown, _) = tab.fitting(|tab| tab.fit_width(|_| least));
        alone(desk, &shown.panes()).map(|why| format!("where each needs {least} of the room {why} in {tab:?}"))
    })
}

/// A tool that is in sight while its own talk is not, and another one is.
fn alone(desk: &Desk, panes: &[Pane]) -> Option<String> {
    let is = |view: View| view.thing().and_then(|it| desk.thing(it)).filter(|_| matches!(view, View::Thing(_)));
    let talks: Vec<_> = panes.iter().filter_map(|p| is(p.view)).filter(|it| it.is_thread()).collect();
    let of = |p: &Pane| is(p.view).filter(|it| tool(&it.kind)).and_then(|it| desk.carrier(it.id));
    let lost = panes.iter().filter_map(of).find(|of| !talks.is_empty() && talks.iter().all(|it| it.id != *of))?;
    Some(format!(
        "a tool of {:?} is drawn beside {:?} alone",
        desk.thing(lost).map(|it| &it.name),
        talks.iter().map(|it| &it.name).collect::<Vec<_>>()
    ))
}

/// Everything that stands beside a talk in the tab in front goes with that talk.
fn wrong(desk: &Desk) -> Option<String> {
    let tab = desk.tab()?;
    if let Some(why) = alone(desk, &tab.panes()).or_else(|| narrow(desk)) {
        return Some(why);
    }
    for pane in tab.panes() {
        let own = [pane.view];
        let all = if tab.tools(pane.id).is_empty() { &own[..] } else { tab.tools(pane.id) };
        let talk = desk.talk_of(pane.id);
        for view in all {
            let of = match view {
                View::Thing(it) if desk.thing(*it).is_some_and(|it| tool(&it.kind)) => desk.carrier(*it),
                View::Plan(it) | View::Changes(it) if !tab.tools(pane.id).is_empty() => Some(*it),
                _ => None,
            };
            if of.is_some() && of != talk {
                let name = |it: Option<ThingId>| it.and_then(|it| desk.thing(it)).map(|it| it.name.clone());
                return Some(format!("{view:?} of {:?} stands beside {:?} in {tab:?}", name(of), name(talk)));
            }
        }
    }
    None
}

fn round(seed: u64) -> Result<usize, String> {
    let mut rng = Rng(seed);
    let mut pc = vec![Engine::new("PC", seed)];
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let talks: Vec<_> = (0..4).map(|n| pc[0].thread(space, &format!("Talk {n}"))).collect();
    talks.iter().for_each(|it| pc[0].change(*it, |t| t.mark = Mark::Working { work: Work::Run }));
    let mut app = App::new(1, seed);
    app.look = false;
    app.settle(&mut pc, &mut rng);
    talks.iter().for_each(|it| app.desk.go(View::Thing(*it)));
    // Half of them only switch, as anybody does. The others arrange their panes as well.
    let arranges = seed.is_multiple_of(2);
    let steps = 60;
    let mut before = vec![];
    for n in 0..steps {
        app.now += 30 + rng.to(270) as Ms;
        let (front, tabs) = (app.desk.front(), app.desk.tabs().len());
        let agent = rng.one_in(2);
        let what = if agent {
            let by = talks[rng.to(3)];
            match rng.to(6) {
                0 => {
                    pc[0].change(by, |t| {
                        t.mark = if t.busy() { Mark::Fresh } else { Mark::Working { work: Work::Run } }
                    });
                    "an agent begins or ends".into()
                }
                _ => {
                    let id = ThingId(pc[0].id());
                    let kind = match rng.to(3) {
                        0 => Kind::Terminal { shell: None },
                        1 => Kind::Page { url: "http://localhost:5173/".into(), profile: Profile::Agents },
                        _ => Kind::Page { url: format!("https://{n}.example/"), profile: Profile::Agents },
                    };
                    let mut it = Thing::new(id, space, kind, format!("Tool {n}"), app.now);
                    (it.from, it.behind) = (Some(by), rng.one_in(2));
                    let says = format!(
                        "{:?} opens {id}, behind {}",
                        pc[0].things().iter().find(|t| t.id == by).unwrap().name,
                        it.behind
                    );
                    pc[0].put(it);
                    says
                }
            }
        } else {
            person(&mut app.desk, &mut rng, &talks, arranges)
        };
        before.push(what);
        // What is on its way comes now or with the steps after.
        app.act(&mut pc);
        let was = app.desk.front();
        for _ in 0..rng.to(9) {
            app.step(&mut pc, 0, &mut rng);
            app.act(&mut pc);
        }
        let say = |why: String, before: &[String]| format!("seed {seed}, step {n}: {why}\n  {}", before.join("\n  "));
        if agent && (app.desk.front() != front || app.desk.tabs().len() != tabs) || app.desk.front() != was {
            return Err(say(format!("an agent took the person from {front:?} to {:?}", app.desk.front()), &before));
        }
        if let Some(why) = wrong(&app.desk) {
            return Err(say(why, &before));
        }
    }
    app.settle(&mut pc, &mut rng);
    for id in app.desk.tabs().iter().map(|it| it.id).collect::<Vec<_>>() {
        app.desk.go_tab(id);
        if let Some(why) = wrong(&app.desk) {
            return Err(format!("seed {seed}, at the end: {why}\n  {}", before.join("\n  ")));
        }
    }
    Ok(steps)
}

fn person(desk: &mut Desk, rng: &mut Rng, talks: &[ThingId], arranges: bool) -> String {
    let tabs: Vec<_> = desk.tabs().iter().map(|t| t.id).collect();
    let talk = talks[rng.to(4)];
    if arranges && rng.one_in(3) {
        let panes = desk.tab().map_or(vec![], |t| t.panes());
        let (pane, onto) = (rng.of(&panes).map(|p| p.id), rng.of(&panes).map(|p| p.id));
        let side = [Side::Left, Side::Right, Side::Up, Side::Down][rng.to(4)];
        return match (rng.to(7), pane, onto) {
            (0, Some(at), _) => {
                desk.focus_pane(at);
                desk.split(side);
                format!("splits {at} {side:?}")
            }
            (1, Some(at), _) => {
                desk.close_pane(at);
                format!("closes the pane {at}")
            }
            (2, _, Some(onto)) => {
                desk.put_down(Hold::Thing(talk), Onto::Pane(onto, side));
                format!("puts {talk} at {onto} {side:?}")
            }
            (3, Some(at), Some(onto)) => {
                desk.put_down(Hold::Pane(at), Onto::Pane(onto, side));
                format!("puts the pane {at} at {onto} {side:?}")
            }
            (4, ..) => {
                let (tab, onto) = (rng.of(&tabs), rng.of(&tabs));
                if let Some((tab, onto)) = tab.zip(onto) {
                    desk.put_down(Hold::Tab(tab), Onto::Tab(onto));
                }
                format!("puts the tab {tab:?} on {onto:?}")
            }
            (5, Some(at), _) => {
                desk.fill(at);
                format!("fills the room with {at}")
            }
            (_, Some(at), _) => {
                desk.turn_side(at);
                format!("hides or shows the side of {at}")
            }
            _ => String::new(),
        };
    }
    match rng.to(12) {
        0..4 => {
            desk.go(View::Thing(talk));
            format!("goes to {talk} at the left")
        }
        4..6 => {
            let tab = rng.of(&tabs);
            tab.into_iter().for_each(|it| desk.go_tab(it));
            format!("presses the tab {tab:?}")
        }
        6 => {
            desk.run([Command::LastTab, Command::LastTabBack][rng.to(2)]);
            "Ctrl+Tab".into()
        }
        7 => {
            desk.settle(talk, true);
            format!("settles {talk}")
        }
        8 => {
            desk.run(Command::Close);
            "Ctrl+W".into()
        }
        9 => {
            desk.run(Command::Reopen);
            "opens the last one again".into()
        }
        10 => {
            let all = desk.behind(talk);
            all.first().into_iter().for_each(|it| desk.watch(*it));
            format!("looks at what {talk} has behind")
        }
        _ => {
            desk.new_tab(Strip::Agent);
            "a new tab".into()
        }
    }
}

#[test]
fn what_an_agent_opens_is_beside_its_own_session_however_fast_one_switches() {
    let (rounds, first) = (number("NOVA_ROUNDS", 200), number("NOVA_SEED", 1));
    let mut steps = 0;
    let mut red = vec![];
    for seed in first..first + rounds {
        match round(seed) {
            Ok(did) => steps += did,
            Err(why) => red.push(why),
        }
    }
    println!("{steps} steps, {} of {rounds} seeds are red", red.len());
    red.sort_by_key(|it| it.lines().count());
    let kinds: Vec<_> = red.iter().take(6).cloned().collect();
    assert!(red.is_empty(), "{} of {rounds}\n{}", red.len(), kinds.join("\n\n"));
}

/// Two sessions at work in one tab, and beside the first a page that its agent opened.
fn two() -> (App, Vec<Engine>, [ThingId; 2], ThingId) {
    let (mut rng, mut pc) = (Rng(7), vec![Engine::new("PC", 7)]);
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let [a, b] = ["Shop", "Taxes"].map(|name| pc[0].thread(space, name));
    let mut app = App::new(1, 7);
    app.settle(&mut pc, &mut rng);
    app.desk.go(View::Thing(a));
    let page = ThingId(pc[0].id());
    let kind = Kind::Page { url: "https://shop.example/".into(), profile: Profile::Agents };
    let mut it = Thing::new(page, space, kind, "The shop".into(), app.now);
    it.from = Some(a);
    pc[0].put(it);
    app.settle(&mut pc, &mut rng);
    (app, pc, [a, b], page)
}

fn pane(desk: &Desk, view: View) -> PaneId {
    desk.tab().unwrap().pane_of(view).unwrap()
}

fn drawn(tab: &Tab) -> Vec<View> {
    tab.panes().iter().map(|it| it.view).collect()
}

#[test]
fn a_session_that_is_put_beside_another_does_not_get_between_it_and_its_page() {
    for side in [Side::Right, Side::Down, Side::Left, Side::Up] {
        let (mut app, _, [a, b], page) = two();
        let at = pane(&app.desk, View::Thing(a));
        app.desk.put_down(Hold::Thing(b), Onto::Pane(at, side));
        assert_eq!(app.desk.talk_of(pane(&app.desk, View::Thing(page))), Some(a), "{side:?}");
        assert_eq!(wrong(&app.desk), None);
    }
    let (mut app, _, [a, _], page) = two();
    app.desk.split(Side::Right);
    assert_eq!(
        drawn(app.desk.tab().unwrap())[..2],
        [View::Thing(a), View::Thing(page)],
        "an empty half does not, either"
    );
}

#[test]
fn a_session_that_is_closed_takes_its_page_along_and_brings_it_back() {
    let (mut app, _, [a, b], page) = two();
    let at = pane(&app.desk, View::Thing(a));
    app.desk.put_down(Hold::Thing(b), Onto::Pane(at, Side::Right));
    app.desk.close_pane(pane(&app.desk, View::Thing(a)));
    assert_eq!(drawn(app.desk.tab().unwrap()), [View::Thing(b)], "it does not stay beside the other one");
    app.desk.go(View::Thing(a));
    assert_eq!(drawn(app.desk.tab().unwrap()), [View::Thing(a), View::Thing(page)]);
}

#[test]
fn where_there_is_no_room_for_all_a_page_is_not_left_beside_another_session() {
    let (mut app, _, [a, b], page) = two();
    let at = pane(&app.desk, View::Thing(a));
    app.desk.put_down(Hold::Thing(b), Onto::Pane(at, Side::Right));
    let two = |desk: &Desk| drawn(&desk.tab().unwrap().fitting(|it| it.panes().len() <= 2).0);
    assert_eq!(app.desk.front(), View::Thing(b));
    assert_eq!(two(&app.desk), [View::Thing(a), View::Thing(b)]);
    app.desk.focus_pane(pane(&app.desk, View::Thing(page)));
    assert_eq!(two(&app.desk), [View::Thing(a), View::Thing(page)]);
}

#[test]
fn a_page_that_fills_the_room_has_its_own_session_at_its_side() {
    let (mut app, _, [a, b], page) = two();
    let at = pane(&app.desk, View::Thing(a));
    app.desk.put_down(Hold::Thing(b), Onto::Pane(at, Side::Left));
    app.desk.fill(pane(&app.desk, View::Thing(page)));
    assert_eq!(drawn(app.desk.tab().unwrap()), [View::Thing(a), View::Thing(page)]);
}

/// Somebody has five beside each other on a large screen and makes the window smaller. At one width the first of them need just
/// all of the room, and nothing is left to share out among the others: that was no number, and the window ended.
#[test]
fn columns_that_find_no_room_left_at_all_go_behind_and_end_nothing() {
    let mut rng = Rng(1);
    let mut pc = vec![Engine::new("PC", 1)];
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let talks: Vec<_> = (0..5).map(|n| pc[0].thread(space, &format!("Talk {n}"))).collect();
    let mut app = App::new(1, 1);
    app.settle(&mut pc, &mut rng);
    app.desk.go(View::Thing(talks[0]));
    for id in &talks[1..] {
        let at = app.desk.tab().unwrap().panes().last().unwrap().id;
        app.desk.put_down(Hold::Thing(*id), Onto::Pane(at, Side::Right));
        app.settle(&mut pc, &mut rng);
    }
    let tab = app.desk.tab().unwrap();
    assert_eq!(tab.panes().len(), 5);
    for room in 300..2_000 {
        let needs = 368.0 / room as f32;
        let (shown, behind) = tab.fitting(|tab| tab.fit_width(|_| needs));
        assert_eq!(shown.panes().len() + behind.len(), 5, "at {room}");
        assert!(shown.panes().len() == 1 || shown.panes().iter().all(|it| it.area.w * 1.001 >= needs), "at {room}");
    }
}
