//! A skill is taken away and comes back. The folders are real ones, and what lies around them is looked at before and after.
#![allow(clippy::unwrap_used)]
use crate::desk;

use desk::{Engine, Window};
use nova_model::*;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const WORDS: &str = "---\nname: notes\ndescription: Take notes.\n---\nWrite them down.\n";

fn skill(base: &Path, key: &str) -> PathBuf {
    let folder = base.join(".agents/skills").join(key);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), WORDS).unwrap();
    folder
}

/// All that lies there, with what is in it and where a link leads, and no link followed.
fn tree(at: &Path) -> BTreeMap<String, String> {
    fn goes(at: &Path, name: &str, all: &mut BTreeMap<String, String>) {
        let about = at.symlink_metadata().unwrap();
        #[cfg(unix)]
        let mode = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o777;
        #[cfg(not(unix))]
        let mode = 0;
        let time = about.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let is = if about.is_symlink() {
            format!("to {}", fs::read_link(at).unwrap().display())
        } else if about.is_dir() {
            for one in fs::read_dir(at).unwrap() {
                let one = one.unwrap();
                goes(&one.path(), &format!("{name}/{}", one.file_name().to_string_lossy()), all);
            }
            format!("folder {mode:o}")
        } else if about.is_file() {
            format!("{mode:o} {time} {:?}", String::from_utf8_lossy(&fs::read(at).unwrap()))
        } else {
            "a door".into()
        };
        all.insert(name.into(), is);
    }
    let mut all = BTreeMap::new();
    goes(at, "", &mut all);
    all
}

fn there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

async fn project(w: &mut Window, path: &Path) -> WorkspaceId {
    let id = WorkspaceId::new();
    let folder = Some(path.display().to_string());
    w.ok(Act::MakeWorkspace { id, name: "The till".into(), folder }).await;
    id
}

async fn ways(w: &mut Window, project: WorkspaceId) -> SkillWays {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 44, get: Get::SkillWays(project) });
    w.until("which can go", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::SkillWays(ways) = w.got.pop().unwrap() else { panic!("not the ways of the skills") };
    ways
}

/// Which there are in this project, and which are on.
async fn on(w: &mut Window, project: WorkspaceId) -> Vec<(SkillId, bool)> {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 45, get: Get::Skills(project) });
    w.until("the skills", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::Skills(all) = w.got.pop().unwrap() else { panic!("not a skill list") };
    w.until("the project", |w| w.spaces.contains_key(&project)).await;
    all.into_iter().map(|it| (it.id.clone(), !w.spaces[&project].skills_off.contains(&it.id))).collect()
}

fn home(key: &str) -> SkillId {
    SkillId::Home(key.into())
}

fn local(key: &str) -> SkillId {
    SkillId::Project(key.into())
}

fn away(workspace: WorkspaceId, skill: SkillId) -> (SkillGoneId, Act) {
    let id = SkillGoneId::new();
    (id, Act::RemoveSkill { id, workspace, skill, is: None })
}

/// What it says when it does not do it.
async fn why(w: &mut Window, act: Act) -> String {
    let Outcome::No(no) = w.act(act).await else { panic!("it did it") };
    no.words
}

struct Place {
    data: tempfile::TempDir,
    work: tempfile::TempDir,
    /// Of nobody's business.
    other: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        let new = || tempfile::tempdir().unwrap();
        let it = Self { data: new(), work: new(), other: new() };
        fs::create_dir(it.other.path().join("inner")).unwrap();
        fs::write(it.other.path().join("inner/SKILL.md"), WORDS).unwrap();
        fs::write(it.other.path().join("SKILL.md"), WORDS).unwrap();
        it
    }

    fn home(&self) -> &Path {
        self.data.path()
    }
}

#[cfg(unix)]
use std::os::unix::fs::symlink;
/// The same as every account can make it there, by the program of the system.
#[cfg(windows)]
fn symlink(to: impl AsRef<Path>, at: impl AsRef<Path>) -> std::io::Result<()> {
    let (to, at) = (to.as_ref(), at.as_ref());
    let whole = if to.is_absolute() { to.to_owned() } else { at.parent().unwrap().join(to) };
    // It takes a `/` for the beginning of an option.
    let [at, whole] = [at, &whole].map(|it| it.components().collect::<PathBuf>());
    let said = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(at).arg(whole).output()?;
    assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
    Ok(())
}

