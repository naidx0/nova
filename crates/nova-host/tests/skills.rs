//! The real engine with its own home, projects and pretend agent.
#![allow(clippy::unwrap_used)]
use crate::desk;

use desk::{Engine, Window};
use nova_model::*;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn write(root: &Path, key: &str, words: &str) -> PathBuf {
    let folder = root.join(".agents/skills").join(key);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("SKILL.md");
    fs::write(&path, words).unwrap();
    path
}

async fn project(w: &mut Window, path: &Path) -> WorkspaceId {
    let id = WorkspaceId::new();
    let folder = Some(path.display().to_string());
    w.ok(Act::MakeWorkspace { id, name: "Notes".into(), folder }).await;
    id
}

async fn list(w: &mut Window, project: WorkspaceId) -> Vec<Skill> {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 42, get: Get::Skills(project) });
    w.until("list of skills", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::Skills(skills) = w.got.pop().unwrap() else { panic!("not a skill list") };
    skills
}

const NOTES: &str =
    "---\nname: notes\ndescription: 'Take notes: a list.'\n---\nOnly the agent needs these instructions.\n";
const LOCAL: &str = "---\r\nmetadata:\r\n  description: Wrong\r\nname: notes # our project\r\ndescription: >-\r\n  Group notes\r\n  by day.\r\n---\r\nPrivate words.\r\n";

#[tokio::test]
async fn a_window_sees_both_skill_folders_and_only_their_headings() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let work = home.join("project");
    let first = write(home, "notes", NOTES);
    let second = write(&work, "writing/notes", LOCAL);
    write(&work, "malformed", "---\nname: broken\n---\ndescription: words in the body");
    write(&work, "outside", "---\nname: ../wrong\ndescription: test\n---\n");
    write(&work, "huge", &format!("---\nname: large\ndescription: {}\n---\n", "x".repeat(100_000)));
    write(&work, "writing/notes/examples/notes", NOTES);
    #[cfg(unix)]
    std::os::unix::fs::symlink(home, work.join(".agents/skills/loop")).unwrap();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let a = project(&mut w, &work).await;
    let b = w.workspace().await;
    let global = Skill {
        id: SkillId::Home("notes".into()),
        name: "notes".into(),
        description: "Take notes: a list.".into(),
        notice: None,
    };
    let local = Skill {
        notice: None,
        id: SkillId::Project("writing/notes".into()),
        name: "notes".into(),
        description: "Group notes by day.".into(),
    };
    assert_eq!(list(&mut w, a).await, [global.clone(), local]);
    assert_eq!(list(&mut w, b).await, std::slice::from_ref(&global));
    assert_eq!(fs::read_to_string(first).unwrap(), NOTES);
    assert_eq!(fs::read_to_string(&second).unwrap(), LOCAL);
    fs::remove_file(second).unwrap();
    fs::remove_dir_all(work.join(".agents/skills/writing/notes")).unwrap();
    assert_eq!(list(&mut w, a).await, [global]);
}

#[tokio::test]
async fn a_project_switch_has_one_receipt_even_after_restart() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let path = write(home, "notes", NOTES);
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let (a, b) = (w.workspace().await, w.workspace().await);
    let skill = SkillId::Home("notes".into());
    let change = |on| Act::SwitchSkill { workspace: a, skill: skill.clone(), on };
    let id = ActId::new();
    assert_eq!(w.act_as(id, change(false)).await, Outcome::Ok);
    w.until("off in one project", |w| w.spaces[&a].skills_off == [skill.clone()]).await;
    assert!(w.spaces[&b].skills_off.is_empty());
    drop(w);
    engine.kill_and_start();
    let mut other = Window::open(home);
    other.until("the saved setting", |w| w.spaces.contains_key(&a)).await;
    assert_eq!(other.spaces[&a].skills_off, std::slice::from_ref(&skill));
    other.ok(change(true)).await;
    assert_eq!(other.act_as(id, change(false)).await, Outcome::Ok);
    assert!(other.spaces[&a].skills_off.is_empty(), "a replay flipped the switch again");
    let bad = Act::SwitchSkill { workspace: a, skill: SkillId::Project("../other".into()), on: false };
    assert_eq!(other.no(bad).await, NoCode::Invalid);
    assert_eq!(fs::read_to_string(path).unwrap(), NOTES);
}

