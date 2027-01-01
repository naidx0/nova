//! What an engine knows of each skill: since when it is here, what is in it, and when which agent used it last.
#![allow(clippy::unwrap_used)]
use crate::desk;

use desk::{
    Engine, LONG_ENOUGH, Window,
    puppet::{Here, Puppet, pick_of},
};
use nova_agents::Event;
use nova_model::*;
use std::{fs, path::Path, path::PathBuf, time::Duration};

const WORDS: &str = "---\nname: notes\ndescription: Take short notes.\n---\nWrite them down.\n";

fn skill(base: &Path, key: &str, words: &str) -> PathBuf {
    let folder = base.join(".agents/skills").join(key);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), words).unwrap();
    folder.join("SKILL.md")
}

async fn ways(w: &mut Window, project: WorkspaceId) -> SkillWays {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 44, get: Get::SkillWays(project) });
    w.until("what is known of the skills", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::SkillWays(ways) = w.got.pop().unwrap() else { panic!("not the ways of the skills") };
    ways
}

async fn facts(w: &mut Window, project: WorkspaceId, id: SkillId) -> SkillFacts {
    let facts = ways(w, project).await.facts;
    facts.into_iter().find(|it| it.0 == id).unwrap_or_else(|| panic!("nothing of {id:?}")).1
}

fn home(key: &str) -> SkillId {
    SkillId::Home(key.into())
}

async fn says(w: &mut Window, thread: ThingId, n: usize, words: &str) {
    w.say(thread, words).await;
    w.ended(thread, n).await;
}

#[tokio::test]
async fn what_is_in_a_skill_and_since_when_it_is_here() {
    let data = tempfile::tempdir().unwrap();
    let before = nova_store::now();
    let file = skill(data.path(), "notes", WORDS);
    let folder = file.parent().unwrap();
    fs::create_dir_all(folder.join("scripts/deep")).unwrap();
    fs::write(folder.join("scripts/deep/count.py"), "print(1)").unwrap();
    fs::write(folder.join("form.txt"), "A form").unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let is = facts(&mut w, project, home("notes")).await;
    // Not every disk says when something was made.
    if folder.metadata().unwrap().created().is_ok() {
        let here = is.here.expect("since when");
        assert!((before - 2000..=nova_store::now() + 2000).contains(&here), "{here} and not {before}");
    }
    assert_eq!((is.files, is.more), (3, false));
    assert_eq!(is.has, ["form.txt", "scripts/"]);
    assert_eq!((is.adds, is.reads), (4, 3), "its name and what it is for, and what is under that");
    assert_eq!(is.uses, None);
    let counts = ways(&mut w, project).await.counts.expect("since when it is counted");
    assert!((before..=nova_store::now()).contains(&counts));
}

#[cfg(unix)]
#[tokio::test]
async fn what_a_link_in_a_skill_leads_to_is_not_looked_through() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS);
    std::os::unix::fs::symlink("/", file.with_file_name("all")).unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let is = facts(&mut w, project, home("notes")).await;
    assert_eq!((is.files, is.more, &is.has[..]), (2, false, &["all".to_owned()][..]));
}

/// However an agent takes a skill, it counts once for each turn, and says who did it.
#[tokio::test]
async fn a_skill_counts_once_for_a_turn_however_its_agent_took_it() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS).display().to_string();
    skill(data.path(), "other", &WORDS.replace("notes", "other"));
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let begins = nova_store::now();
    let takes = [
        format!("read {file}"),
        format!("read {file}\nread {file}\nskill notes"),
        "skill notes".into(),
        "skill nova:notes".into(),
        "read skill://notes".into(),
        "read skill://notes/SKILL.md:1-40".into(),
        format!("ran cat {file}"),
        format!("ran cd /tmp && sed -n '1,200p' \"{file}\""),
        "/notes of today".into(),
        format!("/notes\nread {file}"),
    ];
    for (n, words) in takes.iter().enumerate() {
        says(&mut w, thread, n + 1, words).await;
        let uses = facts(&mut w, project, home("notes")).await.uses.unwrap_or_default();
        assert_eq!((uses.times, &*uses.agent), (n as u32 + 1, "pretend"), "{words}");
        assert!(uses.last >= begins);
    }
    assert_eq!(facts(&mut w, project, home("other")).await.uses, None);
}