#[tokio::test]
async fn a_link_goes_as_a_link_and_what_it_leads_to_is_never_touched() {
    let at = Place::new();
    let real = skill(at.home(), "notes");
    let skills = at.home().join(".agents/skills");
    symlink(at.other.path(), skills.join("folder")).unwrap();
    symlink(skills.parent().unwrap(), skills.join("parent")).unwrap();
    symlink(skills.join("round"), skills.join("round")).unwrap();
    symlink(&real, skills.join("beside")).unwrap();
    let (other, notes) = (tree(at.other.path()), tree(&real));
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    for key in ["folder", "parent", "round", "beside"] {
        let link = skills.join(key);
        let to = fs::read_link(&link).unwrap();
        let (id, act) = away(space, home(key));
        w.ok(act).await;
        assert!(!there(&link), "{key} is still there");
        assert_eq!((tree(at.other.path()), tree(&real)), (other.clone(), notes.clone()), "{key} led there");
        w.ok(Act::BringSkill { id, workspace: space }).await;
        assert_eq!(fs::read_link(&link).unwrap(), to, "{key} is the same link again");
        assert_eq!((tree(at.other.path()), tree(&real)), (other.clone(), notes.clone()), "{key} led there");
    }
}

#[tokio::test]
async fn no_name_and_no_path_leads_out_of_the_two_folders() {
    let at = Place::new();
    let notes = skill(at.home(), "notes");
    fs::create_dir_all(notes.join("examples/one")).unwrap();
    fs::write(notes.join("examples/one/SKILL.md"), WORDS).unwrap();
    fs::create_dir_all(at.home().join(".agents/skills/group")).unwrap();
    fs::create_dir_all(at.home().join("outside")).unwrap();
    fs::write(at.home().join("outside/SKILL.md"), WORDS).unwrap();
    symlink(at.other.path(), at.home().join(".agents/skills/out")).unwrap();
    // The two folders of this project are links themselves.
    fs::create_dir_all(at.other.path().join("skills/mine")).unwrap();
    fs::write(at.other.path().join("skills/mine/SKILL.md"), WORDS).unwrap();
    symlink(at.other.path(), at.work.path().join(".agents")).unwrap();
    let half = tempfile::tempdir().unwrap();
    fs::create_dir(half.path().join(".agents")).unwrap();
    symlink(at.other.path().join("skills"), half.path().join(".agents/skills")).unwrap();
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let (space, second) = (project(&mut w, at.work.path()).await, project(&mut w, half.path()).await);
    let skills = || {
        let all = [at.home().join(".agents"), at.home().join("outside"), at.other.path().into(), at.work.path().into()];
        (all.map(|it| tree(&it)), tree(half.path()))
    };
    let before = skills();
    let outside = at.home().join("outside").display().to_string();
    for key in [
        "",
        ".",
        "..",
        "../../outside",
        "notes/../../../outside",
        "/etc",
        &outside,
        "C:/Windows",
        "C:outside",
        "..\\..\\outside",
        "notes\\examples",
        "notes/",
        "/notes",
        "notes//examples/one",
        ".hidden",
        "notes/.git",
        "notes\0",
        "out/inner",
        "notes/examples/one",
        "group",
        "missing",
        "missing/one",
    ] {
        let id = away(space, home(key));
        assert_ne!(w.act(id.1).await, Outcome::Ok, "{key:?} was taken away");
        assert_eq!(skills(), before, "{key:?}");
    }
    for project in [space, second] {
        let said = why(&mut w, away(project, local("mine")).1).await;
        assert!(said.contains("link"), "{said}");
        assert_eq!(skills(), before);
        let goes = ways(&mut w, project).await.goes;
        let mine = goes.iter().find(|it| it.0 == local("mine")).unwrap();
        assert_eq!(mine.1, SkillGoes::Stays(said));
    }
}

