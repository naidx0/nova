//! Four sessions, three agents that open pages and terminals, and a person who switches faster than any of that arrives.
//! After every picture a page stands beside its own session and nowhere else, and what an agent does leaves the person and
//! their keyboard where they are. `NOVA_SEED` and `NOVA_ROUNDS` choose the rounds.

use nova_desk::{HERE, View};
use nova_model::{Down, Kind, Profile, Row, Thing, ThingId};
use nova_pages::{Holder, News, PageId};
use stencil_ui::{Key, Modifiers};

use super::{seen, web};
use crate::tests::Screen;

pub struct Luck(pub u64);

impl Luck {
    pub fn to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

fn hears(s: &mut Screen, thing: Thing) {
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(thing)], anew: false }));
}

/// What stands wrong in the picture that was just drawn.
fn wrong(s: &mut Screen) -> Option<String> {
    let desk = &s.window.nova.desk;
    let drawn: Vec<ThingId> = s
        .all("[id^='page-']")
        .into_iter()
        .filter(|it| s.window.ui.matches(*it, ".page-lies"))
        .filter_map(|it| s.window.ui.attr(it, "id")?.text().and_then(|id| id.strip_prefix("page-")?.parse().ok()))
        .collect();
    let panes = desk.tab().map_or(vec![], |tab| tab.panes());
    let there = |view: View| {
        panes.iter().find(|p| p.view == view).filter(|p| !s.all(&format!("#pane-{}", p.id)).is_empty()).map(|p| p.id)
    };
    for page in drawn {
        let of = desk.carrier(page);
        let Some(pane) = there(View::Thing(page)) else {
            return Some(format!("a page of {of:?} is drawn in no pane of the tab in front"));
        };
        if desk.talk_of(pane) != of {
            let origin = desk.thing(page).map(|it| (&it.name, it.from, it.with, it.settled));
            return Some(format!(
                "page {page} {origin:?} of {of:?} stands beside {:?} in {:?}",
                desk.talk_of(pane),
                desk.tab()
            ));
        }
        let talks: Vec<_> = panes
            .iter()
            .filter_map(|p| {
                p.view.thing().filter(|it| there(p.view).is_some() && desk.thing(*it).is_some_and(Thing::is_thread))
            })
            .collect();
        if !talks.is_empty() && of.is_some_and(|of| !talks.contains(&of)) {
            return Some(format!("a page of {of:?} is drawn beside {talks:?} alone"));
        }
    }
    None
}

#[test]
fn a_session_pulled_from_the_list_beside_a_standalone_page() {
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.press("#new-tab");
    s.say("called Talk B\nwait");
    let talk = s.window.nova.here().unwrap();
    s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
    s.press("#new-tab");
    s.press("#new-page");
    s.say("http://localhost/");
    s.run(96.0);
    let page = s.window.nova.desk.front().thing().unwrap();
    super::tests::awake(&mut s, page);
    let pane = s.window.nova.desk.tab().unwrap().at;
    assert_eq!(s.window.nova.desk.carrier(page), None);
    let from = s.middle(s.one(".session:not(.on) .what"));
    let [x, y, w, h] = s.rect(s.one(".pane"));
    s.pulls(from, (x + w * 0.95, y + h / 2.0));
    s.shot("session-beside-page");
    assert_eq!(s.all(".pane").len(), 2);
    assert_eq!(s.all(".page-lies").len(), 1);
    assert_eq!(s.window.nova.desk.front(), View::Thing(talk));
    assert_eq!(s.window.nova.desk.tab().unwrap().pane_of(View::Thing(page)), Some(pane));
    assert_eq!(wrong(&mut s), None);
    assert_eq!(s.window.nova.desk.talk_of(pane), None);
}

