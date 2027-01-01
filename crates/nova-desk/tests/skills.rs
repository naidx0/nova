//! Two projects on different computers. Replies may come in either order.
use nova_desk::{Desk, Out, Show};
use nova_model::*;

fn connect(d: &mut Desk, road: &str, n: usize) -> WorkspaceId {
    d.link(road);
    let host = Host {
        id: HostId::new(),
        name: road.into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
    d.make_project(n, "Work", None)
}

#[test]
fn an_unreadable_skill_says_why_and_cannot_be_switched() {
    let mut d = Desk::open([], 1_750_000_000_000, [9; 16]);
    let project = connect(&mut d, "one", 0);
    d.ask_skills(project);
    let id = d
        .take()
        .into_iter()
        .find_map(|o| match o {
            Out::Say { up: Up::Get { id, get: Get::Skills(_) }, .. } => Some(id),
            _ => None,
        })
        .expect("a list");
    let locked = Skill {
        id: SkillId::Home("locked".into()),
        name: "locked".into(),
        description: String::new(),
        notice: Some(SkillNotice::Unreadable),
    };
    d.hear("one", Down::Got { id, got: Ok(Got::Skills(vec![locked.clone()])) });
    assert!(!locked.switchable());
    let native = Skill { notice: Some(SkillNotice::Claude), ..locked.clone() };
    assert!(native.switchable());
    assert_eq!(d.skill_note(project, &native), Some("Claude Code always has it"));
    // Somebody who has only another program reads nothing about this one.
    let one = AgentInfo {
        name: "grok".into(),
        label: "Grok Build".into(),
        version: Some("1".into()),
        ..AgentInfo::default()
    };
    d.look_again();
    let asked = d.take().into_iter().find_map(|o| match o {
        Out::Say { up: Up::Get { id, get: Get::Agents }, .. } => Some(id),
        _ => None,
    });
    d.hear("one", Down::Got { id: asked.expect("who is there"), got: Ok(Got::Agents(vec![one])) });
    assert_eq!(d.skill_note(project, &native), None);
    assert_eq!(d.skill_note(project, &locked), Some("Nova cannot read it"));
    assert!(!d.skill_on(project, &locked.id));
    d.switch_skill(project, locked.id, false);
    assert!(!d.take().iter().any(|o| matches!(o, Out::Say { up: Up::Do(_), .. })));
}

#[test]
fn the_skill_list_comes_from_the_projects_computer_and_a_switch_waits_on_disk() {
    let mut d = Desk::open([], 1_750_000_000_000, [7; 16]);
    let a = connect(&mut d, "one", 0);
    let b = connect(&mut d, "two", 1);
    d.take();
    for project in [a, b, a] {
        d.ask_skills(project)
    }
    let gets: Vec<_> = d
        .take()
        .into_iter()
        .filter_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Skills(p) } } => Some((road, id, p)),
            _ => None,
        })
        .collect();
    assert_eq!(gets.len(), 2);
    assert_eq!((&*gets[0].0, gets[0].2), ("one", a));
    assert_eq!((&*gets[1].0, gets[1].2), ("two", b));
    let skill = Skill {
        id: SkillId::Project("notes".into()),
        name: "notes".into(),
        description: "Take notes.".into(),
        notice: None,
    };
    let arrived = Down::Got { id: gets[0].1, got: Ok(Got::Skills(vec![skill.clone()])) };
    d.hear("two", arrived.clone());
    assert!(d.skills(a).is_none());
    let no = No { code: NoCode::Invalid, words: "Update this computer.".into() };
    d.hear("two", Down::Got { id: gets[1].1, got: Err(no.clone()) });
    d.hear("one", arrived);
    assert_eq!(d.skills(a), Some(Ok(std::slice::from_ref(&skill))));
    assert_eq!(d.skills(b), Some(Err("Update two.")));
    d.take();
    d.switch_skill(a, skill.id.clone(), false);
    assert!(!d.skill_on(a, &skill.id), "the switch still says on while the receipt is on its way");
    assert!(d.skill_on(b, &skill.id));
    let outs = d.take();
    assert!(outs.contains(&Out::Show(Show::Control)));
    let wrote = outs.iter().position(|o| matches!(o, Out::Keep { now: true, bytes: Some(_), .. })).expect("kept first");
    let (sent, id) = outs
        .iter()
        .enumerate()
        .find_map(|(i, o)| match o {
            Out::Say { road, up: Up::Do(Do { id, act: Act::SwitchSkill { workspace, skill: s, on: false } }) }
                if road == "one" && *workspace == a && s == &skill.id =>
            {
                Some((i, *id))
            }
            _ => None,
        })
        .expect("the right host gets the change");
    assert!(wrote < sent);
    d.hear("one", Down::Done { id, outcome: Outcome::No(no) });
    assert!(d.skill_on(a, &skill.id), "a refusal puts it back");
    // While only its line is made anew they stay, and nobody calls it away.
    d.hear("one", Down::Bye { words: nova_model::COMING.into() });
    assert_eq!(d.skills(a), Some(Ok(std::slice::from_ref(&skill))));
    d.hear("one", Down::Bye { words: "Away".into() });
    assert!(matches!(d.skills(a), Some(Err(_))));
}