/// Only what leads into the folder that goes. A link that led nowhere before, one to another skill and a real folder stay.
#[tokio::test]
async fn the_links_of_claude_go_and_come_with_the_folder_they_lead_into() {
    let at = Place::new();
    skill(at.home(), "notes");
    skill(at.home(), "hours");
    skill(at.work.path(), "till");
    let far = tempfile::tempdir().unwrap();
    for base in [at.home(), at.work.path(), far.path()] {
        fs::create_dir_all(base.join(".claude/skills/own")).unwrap();
        fs::write(base.join(".claude/skills/own/SKILL.md"), WORDS).unwrap();
        for (name, to) in [
            ("notes", at.home().join(".agents/skills/notes")),
            ("hours", at.home().join(".agents/skills/hours")),
            ("other", at.other.path().into()),
            ("all", at.home().join(".agents")),
        ] {
            symlink(to, base.join(".claude/skills").join(name)).unwrap();
        }
        symlink(base.join(".claude/skills/notes"), base.join(".claude/skills/twice")).unwrap();
        #[cfg(unix)]
        {
            symlink("nowhere", base.join(".claude/skills/dangling")).unwrap();
            symlink("../../.agents/skills/till", base.join(".claude/skills/till")).unwrap();
            fs::create_dir(base.join(".claude/skills/file")).unwrap();
            symlink(at.home().join(".agents/skills/notes/SKILL.md"), base.join(".claude/skills/file/SKILL.md"))
                .unwrap();
        }
    }
    // Whose whole folder is a link has it elsewhere, and there Nova touches nothing.
    let linked = tempfile::tempdir().unwrap();
    symlink(far.path().join(".claude"), linked.path().join(".claude")).unwrap();
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    project(&mut w, linked.path()).await;
    let all = || {
        let of = |it: &Path| tree(&it.join(".claude"));
        (tree(&at.home().join(".agents")), of(at.home()), of(at.work.path()), of(far.path()), tree(at.other.path()))
    };
    let before = all();
    let (id, act) = away(space, home("notes"));
    w.ok(act).await;
    let now = all();
    for (was, is) in [(&before.1, &now.1), (&before.2, &now.2)] {
        let went: Vec<_> = was.keys().filter(|it| !is.contains_key(*it)).map(|it| &it[8..]).collect();
        let more: &[&str] = if cfg!(unix) { &["file/SKILL.md", "notes", "twice"] } else { &["notes", "twice"] };
        assert_eq!(went, more);
        assert!(is.iter().all(|(name, it)| was[name] == *it), "nothing else changed: {is:#?}");
    }
    assert_eq!((&now.3, &now.4), (&before.3, &before.4), "one behind a link, and what is of nobody's business");
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(at.home());
    w.ok(Act::BringSkill { id, workspace: space }).await;
    assert_eq!(all(), before);
}

