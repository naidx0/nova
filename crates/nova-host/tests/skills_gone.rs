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
        } else {
            format!("{mode:o} {time} {:?}", String::from_utf8_lossy(&fs::read(at).unwrap()))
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

fn home(key: &str) -> SkillId {
    SkillId::Home(key.into())
}

fn local(key: &str) -> SkillId {
    SkillId::Project(key.into())
}

fn away(workspace: WorkspaceId, skill: SkillId) -> (SkillGoneId, Act) {
    let id = SkillGoneId::new();
    (id, Act::RemoveSkill { id, workspace, skill })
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
    let said = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(at).arg(whole).output()?;
    assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stdout));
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