#[tokio::test]
async fn a_running_talk_takes_the_project_switch_on_the_next_turn() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let file = write(home, "notes", NOTES);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    let workspace = w.thing(thread).workspace;
    let change = |on| Act::SwitchSkill { workspace, skill: SkillId::Home("notes".into()), on };
    let launches = || desk::told(home).into_iter().filter(|s| s.starts_with("start fine")).count();
    let offers = || desk::told(home).into_iter().filter(|s| s == "skill notes").count();
    w.say(thread, "first").await;
    w.ended(thread, 1).await;
    assert_eq!((launches(), offers()), (1, 1));
    w.ok(change(false)).await;
    w.say(thread, "second").await;
    w.ended(thread, 2).await;
    assert_eq!((launches(), offers()), (2, 1));
    w.say(thread, "third").await;
    w.ended(thread, 3).await;
    assert_eq!((launches(), offers()), (2, 1));
    let other = w.thread().await;
    w.say(other, "another project").await;
    w.ended(other, 1).await;
    assert_eq!((launches(), offers()), (3, 2));
    w.ok(change(true)).await;
    w.say(thread, "fourth").await;
    w.ended(thread, 4).await;
    assert_eq!((launches(), offers()), (4, 3));
    assert_eq!(fs::read_to_string(file).unwrap(), NOTES);
}

/// `/notes` in a message says which skill is meant and where it lies, so no program has to know the word.
#[tokio::test]
async fn a_skill_named_behind_a_slash_is_told_with_its_file() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let file = write(home, "notes", NOTES);
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    for (n, text) in ["/notes of today", "see /notes", "/other or src/notes", "/notes again"].into_iter().enumerate() {
        if n == 3 {
            let workspace = w.thing(thread).workspace;
            w.ok(Act::SwitchSkill { workspace, skill: SkillId::Home("notes".into()), on: false }).await;
        }
        w.say(thread, text).await;
        w.ended(thread, n + 1).await;
        let line = format!("Read these skills and do as they say: notes ({}) / ", file.display());
        assert_eq!(desk::times_told(home, &line), (n + 1).min(2), "{text}");
        assert!(desk::told(home).iter().any(|it| it.ends_with(text)), "{text} as it was written");
    }
}

#[tokio::test]
async fn an_agent_that_keeps_its_instructions_forgets_a_skill_after_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    write(home, "notes", NOTES);
    fs::write(home.join("keeps"), "").unwrap();
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    let workspace = w.thing(thread).workspace;
    w.say(thread, "first").await;
    w.ended(thread, 1).await;
    drop(w);
    for (turn, off) in [(2, false), (3, true)] {
        engine.kill_and_start();
        let mut w = Window::open(home);
        w.look_at(thread).await;
        if off {
            w.ok(Act::SwitchSkill { workspace, skill: SkillId::Home("notes".into()), on: false }).await;
        }
        w.say(thread, "next").await;
        w.ended(thread, turn).await;
    }
    let resumed = desk::told(home)
        .into_iter()
        .filter(|line| line.starts_with("start fine"))
        .map(|line| line.contains("resume=Some"))
        .collect::<Vec<_>>();
    assert_eq!(resumed, [false, true, false]);
}

fn keep(workspace: WorkspaceId, thing: ThingId, items: Vec<ItemId>, name: &str) -> Act {
    let description = "Make a list: order it by day.".into();
    let source = SkillSource::Talk { thing, items, name: name.into(), description };
    Act::AddSkill { workspace, source }
}