/// With all that can lie in one: what is hidden, what runs, what may only be read, what is empty, and a link.
fn rich(base: &Path, key: &str) -> PathBuf {
    let folder = skill(base, key);
    fs::create_dir_all(folder.join("scripts/empty")).unwrap();
    fs::write(folder.join("scripts/run.sh"), "#!/bin/sh\necho hello\n").unwrap();
    fs::write(folder.join(".hidden"), [0, 159, 146, 150]).unwrap();
    symlink("scripts", folder.join("same")).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    for name in ["scripts/run.sh", "SKILL.md"] {
        fs::File::options().write(true).open(folder.join(name)).unwrap().set_modified(old).unwrap();
    }
    #[cfg(unix)]
    for (name, mode) in [("scripts/run.sh", 0o755), ("SKILL.md", 0o444)] {
        fs::set_permissions(folder.join(name), std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    }
    folder
}

#[tokio::test]
async fn it_comes_back_whole_after_a_restart_and_overwrites_nothing() {
    let at = Place::new();
    let (first, second) = (rich(at.home(), "notes"), rich(at.work.path(), "writing/till"));
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let (space, other) = (project(&mut w, at.work.path()).await, w.workspace().await);
    let before = (tree(&first), tree(&second));
    let goes = ways(&mut w, space).await.goes;
    assert_eq!(goes, [(home("notes"), SkillGoes::Alone), (local("writing/till"), SkillGoes::Alone)]);
    let (one, act) = away(space, home("notes"));
    w.ok(act).await;
    let (two, act) = away(space, local("writing/till"));
    let receipt = ActId::new();
    assert_eq!(w.act_as(receipt, act.clone()).await, Outcome::Ok);
    assert!(!there(&first) && !there(&second));
    let gone = ways(&mut w, space).await;
    assert!(gone.goes.is_empty(), "{gone:?}");
    let said: Vec<_> = gone.gone.iter().map(|it| (it.id, it.skill.clone(), &*it.name)).collect();
    assert_eq!(said, [(two, local("writing/till"), "notes"), (one, home("notes"), "notes")]);
    let month = 30 * 24 * 3_600_000;
    assert!(gone.gone.iter().all(|it| (it.until - nova_store::now() - month).abs() < 60_000), "{gone:?}");
    let ids = |ways: SkillWays| ways.gone.iter().map(|it| it.id).collect::<Vec<_>>();
    assert_eq!(ids(ways(&mut w, other).await), [one], "one of another project is not told");
    // A new one with the same name stands there by now, and the folder around the other one is gone.
    skill(at.home(), "notes");
    fs::remove_dir(at.work.path().join(".agents/skills/writing")).unwrap();
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(at.home());
    assert_eq!(w.act_as(receipt, act).await, Outcome::Ok, "a repeat");
    let new = tree(&first);
    let back = |id, workspace| Act::BringSkill { id, workspace };
    assert!(why(&mut w, back(one, space)).await.contains("a new folder with the same name"));
    assert_eq!((tree(&first), ids(ways(&mut w, space).await)), (new, vec![two, one]), "and it can still come back");
    assert_eq!(w.no(back(two, other)).await, NoCode::Missing, "not by way of another project");
    fs::remove_dir_all(&first).unwrap();
    let receipt = ActId::new();
    for _ in 0..2 {
        assert_eq!(w.act_as(receipt, back(one, other)).await, Outcome::Ok);
    }
    w.ok(back(two, space)).await;
    assert_eq!((tree(&first), tree(&second)), before);
    let now = ways(&mut w, space).await;
    assert!(now.gone.is_empty() && now.goes.len() == 2, "{now:?}");
    assert_eq!(w.no(back(two, space)).await, NoCode::Missing);
    let left = fs::read_dir(at.home().join("removed")).unwrap().count();
    assert_eq!(left, 0, "nothing of it stays behind");
}

/// Bringing it back is no way to switch it on: in each project it stands as it stood, also after a restart.
#[tokio::test]
async fn where_it_was_switched_off_it_is_off_when_it_comes_back() {
    let at = Place::new();
    skill(at.home(), "notes");
    skill(at.work.path(), "till");
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let (space, other) = (project(&mut w, at.work.path()).await, w.workspace().await);
    for skill in [home("notes"), local("till")] {
        w.ok(Act::SwitchSkill { workspace: space, skill, on: false }).await;
    }
    let before = [on(&mut w, space).await, on(&mut w, other).await];
    assert_eq!(before, [vec![(home("notes"), false), (local("till"), false)], vec![(home("notes"), true)]]);
    let mut gone = vec![];
    for skill in [home("notes"), local("till")] {
        let (id, act) = away(space, skill);
        w.ok(act).await;
        gone.push(id);
    }
    assert!(on(&mut w, space).await.is_empty() && on(&mut w, other).await.is_empty());
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(at.home());
    for id in gone {
        w.ok(Act::BringSkill { id, workspace: space }).await;
    }
    assert_eq!([on(&mut w, space).await, on(&mut w, other).await], before);
}

/// The home of a person and their project are often on two disks. What cannot be taken over there as it is stays.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn one_on_another_disk_goes_whole_or_not_at_all() {
    use std::os::unix::fs::MetadataExt;
    let at = Place::new();
    let work = tempfile::tempdir_in("/dev/shm").unwrap();
    let on = |it: &Path| it.metadata().unwrap().dev();
    assert_ne!(on(at.home()), on(work.path()), "these are two disks");
    let folder = rich(work.path(), "till");
    fs::create_dir_all(work.path().join(".claude/skills")).unwrap();
    symlink("../../.agents/skills/till", work.path().join(".claude/skills/till")).unwrap();
    let odd = skill(work.path(), "odd");
    let _door = std::os::unix::net::UnixListener::bind(odd.join("door")).unwrap();
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, work.path()).await;
    let before = tree(&folder);
    let (id, act) = away(space, local("till"));
    w.ok(act).await;
    let left = tree(work.path());
    assert!(left.keys().all(|it| !it.contains("till") && !it.contains(".nova-")), "{left:?}");
    assert!(why(&mut w, away(space, local("odd")).1).await.contains("Couldn't delete"));
    assert_eq!(tree(work.path()), left, "what cannot be copied stays as it was");
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(at.home());
    w.ok(Act::BringSkill { id, workspace: space }).await;
    assert_eq!(tree(&folder), before);
    assert_eq!(fs::read_link(work.path().join(".claude/skills/till")).unwrap(), Path::new("../../.agents/skills/till"));
    assert!(tree(work.path()).keys().all(|it| !it.contains(".nova-")));
}

