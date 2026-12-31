//! A link to a repository becomes a project, once. The address is made up, and git reads it from this disk.
#![allow(clippy::unwrap_used)]
use crate::desk;

use desk::{Engine, Window};
use nova_model::{repos::RepoPlace, *};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const LINK: &str = "https://github.com/acme/shop";

fn git(folder: &Path, args: &[&str]) -> String {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
    let done = Command::new("git").current_dir(folder).args(who).args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

/// What it holds, by name. Hidden ones too.
fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<_> =
        fs::read_dir(folder).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

struct Place {
    room: tempfile::TempDir,
    engine: Engine,
    w: Window,
}

impl Place {
    fn new() -> Self {
        let room = tempfile::tempdir().unwrap();
        let far = room.path().join("far/shop.git");
        fs::create_dir_all(&far).unwrap();
        fs::create_dir_all(room.path().join("projects")).unwrap();
        fs::create_dir_all(room.path().join("nova")).unwrap();
        git(&far, &["init", "-q", "-b", "main"]);
        fs::write(far.join("till.txt"), "one\n").unwrap();
        git(&far, &["add", "."]);
        git(&far, &["commit", "-q", "-m", "one"]);
        let at = room.path().join("far").display().to_string().replace('\\', "/");
        let settings = format!(
            "[url \"{at}/\"]\n\tinsteadOf = https://github.com/acme/\n\tinsteadOf = git@github.com:acme/\n[safe]\n\tdirectory = *\n"
        );
        fs::write(room.path().join("settings"), settings).unwrap();
        let (engine, w) = Self::starts(room.path());
        Self { room, engine, w }
    }

    fn starts(room: &Path) -> (Engine, Window) {
        let home = room.join("nova");
        let mut program = Command::new(env!("CARGO_BIN_EXE_nova-host"));
        program.env("GIT_CONFIG_GLOBAL", room.join("settings")).env("GIT_CONFIG_NOSYSTEM", "1").env("SHELL", "/bin/sh");
        (Engine::launch(program, &home, &["--pretend"]), Window::open(&home))
    }

    fn again(&mut self) {
        (self.engine, self.w) = Self::starts(self.room.path());
    }

    fn home(&self) -> PathBuf {
        self.room.path().join("projects")
    }

    /// How many lie among the projects, half ones too.
    async fn until(&mut self, many: usize) {
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        while names(&self.home()).len() != many {
            assert!(tokio::time::Instant::now() < end, "not {many}: {:?} {:?}", names(&self.home()), self.w.no);
            self.w.wait(20).await;
        }
    }

    fn brings(&self, link: &str) -> (WorkspaceId, Act) {
        let id = WorkspaceId::new();
        (id, Act::BringRepo { id, link: link.into(), into: self.home().display().to_string() })
    }

    async fn lies(&mut self, link: &str) -> RepoPlace {
        let into = Some(self.home().display().to_string());
        let (got, no) = (self.w.got.len(), self.w.no.len());
        self.w.send(Up::Get { id: 42, get: Get::Repo { link: link.into(), into } });
        self.w.until("where it lies", |w| w.got.len() > got || w.no.len() > no).await;
        assert_eq!(self.w.no.len(), no, "{:?}", self.w.no);
        let Some(Got::Repo(it)) = self.w.got.pop() else { panic!("not where it lies") };
        it
    }

    /// The folders of all projects that lie there.
    async fn projects(&mut self) -> Vec<String> {
        // What was done before it has come by then.
        self.lies(LINK).await;
        let into = self.home();
        let mut all: Vec<_> = self.w.spaces.values().filter_map(|it| it.folder.clone()).collect();
        all.retain(|it| Path::new(it).starts_with(&into));
        all.sort();
        all
    }
}

#[tokio::test]
async fn a_link_becomes_a_project_and_the_same_one_opens_what_is_there() {
    let mut it = Place::new();
    let folder = it.home().join("shop");
    let whole = folder.display().to_string();
    let new = RepoPlace { project: None, folder: Some(whole.clone()), there: false };
    assert_eq!(it.lies(LINK).await, new);
    assert!(names(&it.home()).is_empty(), "to look makes nothing");

    let (id, act) = it.brings(LINK);
    it.w.ok(act).await;
    let there = RepoPlace { project: Some(id), folder: Some(whole.clone()), there: true };
    assert_eq!(it.lies(LINK).await, there);
    let project = &it.w.spaces[&id];
    assert_eq!((&*project.name, project.folder.as_ref()), ("shop", Some(&whole)));
    assert_eq!(fs::read_to_string(folder.join("till.txt")).unwrap().trim(), "one");
    assert_eq!(names(&it.home()), ["shop"], "nothing else stays there");
    let from = fs::read_to_string(folder.join(".git/config")).unwrap();
    assert!(from.contains("https://github.com/acme/shop.git"), "{from}");

    // However it is written, and whatever in it the link means.
    for link in ["https://somebody:secret@github.com/Acme/Shop.git", "git@github.com:acme/shop.git"] {
        fs::write(folder.join("till.txt"), "mine").unwrap();
        assert_eq!(it.lies(link).await, there, "{link}");
        let (_, act) = it.brings(link);
        it.w.ok(act).await;
        assert_eq!(it.projects().await, [&*whole], "{link}");
        assert_eq!(names(&it.home()), ["shop"], "{link}");
        assert_eq!(fs::read_to_string(folder.join("till.txt")).unwrap(), "mine", "{link}");
    }

    // One that the person put away comes back, and no second one.
    it.w.ok(Act::CloseWorkspace { id, closed: true }).await;
    assert_eq!(it.lies(LINK).await, there);
    let (_, act) = it.brings(LINK);
    it.w.ok(act).await;
    assert_eq!(it.projects().await, [&*whole]);
    assert!(!it.w.spaces[&id].closed);
}

#[tokio::test]
async fn one_that_was_cloned_by_hand_is_the_project() {
    let mut it = Place::new();
    let folder = it.home().join("shop");
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "work"]);
    git(&folder, &["remote", "add", "origin", "git@github.com:Acme/shop.git"]);
    fs::write(folder.join("mine.txt"), "mine").unwrap();
    let whole = folder.display().to_string();
    assert_eq!(it.lies(LINK).await, RepoPlace { project: None, folder: Some(whole.clone()), there: true });
    let (id, act) = it.brings(LINK);
    it.w.ok(act).await;
    assert_eq!(it.lies(LINK).await, RepoPlace { project: Some(id), folder: Some(whole), there: true });
    assert_eq!((names(&it.home()), names(&folder)), (vec!["shop".into()], vec![".git".into(), "mine.txt".into()]));
}