#[tokio::test]
async fn keep_how_we_did_this_saves_only_the_chosen_words_and_keeps_its_receipt() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let work = home.join("workshop");
    fs::create_dir(&work).unwrap();
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let workspace = project(&mut w, &work).await;
    let id = ThingId::new();
    let kind = Kind::Thread { pick: Some(desk::pick("fine")) };
    w.ok(Act::Make { workspace, id, kind, name: None }).await;
    w.look_at(id).await;
    w.say(id, "think Leave this out.\nran make\nsay Group by day.\\nPut the oldest first.").await;
    w.ended(id, 1).await;
    let reply = w.all(id).find(|i| matches!(&i.body, Body::Words { done: true, .. })).unwrap().id;
    let selection = keep(workspace, id, vec![reply], "daily-notes");
    let receipt = ActId::new();
    assert_eq!(w.act_as(receipt, selection.clone()).await, Outcome::Ok);
    let file = work.join(".agents/skills/daily-notes/SKILL.md");
    let text = fs::read_to_string(&file).unwrap();
    let (_, body) = text.split_once("\n---\n").unwrap();
    assert_eq!(body.trim(), "Group by day.\nPut the oldest first.");
    let skill = Skill {
        notice: None,
        id: SkillId::Project("daily-notes".into()),
        name: "daily-notes".into(),
        description: "Make a list: order it by day.".into(),
    };
    assert_eq!(list(&mut w, workspace).await, [skill]);
    let another = w.workspace().await;
    assert!(list(&mut w, another).await.is_empty());
    w.say(id, "say Next.").await;
    w.ended(id, 2).await;
    assert!(desk::told(home).iter().any(|line| line == "skill daily-notes"));
    drop(w);
    engine.kill_and_start();
    let mut other = Window::open(home);
    fs::write(&file, NOTES).unwrap();
    assert_eq!(other.act_as(receipt, selection.clone()).await, Outcome::Ok);
    assert_eq!(other.no(selection).await, NoCode::Clash);
    assert_eq!(fs::read_to_string(file).unwrap(), NOTES);
    assert!(!home.join(".agents").exists());
    for dir in [".claude", ".codex", ".omp"] {
        assert!(!work.join(dir).exists());
    }
}

#[tokio::test]
async fn a_skill_cannot_take_a_different_talk_or_replace_another_folder() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    let workspace = w.thing(thread).workspace;
    let item = w.say(thread, "think Quiet.\nsay Keep this.").await;
    w.ended(thread, 1).await;
    let thought = w.all(thread).find(|i| matches!(&i.body, Body::Thought { .. })).unwrap().id;
    let other = w.thread().await;
    let foreign = w.say(other, "Other project.").await;
    w.ended(other, 1).await;
    assert_eq!(w.no(keep(workspace, thread, vec![foreign], "other")).await, NoCode::Forbidden);
    assert_eq!(w.no(keep(workspace, other, vec![foreign], "moved")).await, NoCode::Forbidden);
    assert_eq!(w.no(keep(workspace, thread, vec![thought], "private")).await, NoCode::Invalid);
    assert_eq!(w.no(keep(workspace, thread, vec![], "none")).await, NoCode::Invalid);
    for name in ["../outside", "nul.txt", ".dot", "name\n---", ""] {
        assert_eq!(w.no(keep(workspace, thread, vec![item], name)).await, NoCode::Invalid);
    }
    let work = home.join("work").join(workspace.to_string());
    assert!(!work.join(".agents").exists());
    let folder = work.join(".agents/skills/empty");
    fs::create_dir_all(&folder).unwrap();
    assert_eq!(w.no(keep(workspace, thread, vec![item], "empty")).await, NoCode::Clash);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    #[cfg(unix)]
    {
        let outside = home.join("elsewhere");
        fs::create_dir(&outside).unwrap();
        let symlink = std::os::unix::fs::symlink;
        symlink(&outside, work.join(".agents/skills/elsewhere")).unwrap();
        assert_ne!(w.act(keep(workspace, thread, vec![item], "elsewhere")).await, Outcome::Ok);
        fs::rename(work.join(".agents"), work.join("prior")).unwrap();
        symlink(&outside, work.join(".agents")).unwrap();
        assert_ne!(w.act(keep(workspace, thread, vec![item], "other")).await, Outcome::Ok);
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }
}

async fn preview(w: &mut Window, workspace: WorkspaceId, link: &str) -> Result<Vec<SkillLink>, No> {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 43, get: Get::SkillLinks { workspace, link: link.into() } });
    w.until("a choice of skill folders", |w| w.got.len() > before || w.no.len() > errors).await;
    if w.no.len() > errors {
        return Err(w.no.pop().unwrap());
    }
    let Got::SkillLinks(links) = w.got.pop().unwrap() else { panic!("not a skill preview") };
    Ok(links)
}