fn db(home: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    db
}

#[tokio::test]
async fn without_a_receipt_all_is_as_it_was_and_the_next_try_does_it() {
    let at = Place::new();
    let folder = rich(at.home(), "notes");
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    let before = tree(&folder);
    let db = db(at.home());
    db.execute_batch("CREATE TRIGGER cut BEFORE INSERT ON acts BEGIN SELECT RAISE(ABORT, 'no receipt'); END;").unwrap();
    let (id, act) = away(space, home("notes"));
    assert_ne!(w.act(act.clone()).await, Outcome::Ok);
    assert_eq!(tree(&folder), before);
    assert!(ways(&mut w, space).await.gone.is_empty());
    db.execute_batch("DROP TRIGGER cut;").unwrap();
    w.ok(act.clone()).await;
    assert!(!there(&folder));
    // The same id for another one is a mistake of the window.
    skill(at.home(), "hours");
    let Act::RemoveSkill { id, workspace, .. } = act else { panic!("{id} is no such act") };
    assert_eq!(w.no(Act::RemoveSkill { id, workspace, skill: home("hours"), is: None }).await, NoCode::Clash);
    assert!(there(&at.home().join(".agents/skills/hours")));
}

/// Killed after each of the steps. Whoever asks again gets one answer, and the folder is in one place, whole.
#[tokio::test]
async fn a_kill_in_between_leaves_it_whole_in_one_place() {
    let at = Place::new();
    let folder = rich(at.home(), "notes");
    fs::create_dir_all(at.home().join(".claude/skills")).unwrap();
    let link = at.home().join(".claude/skills/notes");
    symlink(&folder, &link).unwrap();
    let before = tree(&folder);
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    let (id, act) = away(space, home("notes"));
    w.ok(act.clone()).await;
    drop(w);
    let stored = at.home().join(format!("removed/{id}/skill"));
    let kept = tree(&stored);
    // As it was before the end was written down.
    let moving = || {
        let db = db(at.home());
        let (key, note): (Vec<u8>, String) = db
            .query_row("SELECT id, json FROM kept WHERE kind = 'skills gone'", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        let mut note: serde_json::Value = serde_json::from_str(&note).unwrap();
        note["moving"] = true.into();
        db.execute("UPDATE kept SET json = ? WHERE id = ?", (note.to_string(), key)).unwrap();
    };
    engine.kill();
    moving();
    engine.start_again();
    let mut w = Window::open(at.home());
    assert_eq!(ways(&mut w, space).await.gone.len(), 1, "it was away already, so it is");
    w.ok(act.clone()).await;
    assert_eq!((tree(&stored), there(&folder), there(&link)), (kept, false, false));
    drop(w);
    // The note was written and nothing moved yet.
    engine.kill();
    moving();
    fs::rename(&stored, &folder).unwrap();
    symlink(&folder, &link).unwrap();
    engine.start_again();
    let mut w = Window::open(at.home());
    let now = ways(&mut w, space).await;
    assert_eq!((now.gone.len(), now.goes.len()), (0, 1), "{now:?}");
    assert_eq!((tree(&folder), there(&link)), (before.clone(), true));
    let (id, act) = away(space, home("notes"));
    w.ok(act).await;
    drop(w);
    // It stood beside its place, on the way to another disk.
    engine.kill();
    moving();
    let beside = folder.with_file_name(format!(".nova-{id}"));
    fs::rename(at.home().join(format!("removed/{id}/skill")), &beside).unwrap();
    engine.start_again();
    let mut w = Window::open(at.home());
    assert_eq!(ways(&mut w, space).await.goes.len(), 1);
    assert_eq!((tree(&folder), there(&beside)), (before.clone(), false));
    // Back in its place, and the answer was lost.
    let (id, act) = away(space, home("notes"));
    w.ok(act).await;
    drop(w);
    engine.kill();
    fs::rename(at.home().join(format!("removed/{id}/skill")), &folder).unwrap();
    engine.start_again();
    let mut w = Window::open(at.home());
    assert!(ways(&mut w, space).await.gone.is_empty());
    w.ok(Act::BringSkill { id, workspace: space }).await;
    assert_eq!(tree(&folder), before);
}

#[tokio::test]
async fn after_thirty_days_it_goes_for_good_and_not_before() {
    let at = Place::new();
    let mut ids = vec![];
    let mut engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    for key in ["old", "young"] {
        let folder = rich(at.home(), key);
        symlink(at.other.path(), folder.join("out")).unwrap();
        let (id, act) = away(space, home(key));
        w.ok(act).await;
        ids.push(id);
    }
    drop(w);
    engine.kill();
    let other = tree(at.other.path());
    let day = 24 * 3_600_000;
    for (id, days) in ids.iter().zip([31, 29]) {
        let db = db(at.home());
        let read = |r: &rusqlite::Row| r.get::<_, String>(0);
        let note = db.query_row("SELECT json FROM kept WHERE kind = 'skills gone' AND id = ?", [id.0], read).unwrap();
        let mut note: serde_json::Value = serde_json::from_str(&note).unwrap();
        note["at"] = (nova_store::now() - days * day).into();
        db.execute("UPDATE kept SET json = ? WHERE id = ?", (note.to_string(), id.0)).unwrap();
    }
    engine.start_again();
    let mut w = Window::open(at.home());
    let until = tokio::time::Instant::now() + desk::LONG_ENOUGH;
    while there(&at.home().join(format!("removed/{}", ids[0]))) {
        assert!(tokio::time::Instant::now() < until, "it is still there");
        w.wait(20).await;
    }
    assert_eq!(ways(&mut w, space).await.gone.iter().map(|it| it.id).collect::<Vec<_>>(), [ids[1]]);
    assert_eq!(w.no(Act::BringSkill { id: ids[0], workspace: space }).await, NoCode::Missing);
    w.ok(Act::BringSkill { id: ids[1], workspace: space }).await;
    assert!(there(&at.home().join(".agents/skills/young/SKILL.md")));
    assert_eq!(tree(at.other.path()), other, "a link in it was not followed");
}

#[tokio::test]
async fn one_in_the_git_of_its_project_says_so_and_git_sees_nothing_after_it_came_back() {
    let at = Place::new();
    let top = tempfile::tempdir().unwrap();
    // The project is a part of its repository.
    let work = top.path().join("shop é");
    fs::create_dir(&work).unwrap();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "user.name=A", "-c", "user.email=a@example.com", "-c", "core.autocrlf=false"]);
        let said = git.args(args).current_dir(top.path()).output().unwrap();
        assert!(said.status.success(), "{args:?} {}", String::from_utf8_lossy(&said.stderr));
        String::from_utf8(said.stdout).unwrap()
    };
    git(&["init", "-q"]);
    for name in ["till", "till-new", "mine"] {
        skill(&work, name);
    }
    skill(at.home(), "till");
    git(&["add", "--", "shop é/.agents/skills/till"]);
    git(&["commit", "-q", "-m", "One"]);
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, &work).await;
    let mut goes = ways(&mut w, space).await.goes;
    goes.sort_by(|a, b| a.0.cmp(&b.0));
    let alone = SkillGoes::Alone;
    let is = [
        (home("till"), alone.clone()),
        (local("mine"), alone.clone()),
        (local("till"), SkillGoes::Shared),
        (local("till-new"), alone),
    ];
    assert_eq!(goes, is);
    let before = git(&["status", "--porcelain"]);
    let (id, act) = away(space, local("till"));
    w.ok(act).await;
    let now = git(&["status", "--porcelain"]);
    assert!(
        now.contains(" D ") && now.lines().count() == before.lines().count() + 1,
        "only that, and no commit: {now}"
    );
    w.ok(Act::BringSkill { id, workspace: space }).await;
    assert_eq!(git(&["status", "--porcelain"]), before);
}