/// Who works on a skill, looks for something or takes it into git did not use it.
#[tokio::test]
async fn what_only_touches_the_folder_of_a_skill_is_no_use() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS).display().to_string();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let not = [
        format!("ran git add {file}"),
        format!("ran rm {file}.old"),
        format!("ran cat {file}.old"),
        format!("ran echo cat; cp {file} /tmp/x"),
        format!("search {file}"),
        "read skill://note".into(),
        "read SKILL.md".into(),
        "skill nova:skill-0".into(),
        "skill notes2".into(),
        "say cat notes and /note".into(),
    ];
    for (n, words) in not.iter().enumerate() {
        says(&mut w, thread, n + 1, words).await;
        assert_eq!(facts(&mut w, project, home("notes")).await.uses, None, "{words}");
    }
}

/// One of a project is told apart from one of the same name in another, and a path below the folder is enough.
#[tokio::test]
async fn a_skill_of_a_project_counts_there_and_all_of_it_is_there_after_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let (till, shop) = (data.path().join("till"), data.path().join("shop"));
    let mut spaces = vec![];
    let mut engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    for at in [&till, &shop] {
        skill(at, "notes", WORDS);
        let id = WorkspaceId::new();
        w.ok(Act::MakeWorkspace { id, name: "One".into(), folder: Some(at.display().to_string()) }).await;
        spaces.push(id);
    }
    let (thread, kind) = (ThingId::new(), Kind::Thread { pick: Some(desk::pick("fine")) });
    w.ok(Act::Make { id: thread, workspace: spaces[0], kind, name: None }).await;
    w.look_at(thread).await;
    says(&mut w, thread, 1, "read .agents/skills/notes/SKILL.md").await;
    let (id, counts) = (SkillId::Project("notes".into()), ways(&mut w, spaces[0]).await.counts);
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(data.path());
    assert_eq!(facts(&mut w, spaces[0], id.clone()).await.uses.expect("the use").times, 1);
    assert_eq!(facts(&mut w, spaces[1], id).await.uses, None);
    assert_eq!(ways(&mut w, spaces[0]).await.counts, counts, "it does not begin anew");
}

/// All the skills of a list together look at so many files at most.
#[tokio::test]
async fn a_very_large_skill_holds_no_list_up_and_says_that_there_is_more() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS);
    for n in 0..9000 {
        fs::write(file.with_file_name(format!("{n:04}.txt")), "").unwrap();
    }
    skill(data.path(), "other", &WORDS.replace("notes", "other"));
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let is = facts(&mut w, project, home("notes")).await;
    assert!(is.more && is.files < 9000 && is.has.len() == 12, "{} files, {:?}", is.files, is.has);
    assert_eq!(facts(&mut w, project, home("other")).await.adds, 4, "what it says itself is known all the same");
}

/// Taken away and brought back, it is the same one.
#[tokio::test]
async fn a_skill_that_comes_back_still_knows_when_it_was_used() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS);
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    says(&mut w, thread, 1, &format!("read {}", file.display())).await;
    let was = facts(&mut w, project, home("notes")).await;
    assert_eq!(was.uses.as_ref().map(|it| it.times), Some(1));
    let id = SkillGoneId::new();
    w.ok(Act::RemoveSkill { id, workspace: project, skill: home("notes"), is: None }).await;
    assert!(ways(&mut w, project).await.facts.is_empty());
    w.ok(Act::BringSkill { id, workspace: project }).await;
    assert_eq!(facts(&mut w, project, home("notes")).await, was);
}

/// What is written down, without asking the engine, which would write first.
fn written(home: &Path) -> Vec<TimesUsed> {
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    let mut all = db.prepare("SELECT json FROM kept WHERE kind = 'skill used'").unwrap();
    let all = all.query_map([], |row| row.get::<_, String>(0)).unwrap();
    all.map(|it| serde_json::from_str(&it.unwrap()).unwrap()).collect()
}