#[tokio::test]
async fn a_link_offers_folders_and_adds_only_the_version_chosen() {
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let work = home.join("project");
    fs::create_dir(&work).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    fs::write(home.join("skill-port"), listener.local_addr().unwrap().port().to_string()).unwrap();
    let asked = Arc::new(Mutex::new(vec![]));
    let seen = asked.clone();
    let root = "a".repeat(40);
    let chosen = "b".repeat(40);
    let other = "c".repeat(40);
    // Independent fixture IDs from git hash-object --stdin.
    let heading = "a70a1bcd3a23da6d1eb56bc620cb800049319bc6";
    let reference = "34deda4b5ec297f3b9057d88c830c91325b3ccd5";
    let bad = "f".repeat(40);
    let guide = "Put the last day first.\n";
    let script = "#!/bin/sh\necho notes\n";
    let program = "61d0bab682a5556c1a13f0f0548a9bb1cc559983";
    let commit = "1".repeat(40);
    let tree = chosen.clone();
    let site = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = BufReader::new(&mut socket).lines();
            let first = request.next_line().await.unwrap().unwrap();
            let path = first.split_whitespace().nth(1).unwrap();
            assert_eq!(first.split_whitespace().next(), Some("GET"));
            while let Some(line) = request.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                assert!(!line.to_lowercase().starts_with("authorization:"));
            }
            let short = path
                .strip_prefix("/repos/example/recipes/git/")
                .or_else(|| path.strip_prefix("/repos/example/recipes/"))
                .or_else(|| path.strip_prefix("/raw/example/recipes/"));
            // A Nova that runs on this computer asks every new server for the name of its page.
            let Some(short) = short else { continue };
            let entry = |name: &str, mode: &str, sha: &str, size: usize| json!({"path":name,"mode":mode,"type":if mode=="040000"{"tree"}else{"blob"},"sha":sha,"size":size});
            let one = |dir: &str| {
                [
                    entry(&format!("{dir}SKILL.md"), "100644", heading, NOTES.len()),
                    entry(&format!("{dir}references/guide.txt"), "100644", reference, guide.len()),
                    entry(&format!("{dir}scripts/notes.sh"), "100755", program, script.len()),
                ]
            };
            let body = match short {
                "commits/HEAD" | "commits/main" => commit.clone(),
                s if s == format!("trees/{commit}?recursive=1")
                    || matches!(s, "trees/HEAD?recursive=1" | "trees/main?recursive=1") =>
                {
                    let mut all =
                        vec![entry("writing/notes", "040000", &chosen, 0), entry("more/notes", "040000", &other, 0)];
                    all.extend(one("writing/notes/"));
                    all.extend(one("more/notes/"));
                    json!({"sha":root, "truncated":false,"tree":all}).to_string()
                }
                s if s == format!("trees/{chosen}?recursive=1") => {
                    json!({"sha":chosen,"truncated":false,"tree":one("")}).to_string()
                }
                s if s == format!("trees/{bad}?recursive=1") => json!({"sha":bad,"truncated":false,"tree":[
                    entry("SKILL.md","100644",heading,NOTES.len()),entry("../escape","120000",reference,guide.len())
                ]})
                .to_string(),
                s if s.ends_with("/SKILL.md") || s == format!("blobs/{heading}") => NOTES.into(),
                s if s.ends_with("wrong/references/guide.txt") => guide.replace("last", "next"),
                s if s.ends_with("references/guide.txt") || s == format!("blobs/{reference}") => guide.into(),
                s if s.ends_with("scripts/notes.sh") || s == format!("blobs/{program}") => script.into(),
                _ => panic!("unexpected path {short}"),
            };
            seen.lock().unwrap().push(short.to_owned());
            let answer =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            socket.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let workspace = project(&mut w, &work).await;
    let link = "https://github.com/example/recipes";
    for bad in [
        "file:///tmp/notes",
        "http://127.0.0.1/example/recipes",
        "https://github.com.invalid/example/recipes",
        "https://github.com/example/recipes/tree/main/../elsewhere",
        "https://github.com/example/recipes?ignore=me",
    ] {
        assert_eq!(preview(&mut w, workspace, bad).await.unwrap_err().code, NoCode::Invalid);
    }
    assert!(asked.lock().unwrap().is_empty());
    let choices = preview(&mut w, workspace, link).await.unwrap();
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].folder, "more/notes");
    let selected = choices[1].clone();
    assert_eq!(
        selected,
        SkillLink {
            commit: "1".repeat(40),
            repo: "example/recipes".into(),
            folder: "writing/notes".into(),
            tree,
            name: "notes".into(),
            description: "Take notes: a list.".into(),
            files: 3
        }
    );
    let folder = format!("{link}/tree/main/writing/notes");
    assert_eq!(preview(&mut w, workspace, &folder).await.unwrap(), std::slice::from_ref(&selected));
    assert!(!work.join(".agents").exists(), "preview installed something");
    let add = |link| Act::AddSkill { workspace, source: SkillSource::Link(link) };
    let mut unsafe_folder = selected.clone();
    unsafe_folder.tree = "f".repeat(40);
    assert_eq!(w.no(add(unsafe_folder)).await, NoCode::Invalid);
    let mut changed = selected.clone();
    changed.folder = "wrong".into();
    assert_eq!(w.no(add(changed)).await, NoCode::Late, "the right length but another file");
    assert!(!work.join(".agents").exists());
    let count = asked.lock().unwrap().len();
    let id = ActId::new();
    assert_eq!(w.act_as(id, add(selected.clone())).await, Outcome::Ok);
    let files = work.join(".agents/skills/notes");
    assert_eq!(fs::read_to_string(files.join("SKILL.md")).unwrap(), NOTES);
    assert_eq!(fs::read_to_string(files.join("references/guide.txt")).unwrap(), guide);
    assert_eq!(fs::read_to_string(files.join("scripts/notes.sh")).unwrap(), script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let execute = |path: &str| fs::metadata(files.join(path)).unwrap().permissions().mode() & 0o111;
        assert_eq!(execute("scripts/notes.sh"), 0o111, "an executable skill file stopped running");
        assert_eq!(execute("references/guide.txt"), 0);
    }
    assert_eq!(list(&mut w, workspace).await.len(), 1);
    let after = asked.lock().unwrap().len();
    assert_eq!(w.act_as(id, add(selected.clone())).await, Outcome::Ok);
    let requests = asked.lock().unwrap().clone();
    assert_eq!(requests.len(), after, "the same choice fetched it twice");
    assert_eq!(
        &requests[count..],
        [
            format!("trees/{}?recursive=1", selected.tree),
            format!("{}/writing/notes/SKILL.md", selected.commit),
            format!("{}/writing/notes/references/guide.txt", selected.commit),
            format!("{}/writing/notes/scripts/notes.sh", selected.commit)
        ]
    );
    assert!(!work.join(".agents/skills/escape").exists());
    assert!(!requests.iter().any(|s| s.starts_with("blobs/")), "one API call per file");
    assert!(!home.join(".agents").exists());
    site.abort();
    assert!(site.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn losing_the_receipt_after_the_folder_lands_does_not_turn_a_save_into_a_clash() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let mut engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    let workspace = w.thing(thread).workspace;
    let item = w.say(thread, "Group the notes by day.").await;
    w.ended(thread, 1).await;
    let choice = keep(workspace, thread, vec![item], "daily-notes");
    let id = ActId::new();
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    db.execute_batch("CREATE TRIGGER cut BEFORE INSERT ON acts BEGIN SELECT RAISE(ABORT, 'no receipt yet'); END;")
        .unwrap();
    w.send(Up::Do(Do { id, act: choice.clone() }));
    w.until("attempt to save a receipt", |w| w.done.iter().any(|(a, _)| *a == id)).await;
    let file = home.join("work").join(workspace.to_string()).join(".agents/skills/daily-notes/SKILL.md");
    let before = fs::read(&file).unwrap();
    let count = || db.query_row("SELECT COUNT(*) FROM acts WHERE id = ?", [id.0], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(), 0);
    db.execute_batch("DROP TRIGGER cut;").unwrap();
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(home);
    assert_eq!(w.act_as(id, choice.clone()).await, Outcome::Ok);
    assert_eq!(count(), 1);
    assert_eq!(w.act_as(id, choice.clone()).await, Outcome::Ok);
    assert_eq!(w.no(choice).await, NoCode::Clash, "a new action cannot take an existing folder");
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(count(), 1);
}