#[test]
fn only_the_current_preview_can_supply_a_choice_and_both_actions_travel_on_disk() {
    let mut d = Desk::open([], 1_750_000_000_000, [9; 16]);
    connect(&mut d, "one", 0);
    let workspace = connect(&mut d, "two", 1);
    let thread = d.new_tab(nova_desk::Strip::Agent);
    d.choose_project(thread, workspace);
    d.start(thread, Kind::Thread { pick: None }, "Keep notes");
    d.take();
    let link = "https://github.com/example/recipes";
    let folder = format!("{link}/tree/main/notes");
    let ask = |desk: &mut Desk, text: &str| {
        desk.ask_skill_links(workspace, text);
        let mut out = desk.take();
        assert!(!out.iter().any(|o| matches!(o, Out::Say { up: Up::Do(_), .. })));
        out.drain(..)
            .find_map(|o| match o {
                Out::Say { road, up: Up::Get { id, get: Get::SkillLinks { workspace: p, link } } }
                    if road == "two" && p == workspace && link == text =>
                {
                    Some(id)
                }
                _ => None,
            })
            .expect("ask the project's computer for a preview")
    };
    let first = ask(&mut d, link);
    let second = ask(&mut d, &folder);
    let offer = SkillLink {
        commit: "1".repeat(40),
        repo: "example/recipes".into(),
        folder: "notes".into(),
        tree: "a".repeat(40),
        name: "notes".into(),
        description: "Keep notes.".into(),
        files: 2,
    };
    let arrived = Down::Got { id: second, got: Ok(Got::SkillLinks(vec![offer.clone()])) };
    d.hear("one", arrived.clone());
    assert!(d.skill_links(workspace, &folder).is_none());
    d.hear("two", arrived);
    d.hear("two", Down::Got { id: first, got: Err(No { code: NoCode::Failed, words: "Earlier reply".into() }) });
    assert_eq!(d.skill_links(workspace, &folder), Some(Ok(std::slice::from_ref(&offer))));
    assert!(d.skill_links(workspace, link).is_none());
    d.take();
    let kept = |desk: &mut Desk, source: SkillSource| {
        let outs = desk.take();
        let saved = outs
            .iter()
            .position(|out| matches!(out, Out::Keep { now: true, bytes: Some(_), .. }))
            .expect("saved before sending");
        let (sent, id) = outs
            .iter()
            .enumerate()
            .find_map(|(i, out)| match out {
                Out::Say { road, up: Up::Do(Do { id, act: Act::AddSkill { workspace: p, source: s } }) }
                    if road == "two" && *p == workspace && *s == source =>
                {
                    Some((i, *id))
                }
                _ => None,
            })
            .expect("send only the chosen skill");
        assert!(saved < sent);
        desk.hear("two", Down::Done { id, outcome: Outcome::Ok });
        assert!(
            desk.take().iter().any(
                |out| matches!(out,Out::Say{road, up:Up::Get{get:Get::Skills(p),..}} if road=="two" && *p==workspace)
            ),
            "refresh the list even when an earlier answer is on its way"
        );
    };
    d.add_skill(workspace, offer.clone());
    kept(&mut d, SkillSource::Link(offer));
    let items = vec![ItemId::new()];
    d.keep_skill(thread, items.clone(), "daily".into(), "Group by day.".into());
    kept(&mut d, SkillSource::Talk { thing: thread, items, name: "daily".into(), description: "Group by day.".into() });
}

