//! Where the list says that an agent works: where it changes files and runs commands, which need not be its project.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use std::{fs, path::Path};

/// A folder in "Documents" that git keeps, as an agent writes it.
fn kept(room: &Path, name: &str) -> String {
    let folder = nova_model::files::real(room).unwrap().join("Documents").join(name);
    fs::create_dir_all(folder.join(".git")).unwrap();
    fs::create_dir_all(folder.join("src")).unwrap();
    folder.to_string_lossy().replace('\\', "/")
}

async fn thread(w: &mut Window, folder: Option<String>) -> ThingId {
    let (workspace, id) = (WorkspaceId::new(), ThingId::new());
    let name = if folder.is_some() { "Shop" } else { "Home" }.into();
    w.ok(Act::MakeWorkspace { id: workspace, name, folder }).await;
    w.ok(Act::Make { id, workspace, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None }).await;
    w.look_at(id).await;
    id
}

/// Says it, and gives the folder that the list knows then.
async fn after(w: &mut Window, thing: ThingId, script: &str) -> Option<String> {
    let ends = w.ends(thing).len();
    w.say(thing, script).await;
    w.ended(thing, ends + 1).await;
    w.thing(thing).works.as_ref().map(|it| it.replace('\\', "/"))
}

/// The owner's fault of 24 December: it worked in a repository in Documents all morning, and the list named no folder.
#[tokio::test]
async fn a_session_without_a_project_says_in_which_repository_its_agent_works() {
    let room = tempfile::tempdir().unwrap();
    let (app, other) = (kept(room.path(), "app"), kept(room.path(), "other"));
    let nova = room.path().join("nova");
    let mut engine = Engine::start(&nova);
    let mut w = Window::open(&nova);
    let thing = thread(&mut w, None).await;
    assert_eq!(after(&mut w, thing, "ran cargo check").await, None, "a folder of Nova's own is no place to name");
    // The top folder, also from deep in it, and for a file that no folder of its own was named for.
    assert_eq!(after(&mut w, thing, &format!("edit {app}/src/pay.ts one")).await, Some(app.clone()));
    // The newest counts. It has nothing better to say, so one command is enough.
    assert_eq!(after(&mut w, thing, &format!("ran cd \"{other}/src\" && ls")).await, Some(other.clone()));
    // What says nothing of a place changes nothing, and neither does a folder that git does not keep.
    let loose = nova_model::files::real(room.path()).unwrap().to_string_lossy().replace('\\', "/");
    assert_eq!(after(&mut w, thing, &format!("ran cargo test\nedit {loose}/notes.txt one")).await, Some(other.clone()));
    engine.kill_and_start();
    w.until("it is back", |w| w.thing(thing).works.is_some()).await;
    assert_eq!(after(&mut w, thing, &format!("ran git -C {app} status")).await, Some(app));
}

/// One look somewhere else moves nothing: it says so after a second command there, or the first file that it changed there.
#[tokio::test]
async fn a_session_with_a_project_names_another_folder_only_when_its_agent_works_there() {
    let room = tempfile::tempdir().unwrap();
    let (app, shop) = (kept(room.path(), "app"), kept(room.path(), "shop"));
    let nova = room.path().join("nova");
    let _engine = Engine::start(&nova);
    let mut w = Window::open(&nova);
    let thing = thread(&mut w, Some(shop.clone())).await;
    assert_eq!(after(&mut w, thing, &format!("ran cd {app} && ls")).await, None);
    assert_eq!(after(&mut w, thing, &format!("ran cargo test\nran cd {app}/src && ls")).await, None);
    assert_eq!(after(&mut w, thing, &format!("ran git -C {app} diff")).await, Some(app.clone()));
    assert_eq!(after(&mut w, thing, "ran cargo test\nran cargo check").await, None, "it is back in its project");
    assert_eq!(after(&mut w, thing, &format!("edit {app}/src/pay.ts one")).await, Some(app));
    assert_eq!(after(&mut w, thing, "edit src/pay.ts one").await, None);
    // A folder in it is still its project, and so is one that is reached from there by the way back.
    assert_eq!(after(&mut w, thing, "ran cd src && ls\nran cd ../shop/src && cat pay.ts").await, None);
}

/// Two sessions in two repositories, and each says its own branch: when it is opened, and when a command has changed it.
#[tokio::test]
async fn a_session_says_which_branch_lies_where_it_works() {
    let room = tempfile::tempdir().unwrap();
    let (app, shop) = (kept(room.path(), "app"), kept(room.path(), "shop"));
    let lies = |git: &str, what: &str| fs::write(Path::new(git).join("HEAD"), what).unwrap();
    lies(&format!("{app}/.git"), "ref: refs/heads/fix/pay\n");
    // A second checkout of a repository has a file there that says where its things are.
    fs::remove_dir(Path::new(&shop).join(".git")).unwrap();
    fs::write(Path::new(&shop).join(".git"), "gitdir: ../app/.git/worktrees/shop\n").unwrap();
    let second = format!("{app}/.git/worktrees/shop");
    fs::create_dir_all(&second).unwrap();
    lies(&second, "ref: refs/heads/main\n");
    let nova = room.path().join("nova");
    let _engine = Engine::start(&nova);
    let mut w = Window::open(&nova);
    let is = |w: &Window, thing| w.thing(thing).branch.clone();
    let (one, two, none) = (
        thread(&mut w, Some(format!("{app}/src"))).await,
        thread(&mut w, Some(shop.clone())).await,
        thread(&mut w, None).await,
    );
    w.until("both say it", |w| is(w, one).as_deref() == Some("fix/pay") && is(w, two).as_deref() == Some("main")).await;
    lies(&format!("{app}/.git"), "ref: refs/heads/later\n");
    after(&mut w, one, "ran git switch later").await;
    w.until("the new one", |w| is(w, one).as_deref() == Some("later")).await;
    assert_eq!((is(&w, two).as_deref(), is(&w, none)), (Some("main"), None), "that is none of the others");
    // It goes to work in another folder, and with it goes the branch.
    after(&mut w, two, &format!("edit {app}/src/pay.ts one")).await;
    w.until("that of the other folder", |w| is(w, two).as_deref() == Some("later")).await;
    // A commit that lies there without a branch has no name.
    lies(&format!("{app}/.git"), "0123456789012345678901234567890123456789\n");
    after(&mut w, one, "ran git switch --detach").await;
    w.until("no branch", |w| is(w, one).is_none()).await;
}