#[tokio::test]
async fn one_unreadable_skill_never_stops_a_turn_or_hides_the_others() {
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    write(home, "notes", NOTES);
    let path = write(home, "locked", "---\nname: later\ndescription: Wait.\n---\nCome back.\n");
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        let previous = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        previous
    };
    #[cfg(windows)]
    let locked = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::File::options().read(true).share_mode(0).open(&path).unwrap()
    };
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let thread = w.thread().await;
    let workspace = w.thing(thread).workspace;
    w.say(thread, "say All done.").await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["All done."]);
    let offers: Vec<_> = desk::told(home).into_iter().filter(|s| s.starts_with("skill ")).collect();
    assert_eq!(offers, ["skill notes"]);
    let rows = list(&mut w, workspace).await;
    let locked_row = rows.iter().find(|s| s.id == SkillId::Home("locked".into())).expect("unreadable row");
    assert_eq!(serde_json::to_value(locked_row).unwrap()["notice"], "unreadable");
    assert_eq!(rows.len(), 2);
    #[cfg(unix)]
    fs::set_permissions(&path, permissions).unwrap();
    #[cfg(windows)]
    drop(locked);
    let usable = list(&mut w, workspace).await;
    assert_eq!(usable.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["later", "notes"]);
}

#[cfg(unix)]
#[tokio::test]
async fn links_in_either_claude_folder_are_recognized_by_target_and_not_by_name() {
    use std::os::unix::fs::symlink;
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let work = home.join("workshop");
    let global = write(home, "notes", NOTES);
    let local = write(&work, "writing/notes", LOCAL);
    let extra = write(&work, "other", NOTES);
    for (base, file) in [(home, &global), (work.as_path(), &local)] {
        let native = base.join(".claude/skills");
        fs::create_dir_all(&native).unwrap();
        symlink(file.parent().unwrap(), native.join("alias")).unwrap();
        symlink(base.join("missing"), native.join("dangling")).unwrap();
    }
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let workspace = project(&mut w, &work).await;
    let found = list(&mut w, workspace).await;
    assert_eq!(found.len(), 3);
    for skill in found {
        let already = skill.id != SkillId::Project("other".into());
        let notice = serde_json::to_value(&skill).unwrap()["notice"].clone();
        assert_eq!(notice == "claude", already, "{:?}", skill.id);
        assert!(skill.switchable());
    }
    assert_eq!(fs::read_to_string(extra).unwrap(), NOTES);
    assert_eq!(fs::read_to_string(global).unwrap(), NOTES);
    assert_eq!(fs::read_to_string(local).unwrap(), LOCAL);
}