/// Two agents and a helper within one of them are at one thing: it counts once, for the one that was last.
#[tokio::test]
async fn a_turn_with_its_helpers_counts_a_skill_once_and_names_who_was_last() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS).display().to_string();
    let other = serde_json::json!([{"name": "other", "label": "Other", "version": "1", "talks": true,
        "accounts": false, "signed_in": true, "models": ["big"]}]);
    fs::write(data.path().join("agents.json"), other.to_string()).unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let thread = w.thread().await;
    let project = w.thing(thread).workspace;
    let start = serde_json::json!({"name": "Hotel", "words": format!("read {file}\nsay Child"), "agent": "other"});
    let words = format!(
        "read {file}\nhelp one asks x | Look | Look\nhelp one read {file}\nhelp one done\ntool start {start}\nhold"
    );
    w.say(thread, &words).await;
    let child = |w: &Window| w.things.values().find(|it| it.name == "Hotel").map(|it| it.id);
    w.until("the other agent", |w| child(w).is_some()).await;
    let child = child(&w).unwrap();
    w.look_at(child).await;
    w.ended(child, 1).await;
    assert!(written(data.path()).is_empty(), "nothing is written while the turn goes on");
    fs::write(data.path().join("go"), "").unwrap();
    w.ended(thread, 1).await;
    let uses = facts(&mut w, project, home("notes")).await.uses.expect("it was used");
    assert_eq!((uses.times, &*uses.agent), (1, "other"));
}

/// Many folders of agents can lead to one skill, and it is one.
#[cfg(unix)]
#[tokio::test]
async fn a_skill_that_several_folders_lead_to_is_one() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS);
    let linked = data.path().join(".claude/skills");
    fs::create_dir_all(&linked).unwrap();
    std::os::unix::fs::symlink(file.parent().unwrap(), linked.join("notes")).unwrap();
    let project = data.path().join("till");
    fs::create_dir_all(project.join(".agents")).unwrap();
    std::os::unix::fs::symlink(data.path().join(".agents/skills"), project.join(".agents/skills")).unwrap();
    let _engine = Engine::start(data.path());
    let mut w = Window::open(data.path());
    let id = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id, name: "Till".into(), folder: Some(project.display().to_string()) }).await;
    let (thread, kind) = (ThingId::new(), Kind::Thread { pick: Some(desk::pick("fine")) });
    w.ok(Act::Make { id: thread, workspace: id, kind, name: None }).await;
    w.look_at(thread).await;
    let (here, there) = (file.display(), linked.join("notes/SKILL.md"));
    let below = project.join(".agents/skills/notes/SKILL.md");
    says(&mut w, thread, 1, &format!("read {here}\nread {}\nread {}", there.display(), below.display())).await;
    says(&mut w, thread, 2, &format!("read {}", below.display())).await;
    assert_eq!(facts(&mut w, id, SkillId::Project("notes".into())).await.uses.expect("used").times, 2);
    assert_eq!(facts(&mut w, id, home("notes")).await.uses.expect("the same one").times, 2);
    assert_eq!(written(data.path()).len(), 1);
}

/// A long turn does not keep it to itself, and what was written meanwhile counts no second time in it.
#[tokio::test]
async fn after_a_while_it_is_written_down_also_in_a_turn_that_goes_on() {
    let data = tempfile::tempdir().unwrap();
    let file = skill(data.path(), "notes", WORDS).display().to_string();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = nova_host::Limits { uses: Duration::from_millis(200), ..Default::default() };
    let _host = Here::with(data.path(), &[&a], limits);
    let mut w = Window::open(data.path());
    let thread = w.thread_with(pick_of("a")).await;
    w.say(thread, "/notes").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let last = async |before: Ms| {
        let end = std::time::Instant::now() + LONG_ENOUGH;
        loop {
            match &written(data.path())[..] {
                [one] if one.last > before => return one.clone(),
                other => assert!(std::time::Instant::now() < end, "{other:?}"),
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let first = last(0).await;
    assert_eq!(first.times, 1);
    let call = Call { tool: Tool::Read, target: file, state: CallState::Done, ..Call::default() };
    p.tell(Event::Call { part: "r".into(), call }).await;
    assert_eq!(last(first.last).await.times, 1, "the same turn");
    p.end(key, Why::Done).await;
    w.ended(thread, 1).await;
    assert_eq!(written(data.path())[0].times, 1);
}