#[test]
fn a_changed_project_overtakes_a_skill_list_that_has_not_arrived_yet() {
    let mut d = Desk::open([], 1_750_000_000_000, [3; 16]);
    let id = connect(&mut d, "one", 0);
    let update = |rev| Down::Rows {
        rev,
        anew: false,
        rows: vec![Row::Workspace(Workspace {
            id,
            rev,
            name: "Work".into(),
            folder: None,
            closed: false,
            made: 1,
            skills_off: vec![],
        })],
    };
    let asked = |desk: &mut Desk| {
        desk.take().into_iter().find_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::Skills(_) }, .. } => Some(id),
            _ => None,
        })
    };
    d.hear("one", update(1));
    d.ask_skills(id);
    let first = asked(&mut d).expect("first list");
    d.hear("one", update(2));
    let latest = asked(&mut d).expect("a folder was added before the answer arrived");
    let new = Skill {
        id: SkillId::Project("steps".into()),
        name: "steps".into(),
        description: "A recipe.".into(),
        notice: None,
    };
    d.hear("one", Down::Got { id: latest, got: Ok(Got::Skills(vec![new.clone()])) });
    d.hear("one", Down::Got { id: first, got: Ok(Got::Skills(vec![])) });
    assert_eq!(d.skills(id), Some(Ok(std::slice::from_ref(&new))));
}