#[tokio::test]
async fn what_stays_says_why() {
    let at = Place::new();
    let bundle = tempfile::tempdir().unwrap();
    fs::create_dir_all(bundle.path().join(".claude-plugin")).unwrap();
    fs::write(bundle.path().join(".claude-plugin/plugin.json"), r#"{"name":"Figma"}"#).unwrap();
    fs::create_dir_all(bundle.path().join("skills/cup")).unwrap();
    fs::write(bundle.path().join("skills/cup/SKILL.md"), "---\nname: cup\ndescription: Make tea\n---\nTea").unwrap();
    // This one only looks as if it came with a plugin.
    skill(at.home(), "plugins/mine");
    let locked = skill(at.home(), "locked").join("SKILL.md");
    #[cfg(windows)]
    let _held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::File::options().read(true).share_mode(0).open(&locked).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        skill(at.work.path(), "fixed");
        let folder = at.work.path().join(".agents/skills");
        fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
    }
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    let folder = bundle.path().display().to_string();
    let server = async |w: &mut Window, ask| {
        let before = w.got.len();
        w.send(Up::Get { id: 45, get: Get::Server(ask) });
        w.until("the plugin", |w| w.got.len() > before).await;
        let Got::Plugins(all) = w.got.pop().unwrap() else { panic!("no plugins") };
        all[0].id
    };
    let id = server(&mut w, servers::AskServer::Preview { folder: folder.clone() }).await;
    let id = server(&mut w, servers::AskServer::Install { folder, id, selected: vec![0] }).await;
    let goes: BTreeMap<_, _> = ways(&mut w, space).await.goes.into_iter().collect();
    let cup = home(&format!("plugins/{id}/cup"));
    assert_eq!(goes[&home("plugins/mine")], SkillGoes::Alone);
    assert_eq!(goes[&cup], SkillGoes::Stays("Part of the plugin Figma".into()));
    assert_eq!(why(&mut w, away(space, cup).1).await, "Part of the plugin Figma");
    // Nothing is forbidden to root, so these two are told by everybody else.
    #[cfg(unix)]
    let everybody = !rustix::process::geteuid().is_root();
    #[cfg(windows)]
    let everybody = true;
    if everybody {
        assert_eq!(goes[&home("locked")], SkillGoes::Stays("Nova can't read it".into()));
        assert_eq!(why(&mut w, away(space, home("locked")).1).await, "Nova can't read it");
        assert!(there(&locked));
        #[cfg(unix)]
        {
            let SkillGoes::Stays(said) = &goes[&local("fixed")] else { panic!("{goes:?}") };
            assert_eq!(&why(&mut w, away(space, local("fixed")).1).await, said);
            assert!(there(&at.work.path().join(".agents/skills/fixed/SKILL.md")));
        }
    }
    #[cfg(unix)]
    {
        let folder = at.work.path().join(".agents/skills");
        fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
}

#[cfg(windows)]
#[tokio::test]
async fn one_with_an_open_file_stays_as_it_was() {
    let at = Place::new();
    let folder = rich(at.home(), "notes");
    fs::create_dir_all(at.home().join(".claude/skills")).unwrap();
    symlink(&folder, at.home().join(".claude/skills/notes")).unwrap();
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    let before = (tree(&folder), tree(&at.home().join(".claude")));
    let open = fs::File::open(folder.join("scripts/run.sh")).unwrap();
    let said = why(&mut w, away(space, home("notes")).1).await;
    assert!(said.contains("open"), "{said}");
    assert_eq!((tree(&folder), tree(&at.home().join(".claude"))), before);
    assert!(ways(&mut w, space).await.gone.is_empty());
    drop(open);
    w.ok(away(space, home("notes")).1).await;
}

/// Another program that looks a file through as it lies down holds it for a moment, and nobody is to press again for that.
#[cfg(windows)]
#[tokio::test]
async fn one_with_a_file_that_is_open_for_a_moment_goes() {
    let at = Place::new();
    let folder = rich(at.home(), "notes");
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let space = project(&mut w, at.work.path()).await;
    let open = fs::File::open(folder.join("scripts/run.sh")).unwrap();
    let looks = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(open);
    });
    w.ok(away(space, home("notes")).1).await;
    looks.join().unwrap();
    assert!(!folder.exists());
}