#[tokio::test]
async fn a_folder_that_is_in_the_way_is_never_written_over() {
    let mut it = Place::new();
    let (one, two) = (it.home().join("shop"), it.home().join("shop-2"));
    // Another repository, and a file. An empty folder is somebody's too.
    fs::create_dir_all(&one).unwrap();
    git(&one, &["init", "-q"]);
    git(&one, &["remote", "add", "origin", "https://github.com/other/shop.git"]);
    fs::write(one.join("till.txt"), "mine").unwrap();
    fs::write(&two, "a file").unwrap();
    fs::create_dir(it.home().join("shop-3")).unwrap();
    let whole = it.home().join("shop-4").display().to_string();
    assert_eq!(it.lies(LINK).await, RepoPlace { project: None, folder: Some(whole.clone()), there: false });
    let (id, act) = it.brings(LINK);
    it.w.ok(act).await;
    it.projects().await;
    assert_eq!(it.w.spaces[&id].folder, Some(whole));
    assert_eq!(names(&it.home()), ["shop", "shop-2", "shop-3", "shop-4"]);
    assert_eq!(
        (names(&one), fs::read_to_string(one.join("till.txt")).unwrap()),
        (vec![".git".into(), "till.txt".into()], "mine".into())
    );
    assert_eq!((fs::read_to_string(&two).unwrap(), names(&it.home().join("shop-3")).len()), ("a file".into(), 0));
}

#[tokio::test]
async fn what_cannot_be_had_says_so_and_leaves_nothing() {
    let mut it = Place::new();
    for link in
        ["https://example.com/acme/shop", "/work/shop.git", "file:///work/shop.git", "--upload-pack=x", "ext::sh -c x"]
    {
        let (_, act) = it.brings(link);
        assert_eq!(it.w.no(act).await, NoCode::Invalid, "{link}");
    }
    for into in ["projects", "/no/such/folder", ""] {
        let act = Act::BringRepo { id: WorkspaceId::new(), link: LINK.into(), into: into.into() };
        assert_eq!(it.w.no(act).await, NoCode::Invalid, "{into}");
    }
    let (_, act) = it.brings("https://github.com/acme/gone");
    let Outcome::No(why) = it.w.act(act).await else { panic!("there is none") };
    assert_eq!(why.code, NoCode::Failed);
    assert!(!why.words.contains("nova-part") && !why.words.contains("Cloning"), "{}", why.words);
    assert!(names(&it.home()).is_empty() && it.projects().await.is_empty());
}

/// The engine holds before the folder gets its name: everything lies there already.
#[tokio::test]
async fn a_stop_and_a_kill_leave_no_half_project() {
    let mut it = Place::new();
    let holds = it.room.path().join("nova/holds");
    fs::write(&holds, "half a repo").unwrap();
    let (id, act) = it.brings(LINK);
    it.w.send(Up::Do(Do { id: ActId::new(), act }));
    it.until(1).await;
    assert!(names(&it.home())[0].starts_with('.'), "it is hidden: {:?}", names(&it.home()));
    assert!(it.lies(LINK).await.project.is_none());
    it.w.ok(Act::StopRepo { id }).await;
    fs::remove_file(&holds).unwrap();
    it.until(0).await;
    assert!(it.projects().await.is_empty());

    fs::write(&holds, "half a repo").unwrap();
    let (id, act) = it.brings(LINK);
    let again = Do { id: ActId::new(), act };
    it.w.send(Up::Do(again.clone()));
    it.until(1).await;
    it.engine.kill();
    fs::remove_file(&holds).unwrap();
    it.again();
    // The window never had an answer, so it asks once more.
    assert_eq!(it.w.act_as(again.id, again.act).await, Outcome::Ok);
    assert_eq!(it.lies(LINK).await.project, Some(id));
    assert_eq!(names(&it.home()), ["shop"]);

    // A window that is there asks again by itself. When that one is gone too, the half one goes.
    fs::remove_dir_all(it.home().join("shop")).unwrap();
    it.w.ok(Act::CloseWorkspace { id, closed: true }).await;
    fs::write(&holds, "half a repo").unwrap();
    let (_, act) = it.brings(LINK);
    let other = Window::open(&it.room.path().join("nova"));
    other.send(Up::Do(Do { id: ActId::new(), act }));
    it.until(1).await;
    other.close().await;
    it.engine.kill();
    fs::remove_file(&holds).unwrap();
    it.again();
    it.until(0).await;
}
