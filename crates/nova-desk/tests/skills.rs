//! Two projects on different computers. Replies may come in either order.
use nova_desk::{Desk, Out, Show};
use nova_model::*;

fn connect(d: &mut Desk, road: &str, n: usize) -> WorkspaceId {
    d.link(road);
    let host = Host { id: HostId::new(), name: road.into(), system: "test".into(), laptop: false, version: "1".into() };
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
    assert_eq!(
        d.skill_note(project, &native),
        Some("Claude Code finds this skill on its own. This switch applies to the other agents.")
    );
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
    assert_eq!(d.skill_note(project, &locked), Some("Nova could not read this skill. Check the folder and try again."));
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
    assert_eq!(d.skills(b), Some(Err(no.words.as_str())));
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