/// For one of the home folder in every project, for one of a project in each that works in this folder.
#[tokio::test]
async fn the_turn_that_runs_goes_on_and_the_next_one_begins_without_it() {
    let at = Place::new();
    skill(at.home(), "notes");
    fs::write(skill(at.work.path(), "till").join("SKILL.md"), WORDS.replace("notes\n", "till\n")).unwrap();
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let (space, twin) = (project(&mut w, at.work.path()).await, project(&mut w, at.work.path()).await);
    let mut threads = vec![];
    for workspace in [space, twin] {
        let id = ThingId::new();
        let kind = Kind::Thread { pick: Some(desk::pick("fine")) };
        w.ok(Act::Make { workspace, id, kind, name: None }).await;
        w.look_at(id).await;
        threads.push(id);
    }
    let elsewhere = w.thread().await;
    let count = |line: &str| desk::told(at.home()).into_iter().filter(|it| it.starts_with(line)).count();
    let seen = || ["start fine", "skill notes", "skill till"].map(count);
    w.say(threads[0], "hold\nsay It is done.").await;
    w.until("it works", |_| seen() == [1, 1, 1]).await;
    for skill in [home("notes"), local("till")] {
        w.ok(away(space, skill).1).await;
    }
    assert!(w.busy(threads[0]), "it goes on");
    fs::write(at.home().join("go"), "").unwrap();
    w.ended(threads[0], 1).await;
    assert_eq!(w.words(threads[0]), ["It is done."]);
    for (thread, turn) in [(threads[0], 2), (threads[1], 1), (elsewhere, 1)] {
        w.say(thread, "say More.").await;
        w.ended(thread, turn).await;
    }
    assert_eq!(seen(), [4, 1, 1]);
    let gone = ways(&mut w, twin).await.gone;
    assert_eq!(gone.len(), 2, "the same folder in another project");
    for it in gone {
        w.ok(Act::BringSkill { id: it.id, workspace: twin }).await;
    }
    w.say(threads[0], "say Again.").await;
    w.ended(threads[0], 3).await;
    assert_eq!(seen(), [5, 2, 2]);
}

