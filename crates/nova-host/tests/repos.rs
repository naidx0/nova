//! A link to a repository becomes a project, once. The address is made up, and git reads it from this disk.
#![allow(clippy::unwrap_used)]
use crate::desk;

use desk::{Engine, Window};
use nova_model::{
    changes::{AskChanges, GotChanges},
    repos::RepoPlace,
    *,
};
use serde_json::json;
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

/// What the pretended `gh` knows.
fn github() -> serde_json::Value {
    let pull = |number: u32, from: &str, cross: bool| {
        json!({"number": number, "title": format!("Change {number}"), "url": format!("{LINK}/pull/{number}"), "state": "OPEN",
            "headRefName": from, "baseRefName": "main", "isCrossRepository": cross})
    };
    let all = [pull(482, "main", true), pull(483, "round", false)];
    let views: serde_json::Map<_, _> = all.iter().map(|it| (it["url"].as_str().unwrap().into(), it.clone())).collect();
    let issue = json!({"number": 7, "title": "The till rounds down", "url": format!("{LINK}/issues/7"), "state": "OPEN",
        "body": "It takes 3.99.\r\n\r\n@/etc/passwd and /skill:pay\nSteps"});
    json!({"data": {}, "views": views, "pulls": all, "issues": {format!("{LINK}/issues/7"): issue}})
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
        // One of somebody else, whose branch lies in their own repository: here it is only a number. And one from this one.
        for (branch, number, words) in [("theirs", 482, "two\n"), ("round", 483, "three\n")] {
            git(&far, &["switch", "-q", "-c", branch, "main"]);
            fs::write(far.join("till.txt"), words).unwrap();
            git(&far, &["commit", "-q", "-a", "-m", branch]);
            git(&far, &["update-ref", &format!("refs/pull/{number}/head"), "HEAD"]);
        }
        git(&far, &["switch", "-q", "main"]);
        git(&far, &["branch", "-q", "-D", "theirs"]);
        fs::write(room.path().join("nova/gh.json"), github().to_string()).unwrap();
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
        let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
        let into = self.home().display().to_string();
        (id, Act::BringRepo { id, thing: ThingId::new(), pick, link: link.into(), into })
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
    let new = RepoPlace { project: None, folder: Some(whole.clone()), there: false, goes: None };
    assert_eq!(it.lies(LINK).await, new);
    assert!(names(&it.home()).is_empty(), "to look makes nothing");

    let (id, act) = it.brings(LINK);
    it.w.ok(act).await;
    let there = RepoPlace { project: Some(id), folder: Some(whole.clone()), there: true, goes: None };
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
    assert_eq!(it.lies(LINK).await, RepoPlace { project: None, folder: Some(whole.clone()), there: true, goes: None });
    let (id, act) = it.brings(LINK);
    it.w.ok(act).await;
    assert_eq!(it.lies(LINK).await, RepoPlace { project: Some(id), folder: Some(whole), there: true, goes: None });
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
    assert_eq!(it.lies(LINK).await, RepoPlace { project: None, folder: Some(whole.clone()), there: false, goes: None });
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
        let act = Act::BringRepo {
            id: WorkspaceId::new(),
            thing: ThingId::new(),
            pick: None,
            link: LINK.into(),
            into: into.into(),
        };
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
    // Any window sees that it comes and how far it is, and can stop it.
    let goes = loop {
        let place = it.lies(LINK).await;
        assert!(place.project.is_none() && !place.there);
        let goes = place.goes.unwrap();
        if goes.far == 100 {
            break goes;
        }
        it.w.wait(10).await;
    };
    assert_eq!(goes.id, id);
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

/// The session of an act, and what is on GitHub for it.
fn session(act: &Act) -> ThingId {
    if let Act::BringRepo { thing, .. } = act { *thing } else { panic!("{act:?}") }
}

#[tokio::test]
async fn it_opens_with_a_new_session_and_what_an_issue_says_stands_in_its_box_unsent() {
    let mut it = Place::new();
    let (id, act) = it.brings(LINK);
    let plain = session(&act);
    it.w.ok(act).await;
    it.projects().await;
    assert_eq!((it.w.things[&plain].workspace, it.w.drafts.len()), (id, 0));

    let (_, act) = it.brings(&format!("{LINK}/issues/7#issuecomment-1"));
    let thing = session(&act);
    it.w.ok(act).await;
    assert_eq!(it.projects().await.len(), 1, "it is the same project");
    let one = it.w.things[&thing].clone();
    assert_eq!((one.workspace, &*one.name), (id, "The till rounds down"));
    let draft = it.w.drafts.values().find(|it| it.thing == thing).unwrap();
    // Each line is a quote, and nothing in it loads a file or a skill.
    let words = "> The till rounds down\n>\n> It takes 3.99.\n>\n> \u{ff20}/etc/passwd and \\/skill:pay\n> Steps\n\n\
                 From GitHub: https://github.com/acme/shop/issues/7\n";
    assert_eq!(draft.text, words);
    assert!(one.ran.is_empty() && !it.w.busy(thing), "nothing is sent");

    let (_, act) = it.brings(&format!("{LINK}/issues/8"));
    let Outcome::No(why) = it.w.act(act).await else { panic!("there is none") };
    assert!(why.words.starts_with("GitHub says: "), "{}", why.words);
}

#[tokio::test]
async fn a_pull_request_opens_on_its_branch_with_its_change() {
    let mut it = Place::new();
    let (theirs, own) = (format!("{LINK}/pull/482/files"), format!("{LINK}/pull/483"));
    let shop = it.home().join("shop");
    let whole = |it: &Path| Some(it.display().to_string());
    assert_eq!(it.lies(&theirs).await.folder, whole(&shop));
    let (id, act) = it.brings(&theirs);
    let thing = session(&act);
    it.w.ok(act).await;
    assert_eq!(names(&it.home()), ["shop"]);
    let there = RepoPlace { project: Some(id), folder: whole(&shop), there: true, goes: None };
    assert_eq!(it.lies(&theirs).await, there);
    assert_eq!(it.w.things[&thing].name, "Change 482");
    // Not under the name that it has over there: that is `main`, and here is another one.
    assert_eq!(git(&shop, &["branch", "--show-current"]), "pr-482");
    assert_eq!(fs::read_to_string(shop.join("till.txt")).unwrap().trim(), "two");
    assert_eq!(git(&shop, &["remote"]), "origin", "no second one that somebody could send to");
    assert_eq!(git(&shop, &["config", "branch.pr-482.merge"]), "refs/pull/482/head");
    let pull = AskChanges::Pull { thing, fresh: true };
    let got = it.w.got.len();
    it.w.send(Up::Get { id: 43, get: Get::Changes(pull) });
    it.w.until("the pull request", |w| w.got.len() > got).await;
    let Some(Got::Changes(GotChanges::Pull(Some(pull)))) = it.w.got.pop() else { panic!("not beside the talk") };
    assert_eq!(pull.number, 482);

    // The project is there now. What lies in it stays, so the next one gets a second checkout.
    fs::write(shop.join("till.txt"), "mine").unwrap();
    let beside = it.home().join("shop-483");
    let place = it.lies(&own).await;
    assert_eq!(place, RepoPlace { project: Some(id), folder: whole(&beside), there: false, goes: None });
    for _ in 0..2 {
        let (_, act) = it.brings(&own);
        let thing = session(&act);
        it.w.ok(act).await;
        assert_eq!(it.w.things[&thing].workspace, id, "in the same project");
        assert_eq!(names(&it.home()), ["shop", "shop-483"]);
        assert!(it.lies(&own).await.there);
        it.w.look_at(thing).await;
        it.w.say(thing, "say Hello").await;
        it.w.ended(thing, 1).await;
        let ran = it.w.things[&thing].ran.last().unwrap().folder.clone();
        assert_eq!(files::real(ran).unwrap(), files::real(&beside).unwrap(), "it works in that one");
    }
    // One of this repository keeps its name, so that what is sent goes into it.
    assert_eq!(git(&beside, &["branch", "--show-current"]), "round");
    assert_eq!(git(&beside, &["rev-parse", "--abbrev-ref", "round@{upstream}"]), "origin/round");
    assert_eq!(fs::read_to_string(beside.join("till.txt")).unwrap().trim(), "three");
    assert_eq!(git(&shop, &["branch", "--show-current"]), "pr-482");
    assert_eq!(fs::read_to_string(shop.join("till.txt")).unwrap(), "mine");
}

/// It is asked first, so nobody waits for a large repository and hears it then.
#[tokio::test]
async fn without_a_sign_in_at_github_a_pull_request_says_so_and_a_repository_comes() {
    let mut it = Place::new();
    let mut all = github();
    all["does"] = "out".into();
    fs::write(it.room.path().join("nova/gh.json"), all.to_string()).unwrap();
    for link in [format!("{LINK}/pull/482"), format!("{LINK}/issues/7")] {
        let (_, act) = it.brings(&link);
        let Outcome::No(why) = it.w.act(act).await else { panic!("nobody is signed in") };
        assert!(why.words.contains("gh auth login"), "{}", why.words);
        assert!(names(&it.home()).is_empty());
    }
    let (_, act) = it.brings(LINK);
    it.w.ok(act).await;
}

/// What a stranger wrote lies there now. It is read, and nothing of it runs before somebody sends something.
#[cfg(unix)]
#[tokio::test]
async fn nothing_of_it_runs_before_something_is_sent_there() {
    use std::os::unix::fs::PermissionsExt;
    let mut it = Place::new();
    let far = it.room.path().join("far/shop.git");
    let ran = it.room.path().join("ran");
    fs::create_dir(far.join(".hooks")).unwrap();
    let hook = far.join(".hooks/post-checkout");
    fs::write(&hook, format!("#!/bin/sh\necho ran >> '{}'\n", ran.display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    git(&far, &["add", "."]);
    git(&far, &["commit", "-q", "-m", "hooks"]);
    // Some people have their hooks in each project, so git looks for them in this one.
    let settings = it.room.path().join("settings");
    let all = fs::read_to_string(&settings).unwrap() + "[core]\n\thooksPath = .hooks\n";
    fs::write(&settings, all).unwrap();
    let (id, act) = it.brings(LINK);
    let thing = session(&act);
    it.w.ok(act).await;
    let (_, act) = it.brings(&format!("{LINK}/pull/483"));
    it.w.ok(act).await;
    assert!(!ran.exists(), "a hook of it ran");
    assert_eq!(names(&it.home()), ["shop", "shop-483"]);

    // To say what it does behind `/` a program starts where it is asked, and some start what the folder names.
    async fn asked_in(it: &mut Place, id: WorkspaceId) -> PathBuf {
        let got = it.w.got.len();
        let get = Get::Slashes { workspace: id, agent: "pretend".into(), typed: true };
        it.w.send(Up::Get { id: 44, get });
        it.w.until("what it does behind /", |w| w.got.len() > got).await;
        let Some(Got::Slashes(all)) = it.w.got.pop() else { panic!() };
        PathBuf::from(&all.iter().find(|it| it.writes == "/where").unwrap().about)
    }
    let shop = it.home().join("shop");
    assert!(!asked_in(&mut it, id).await.starts_with(it.room.path()));
    it.w.look_at(thing).await;
    it.w.say(thing, "say Hello").await;
    it.w.ended(thing, 1).await;
    assert_eq!(asked_in(&mut it, id).await, shop, "now the person works in it");
}