#[tokio::test]
async fn a_busy_site_says_when_to_come_back_without_asking_for_a_different_link() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let data = tempfile::tempdir().unwrap();
    let home = data.path();
    let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
    fs::write(home.join("skill-port"), site.local_addr().unwrap().port().to_string()).unwrap();
    let serve = tokio::spawn(async move {
        for (status, header) in [
            ("403 Forbidden", "X-RateLimit-Reset: 1893456000"),
            ("429 Too Many Requests", "Retry-After: 37"),
            ("429 Too Many Requests", ""),
        ] {
            let (mut client, _) = site.accept().await.unwrap();
            let mut data = [0_u8; 2048];
            let read = client.read(&mut data).await.unwrap();
            assert!(data[..read].starts_with(b"GET /repos/example/recipes/"));
            let response = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n{header}\r\n\r\n");
            client.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let _engine = Engine::start(home);
    let mut w = Window::open(home);
    let project = w.workspace().await;
    for why in ["1 Jan 2030 at 00:00 UTC", "37 seconds", "later"] {
        let answer = preview(&mut w, project, "https://github.com/example/recipes").await.unwrap_err();
        assert_eq!(answer.code, NoCode::Failed);
        assert!(answer.words.contains("GitHub") && answer.words.contains(why), "{}", answer.words);
    }
    serve.await.unwrap();
}