#[tokio::test]
async fn neither_a_guest_nor_an_agent_takes_one_away() {
    use crate::house::House;
    let (house, mut owner) = House::new().await;
    let folder = skill(house.work.path(), "till");
    let (_, mut guest) = house.guest(&mut owner, rooms::May::Ask, rooms::See::All, "Ada").await;
    let (id, act) = away(house.space, local("till"));
    assert!(matches!(guest.act(act.clone()).await, Outcome::No(no) if no.code == NoCode::Forbidden));
    assert!(there(&folder));
    owner.does(act).await;
    assert!(!there(&folder));
    let back = Act::BringSkill { id, workspace: house.space };
    assert!(matches!(guest.act(back.clone()).await, Outcome::No(no) if no.code == NoCode::Forbidden));
    guest.up(&Up::Get { id: 46, get: Get::SkillWays(house.space) });
    guest.until("a no", |s| s.heard.iter().any(|it| matches!(it, Down::Got { id: 46, got: Err(_) }))).await;
    assert!(!there(&folder));
    owner.does(back).await;
    // None of Nova's own tools does it, whatever an agent calls it.
    for what in ["skill", "remove_skill", "skills"] {
        let words = format!("tool settings {{\"what\":\"{what}\",\"to\":\"remove till\"}}\nsay Tried {what}.");
        owner.says(house.thread, &format!("@agent\n{words}")).await;
        owner.until_said(&format!("Tried {what}.")).await;
        assert!(there(&folder), "{what}");
    }
}

/// What came from another computer goes again with one press, also on a new one that has no project so far.
#[tokio::test]
async fn one_for_all_projects_goes_where_there_is_none() {
    let at = Place::new();
    let notes = skill(at.home(), "notes");
    let own = skill(at.work.path(), "own");
    let _engine = Engine::start(at.home());
    let mut w = Window::open(at.home());
    let nowhere = WorkspaceId::new();
    let (_, act) = away(nowhere, local("own"));
    assert_eq!(w.no(act).await, NoCode::Missing);
    let (id, act) = away(nowhere, home("notes"));
    w.ok(act).await;
    assert!(!there(&notes) && there(&own));
    // And from the first project on it can come back.
    let space = project(&mut w, at.work.path()).await;
    w.ok(Act::BringSkill { id, workspace: space }).await;
    assert!(there(&notes));
}