fn round(seed: u64) -> Result<usize, String> {
    let mut luck = Luck(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut s = Screen::new();
    s.until("the engine", |s| s.window.nova.desk.nova().is_some());
    s.window.ui.set_viewport([1440.0, 1100.0, 880.0][luck.to(3)], 900.0, 1.0);
    let mut talks = vec![];
    for n in 0..4 {
        s.press("#new-tab");
        s.say(&format!("called Talk {n}\nwait"));
        s.run(48.0);
        let talk = s.window.nova.here().unwrap();
        s.until("its turn", |s| s.window.nova.desk.paper(talk).stops);
        talks.push(talk);
    }
    let (mut said, mut tools) = (vec![], vec![]);
    for n in 0..120u32 {
        let (front, focus) = (s.window.nova.desk.front(), s.window.ui.focused());
        let by = talks[luck.to(3)];
        let agent = luck.to(5) < 2;
        let does = if agent {
            match luck.to(8) {
                0..5 => {
                    let Some(of) = s.window.nova.desk.thing(by).cloned() else { continue };
                    let id = ThingId(uuid::Uuid::from_u128((u128::from(seed) << 32) | (u128::from(n) + 1)));
                    let url = ["http://localhost:5173/".into(), format!("https://{n}.example/")][luck.to(2)].clone();
                    let kind = if luck.to(4) == 0 {
                        Kind::Terminal { shell: None }
                    } else {
                        Kind::Page { url, profile: Profile::Agents }
                    };
                    let behind = luck.to(2) == 0;
                    let new = Thing {
                        from: Some(by),
                        behind,
                        rev: of.rev,
                        ..Thing::new(id, of.workspace, kind, format!("Tool {n}"), crate::nova::now())
                    };
                    hears(&mut s, new);
                    tools.push((id, by, PageId(100 + n)));
                    format!("{by} opens {id}, behind {behind}")
                }
                5 => {
                    let Some((id, by, _)) = (!tools.is_empty()).then(|| tools[luck.to(tools.len())]) else { continue };
                    let Some(at) = web(&mut s.window.nova).open.get(&id).and_then(|it| it.id) else { continue };
                    if front == View::Thing(id) {
                        continue;
                    }
                    let page = PageId(1_000 + n);
                    super::hear(&mut s.window.nova, at, News::Held(Holder::Nobody));
                    super::hear(
                        &mut s.window.nova,
                        at,
                        News::Opened { page, address: format!("https://{n}.example/more"), behind: luck.to(2) == 0 },
                    );
                    let child = seen(&s.window.nova).open.iter().find(|(_, p)| p.id == Some(page)).map(|(id, _)| *id);
                    format!("the page {id} of {by} opens {child:?}")
                }
                // The engine of the system answers whenever it does.
                _ => {
                    let Some((id, by, page)) = (!tools.is_empty()).then(|| tools[luck.to(tools.len())]) else {
                        continue;
                    };
                    let Some(it) = web(&mut s.window.nova).open.get_mut(&id) else { continue };
                    it.id = Some(page);
                    for news in
                        [News::Loaded { ok: true }, News::Title(format!("Came {n}")), News::Held(Holder::Agent(by.0))]
                    {
                        super::hear(&mut s.window.nova, page, news);
                    }
                    format!("the page of {id} is there")
                }
            }
        } else {
            person(&mut s, &mut luck, &talks)
        };
        said.push(does);
        let after = s.window.nova.desk.front();
        let pictures = 1 + luck.to(12);
        for picture in 0..pictures {
            s.frame();
            let why = wrong(&mut s)
                .or_else(|| (s.window.nova.desk.front() != after).then(|| "the front went elsewhere by itself".into()));
            if let Some(why) = why {
                return Err(format!("seed {seed}, step {n}, picture {picture}: {why}\n  {}", said.join("\n  ")));
            }
        }
        if agent
            && (after != front || focus != s.window.ui.focused() && focus.is_some_and(|it| s.window.ui.contains(it)))
        {
            return Err(format!(
                "seed {seed}, step {n}: an agent took the person or their keyboard from {front:?}\n  {}",
                said.join("\n  ")
            ));
        }
        let kept: Vec<_> = seen(&s.window.nova)
            .keyboard
            .into_iter()
            .filter(|it| View::Thing(*it) != s.window.nova.desk.front())
            .collect();
        // It is handed over with the picture after the one that shows the other session.
        if pictures > 1 && !kept.is_empty() {
            return Err(format!(
                "seed {seed}, step {n}: a page that is not in front has the keyboard\n  {}",
                said.join("\n  ")
            ));
        }
    }
    Ok(said.len())
}

fn person(s: &mut Screen, luck: &mut Luck, talks: &[ThingId]) -> String {
    let talk = talks[luck.to(4)];
    let ctrl = |key: Key, shift: bool| {
        (key, Modifiers { primary: key != Key::Tab, secondary: false, shift, ..Modifiers::default() })
    };
    match luck.to(12) {
        0..4 => {
            s.window.nova.act_then_type(|d| d.go(View::Thing(talk)));
            format!("goes to {talk}")
        }
        4..6 => {
            let tabs: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.id).collect();
            let tab = tabs[luck.to(tabs.len())];
            s.window.nova.act_then_type(|d| d.go_tab(tab));
            format!("presses the tab {tab}")
        }
        6 => {
            s.window.nova.act(|d| d.run(nova_desk::Command::LastTab));
            "Ctrl+Tab".into()
        }
        7 => {
            s.window.nova.act(|d| d.settle(talk, true));
            format!("settles {talk}")
        }
        8 => {
            let (key, mods) = ctrl(Key::Char('d'), false);
            s.key(key, mods);
            "splits to the right".into()
        }
        9 => {
            let (key, mods) = ctrl(Key::Char('w'), false);
            s.key(key, mods);
            "closes what is in front".into()
        }
        10 => {
            let pane = s.window.nova.desk.tab().map(|it| it.at);
            if let Some(pane) = pane {
                s.window.nova.act(|d| {
                    d.put_down(nova_desk::Hold::Thing(talk), nova_desk::Onto::Pane(pane, nova_desk::Side::Right))
                });
            }
            format!("puts {talk} beside {pane:?}")
        }
        _ => {
            let behind = s.window.nova.desk.behind(talk);
            behind.first().into_iter().for_each(|it| s.window.nova.act(|d| d.watch(*it)));
            format!("looks at what {talk} has behind")
        }
    }
}

#[test]
fn a_page_of_an_agent_is_drawn_beside_its_own_session_however_fast_one_switches() {
    let (first, rounds) = (number("NOVA_SEED", 1), number("NOVA_ROUNDS", 12));
    let mut red = vec![];
    let mut steps = 0;
    for seed in first..first + rounds {
        match round(seed) {
            Ok(did) => steps += did,
            Err(why) => red.push(why),
        }
    }
    println!("{steps} steps, {} of {rounds} seeds are red", red.len());
    red.sort_by_key(|it| it.lines().count());
    assert!(
        red.is_empty(),
        "{} of {rounds}\n{}",
        red.len(),
        red.iter().take(4).cloned().collect::<Vec<_>>().join("\n\n")
    );
}