/// Nova has just begun, or the computer woke up, and the page is opened before the line to the other one stands. The page asks
/// once, so what it wanted to know has to be asked when the line is there.
#[test]
fn skills_wanted_while_the_line_is_being_made_are_asked_for_once_it_stands() {
    let mut d = Desk::open([], 1_750_000_000_000, [6; 16]);
    let host = Host {
        id: HostId::new(),
        name: "one".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    let welcome =
        || Down::Welcome { protocol: PROTOCOL, host: host.clone(), start: StartId::new(), nova: ThingId::new() };
    d.link("one");
    d.hear("one", welcome());
    let project = d.make_project(0, "Work", None);
    d.hear("one", Down::Bye { words: AWAY.into() });
    d.link("one");
    let asked = |d: &mut Desk| {
        let is = |out: &Out| matches!(out, Out::Say { up: Up::Get { get: Get::Skills(it), .. }, .. } if *it == project);
        d.take().iter().filter(|it| is(it)).count()
    };
    d.ask_skills(project);
    assert_eq!(asked(&mut d), 0, "nobody hears it yet");
    d.hear("one", welcome());
    assert_eq!(asked(&mut d), 1);
}

#[test]
fn one_preview_lets_me_add_several_skills_without_sending_a_pending_choice_twice() {
    let mut d = Desk::open([], 1_750_000_000_000, [5; 16]);
    let project = connect(&mut d, "one", 0);
    let link = "https://github.com/example/recipes";
    d.ask_skill_links(project, link);
    let id = d
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { up: Up::Get { id, get: Get::SkillLinks { .. } }, .. } => Some(id),
            _ => None,
        })
        .expect("preview");
    let choices: Vec<_> = ["notes", "guide"]
        .into_iter()
        .enumerate()
        .map(|(i, folder)| SkillLink {
            repo: "example/recipes".into(),
            folder: folder.into(),
            commit: "1".repeat(40),
            tree: i.to_string().repeat(40),
            name: folder.into(),
            description: "A list.".into(),
            files: 1,
        })
        .collect();
    d.hear("one", Down::Got { id, got: Ok(Got::SkillLinks(choices.clone())) });
    d.take();
    assert!(!d.skill_adding(project, &choices[0]));
    for i in [0, 0, 1] {
        d.add_skill(project, choices[i].clone())
    }
    assert!(choices.iter().all(|s| d.skill_adding(project, s)));
    let sent = |d: &mut Desk| {
        let outs = d.take();
        assert!(outs.contains(&Out::Show(Show::Control)));
        outs.into_iter()
            .filter_map(|out| match out {
                Out::Say { up: Up::Do(Do { id, act: Act::AddSkill { source: SkillSource::Link(s), .. } }), .. } => {
                    Some((id, s.folder))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let both = sent(&mut d);
    assert_eq!(both.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(), ["notes", "guide"]);
    assert_eq!(d.skill_links(project, link), Some(Ok(&*choices)));
    d.hear(
        "one",
        Down::Done { id: both[0].0, outcome: Outcome::No(No { code: NoCode::Failed, words: "Try later.".into() }) },
    );
    assert!(!d.skill_adding(project, &choices[0]));
    assert!(d.skill_adding(project, &choices[1]));
    assert!(d.take().contains(&Out::Show(Show::Control)));
    d.add_skill(project, choices[0].clone());
    d.add_skill(project, choices[1].clone());
    let again = sent(&mut d);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].1, "notes");
    assert_ne!(again[0].0, both[0].0);
    d.hear("one", Down::Done { id: both[1].0, outcome: Outcome::Ok });
    assert!(!d.skill_adding(project, &choices[1]));
    assert!(d.skill_adding(project, &choices[0]));
    assert!(d.take().contains(&Out::Show(Show::Control)));
}

fn listed(d: &mut Desk, road: &str, project: WorkspaceId, skills: &[Skill], ways: &SkillWays) {
    let asked: Vec<_> = d.take().into_iter().collect();
    let mut both = 0;
    for out in asked {
        let Out::Say { road: to, up: Up::Get { id, get } } = out else { continue };
        let got = match get {
            Get::Skills(p) if p == project => Got::Skills(skills.to_vec()),
            Get::SkillWays(p) if p == project => Got::SkillWays(ways.clone()),
            _ => continue,
        };
        assert_eq!(to, road, "only its own computer knows");
        d.hear(road, Down::Got { id, got: Ok(got) });
        both += 1;
    }
    assert_eq!(both, 2, "the list, and which of them can go");
}

fn acted(d: &mut Desk) -> Vec<(String, ActId, Act)> {
    let all = d.take().into_iter().filter_map(|out| match out {
        Out::Say { road, up: Up::Do(it) } => Some((road.to_string(), it.id, it.act)),
        _ => None,
    });
    all.collect()
}

/// It says "gone" only when its computer said so, and what is refused is there again with the reason.
#[test]
fn a_skill_goes_and_comes_back_by_the_engine_of_its_own_computer() {
    use nova_desk::skills::Is;
    let mut d = Desk::open([], 1_750_000_000_000, [4; 16]);
    connect(&mut d, "one", 0);
    let project = connect(&mut d, "two", 1);
    let skill = |id: SkillId| Skill { id, name: "notes".into(), description: "Take notes.".into(), notice: None };
    let (own, cup) = (skill(SkillId::Project("notes".into())), skill(SkillId::Home("plugins/x/cup".into())));
    let goes = vec![
        (own.id.clone(), SkillGoes::Shared),
        (cup.id.clone(), SkillGoes::Stays("Comes with the plugin Figma".into())),
    ];
    let mut ways = SkillWays { goes, ..SkillWays::default() };
    d.take();
    d.ask_skills(project);
    assert_eq!(d.skill_goes(project, &own.id), None, "nobody knows yet");
    listed(&mut d, "two", project, &[own.clone(), cup.clone()], &ways);
    assert_eq!(d.skill_goes(project, &own.id), Some(&SkillGoes::Shared));

    d.remove_skill(project, &cup);
    assert!(acted(&mut d).is_empty(), "one that stays is not even asked for");
    d.remove_skill(project, &own);
    d.remove_skill(project, &own);
    let all = acted(&mut d);
    let [(road, act, Act::RemoveSkill { id, workspace, skill, is: None })] = &all[..] else {
        panic!("not once: {all:?}")
    };
    assert_eq!((&**road, *workspace, skill), ("two", project, &own.id));
    let is = |d: &Desk| d.skills_went().iter().map(|it| (it.id, it.is)).collect::<Vec<_>>();
    assert_eq!(is(&d), [(*id, Is::Going)]);
    let no = No { code: NoCode::Failed, words: "A file of it is open.".into() };
    d.hear("two", Down::Done { id: *act, outcome: Outcome::No(no.clone()) });
    assert!(is(&d).is_empty());
    let outs = d.take();
    assert!(outs.iter().any(|it| matches!(it, Out::Show(Show::Note(words)) if *words == no.words)), "{outs:?}");

    d.remove_skill(project, &own);
    let all = acted(&mut d);
    let [(_, act, Act::RemoveSkill { id, .. })] = &all[..] else { panic!("{all:?}") };
    d.hear("two", Down::Done { id: *act, outcome: Outcome::Ok });
    assert_eq!(is(&d), [(*id, Is::Gone)]);
    ways.goes.remove(0);
    ways.gone.push(SkillGone { id: *id, skill: own.id.clone(), name: "notes".into(), until: 9 });
    listed(&mut d, "two", project, std::slice::from_ref(&cup), &ways);
    assert_eq!(d.skills_gone(project), &ways.gone[..]);

    let gone = ways.gone.remove(0);
    d.bring_skill(project, gone.id);
    d.bring_skill(project, gone.id);
    let all = acted(&mut d);
    let [(road, act, Act::BringSkill { id: back, workspace })] = &all[..] else { panic!("not once: {all:?}") };
    assert_eq!((&**road, back, *workspace), ("two", id, project));
    assert_eq!(is(&d), [(*id, Is::Coming)]);
    d.hear("two", Down::Done { id: *act, outcome: Outcome::No(no) });
    assert_eq!(is(&d), [(*id, Is::Gone)], "it can be asked for again");
    d.take();
    d.bring_skill(project, gone.id);
    let act = acted(&mut d).remove(0).1;
    d.hear("two", Down::Done { id: act, outcome: Outcome::Ok });
    assert_eq!(is(&d), [(*id, Is::Coming)], "until the list has it");
    listed(&mut d, "two", project, &[own.clone(), cup], &ways);
    assert!(is(&d).is_empty() && d.skills_gone(project).is_empty());
    assert!(d.skills(project).unwrap().unwrap().contains(&own));
}

#[test]
fn an_older_computer_shows_its_skills_and_offers_nothing_that_it_cannot_do() {
    let mut d = Desk::open([], 1_750_000_000_000, [6; 16]);
    let project = connect(&mut d, "one", 0);
    let skill = Skill {
        id: SkillId::Home("notes".into()),
        name: "notes".into(),
        description: "Take notes.".into(),
        notice: None,
    };
    d.take();
    d.ask_skills(project);
    let no = No { code: NoCode::Invalid, words: "Update Nova on that computer.".into() };
    for out in d.take() {
        let Out::Say { up: Up::Get { id, get }, .. } = out else { continue };
        let got = if let Get::Skills(_) = get { Ok(Got::Skills(vec![skill.clone()])) } else { Err(no.clone()) };
        d.hear("one", Down::Got { id, got });
    }
    assert_eq!(d.skills(project), Some(Ok(std::slice::from_ref(&skill))));
    assert!(d.skill_goes(project, &skill.id).is_none() && d.skills_gone(project).is_empty());
    assert!(!d.take().iter().any(|it| matches!(it, Out::Show(Show::Note(_)))), "and nobody is told of it");
    d.remove_skill(project, &skill);
    assert!(acted(&mut d).is_empty());
}

/// Each computer counts for itself. What an older one does not say is unknown, and never "not used".
#[test]
fn what_was_used_and_when_is_said_by_the_computer_that_counted_it() {
    let mut d = Desk::open([], 1_750_000_000_000, [6; 16]);
    let (_, project) = (connect(&mut d, "one", 0), connect(&mut d, "two", 1));
    let own = SkillId::Project("notes".into());
    let skill = Skill { id: own.clone(), name: "notes".into(), description: "Take notes.".into(), notice: None };
    let uses = TimesUsed { times: 3, last: 7, agent: "codex".into() };
    let facts = SkillFacts { files: 2, uses: Some(uses.clone()), ..SkillFacts::default() };
    let ways = SkillWays { facts: vec![(own.clone(), facts.clone())], counts: Some(5), ..SkillWays::default() };
    d.take();
    d.ask_skills(project);
    assert_eq!((d.skill_facts(project, &own), d.skill_counts(project)), (None, None));
    listed(&mut d, "two", project, std::slice::from_ref(&skill), &ways);
    assert_eq!((d.skill_facts(project, &own), d.skill_counts(project)), (Some(&facts), Some(5)));

    let server = |road: &str, d: &mut Desk| {
        let id = nova_model::ServerId::new();
        let words = serde_json::json!({"id": id, "rev": 1, "name": "shop", "made": 1, "reach": {"address": "https://shop.test"},
            "on": true, "works": "yes"});
        let row = Row::Server(serde_json::from_value(words).expect("a service"));
        d.hear(road, Down::Rows { rev: 1, rows: vec![row], anew: false });
        id
    };
    let (here, there) = (server("one", &mut d), server("two", &mut d));
    let asked = |d: &mut Desk| {
        let all = d.take().into_iter().filter_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Server(nova_model::servers::AskServer::Uses) } } => {
                Some((road.to_string(), id))
            }
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    d.take();
    d.ask_server_uses();
    d.ask_server_uses();
    let all = asked(&mut d);
    assert_eq!(all.iter().map(|it| &*it.0).collect::<Vec<_>>(), ["one", "two"], "each once");
    assert_eq!((d.server_uses(there), d.server_counts(there)), (None, None), "nobody said so yet");
    let old = No { code: NoCode::Invalid, words: "Update Nova there first".into() };
    d.hear("one", Down::Got { id: all[0].1, got: Err(old) });
    let said = ServerUses { since: 5, uses: vec![(there, uses.clone())] };
    d.hear("two", Down::Got { id: all[1].1, got: Ok(Got::ServerUses(said)) });
    assert_eq!((d.server_uses(here), d.server_counts(here)), (None, None));
    assert_eq!((d.server_uses(there), d.server_counts(there)), (Some(&uses), Some(5)));
    let outs = d.take();
    assert!(outs.contains(&Out::Show(Show::Control)));
    assert!(!outs.iter().any(|it| matches!(it, Out::Show(Show::Note(_)))), "an older computer is no news");
    d.ask_server_uses();
    assert_eq!(asked(&mut d).len(), 2, "with each look anew");
}
