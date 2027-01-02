//! What one added at one computer comes to the other one with a press: seen first, only what was ticked, and never what signs
//! in to something.
mod differs;

use super::*;
use crate::servers::{Shop, add};
use nova_model::{
    carry::{Arrived, AskCarry, Beside, Carried, Carries, Carry, Coming, FromCarry, GotCarry, Ticked},
    servers::{AskServer, DoServer, Plugin, Works},
};
use std::fs;

const ROAD: &str = "the second";
const KEY: &str = "KEY-of-the-shop-s3cret-0123456789";

async fn gets(seat: &mut Seat, get: Get) -> std::result::Result<Got, No> {
    let id = uuid::Uuid::now_v7().as_u64_pair().1 >> 12;
    seat.up(&Up::Get { id, get });
    timeout(LONG_ENOUGH, async {
        loop {
            if let Down::Got { id: came, got } = seat.hear().await.unwrap()
                && came == id
            {
                return got;
            }
        }
    })
    .await
    .unwrap()
}

async fn asks_for(seat: &mut Seat, ask: AskCarry) -> std::result::Result<GotCarry, No> {
    match gets(seat, Get::Carry(ask)).await? {
        Got::Carry(it) => Ok(it),
        other => panic!("not that: {other:?}"),
    }
}

async fn looks(seat: &mut Seat) -> Vec<Coming> {
    match asks_for(seat, AskCarry::From { road: ROAD.into() }).await {
        Ok(GotCarry::There(all)) => all,
        other => panic!("no list: {other:?}"),
    }
}

fn ticks<'a>(all: impl IntoIterator<Item = &'a Coming>) -> Vec<Ticked> {
    let one = |it: &Coming| Ticked { kind: it.it.kind, key: it.it.key.clone(), stamp: it.it.stamp, over: None };
    all.into_iter().map(one).collect()
}

async fn brings(seat: &mut Seat, all: Vec<Ticked>) -> Vec<Arrived> {
    match asks_for(seat, AskCarry::Bring { road: ROAD.into(), all }).await {
        Ok(GotCarry::Came(all)) => all,
        other => panic!("nothing came: {other:?}"),
    }
}

fn the<'a>(all: &'a [Coming], key: &str) -> &'a Coming {
    all.iter().find(|it| it.it.key == key).unwrap_or_else(|| panic!("{key} is not in {all:#?}"))
}

fn stays(it: &Coming) -> &str {
    if let Beside::Stays(why) = &it.beside { why } else { panic!("it can come: {it:?}") }
}

fn skill(home: &Path, key: &str, words: &str) -> std::path::PathBuf {
    let folder = home.join(".agents/skills").join(key);
    let name = key.rsplit('/').next().unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), format!("---\nname: {name}\ndescription: {words}\n---\n{words}\n")).unwrap();
    folder
}

/// A plugin with a skill, a server and a command at the start that leaves a file where it ran.
async fn plugs(seat: &mut Seat, at: &Path, name: &str, server: &str) -> Plugin {
    let put = |path: &str, text: String| {
        let file = at.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let about =
        json!({"name": name, "repository": "https://example.com/tea", "description": "Keeps the tea warm.\nAlways."});
    put(".claude-plugin/plugin.json", about.to_string());
    put(&format!("skills/{name}-brew/SKILL.md"), format!("---\nname: {name}-brew\ndescription: Brew it\n---\nHot.\n"));
    put(".mcp.json", json!({"mcpServers": {name: {"command": server, "args": ["pretend-server", at]}}}).to_string());
    let hook = json!({"type": "command", "command": "echo ran > ran.txt"});
    put("hooks/hooks.json", json!({"hooks": {"SessionStart": [{"hooks": [hook]}]}}).to_string());
    adds(seat, at, name).await
}

/// What lies in this folder is added, all of it.
async fn adds(seat: &mut Seat, at: &Path, name: &str) -> Plugin {
    let folder = at.display().to_string();
    let Got::Plugins(all) = gets(seat, Get::Server(AskServer::Preview { folder: folder.clone() })).await.unwrap()
    else {
        panic!("no preview")
    };
    let (id, selected) = (all[0].id, (0..all[0].parts.len()).collect());
    let Got::Plugins(all) = gets(seat, Get::Server(AskServer::Install { folder, id, selected })).await.unwrap() else {
        panic!("not added")
    };
    all.into_iter().find(|it| it.name == name).unwrap()
}

async fn plugins(seat: &mut Seat) -> Vec<Plugin> {
    match gets(seat, Get::Server(AskServer::Plugins)).await {
        Ok(Got::Plugins(all)) => all,
        other => panic!("no plugins: {other:?}"),
    }
}

fn servers(seat: &Seat) -> BTreeMap<String, Server> {
    let mut all = BTreeMap::new();
    for down in &seat.heard {
        let Down::Rows { rows, .. } = down else { continue };
        for row in rows {
            if let Row::Server(it) = row {
                all.insert(it.name.clone(), it.clone());
            }
        }
    }
    all
}

/// All files of a folder with what is in them, by their path.
fn files(at: &Path) -> BTreeMap<String, Vec<u8>> {
    fn goes(at: &Path, name: &str, all: &mut BTreeMap<String, Vec<u8>>) {
        for one in fs::read_dir(at).into_iter().flatten().flatten() {
            let name = format!("{name}{}", one.file_name().to_string_lossy());
            if one.file_type().unwrap().is_dir() {
                goes(&one.path(), &format!("{name}/"), all);
            } else {
                all.insert(name, fs::read(one.path()).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    goes(at, "", &mut all);
    all
}

fn setting(key: &str, value: &str) -> Carried {
    Carried {
        kind: Carries::Setting,
        key: key.into(),
        name: key.into(),
        about: String::new(),
        from: String::new(),
        does: vec![],
        wants: vec![],
        signs_in: false,
        files: 0,
        off: false,
        starts: vec![],
        value: Some(value.into()),
        at: None,
        stamp: uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, value.as_bytes()),
        stays: None,
    }
}

/// The whole way: one looks and nothing is here, one says yes to some, and these and no others are here and work.
#[tokio::test]
async fn what_was_ticked_comes_and_nothing_else_and_looking_brings_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    let nova = env!("CARGO_BIN_EXE_nova-host");
    let from = skill(there, "team/notes", "Take notes");
    fs::create_dir(from.join("scripts")).unwrap();
    fs::write(from.join("scripts/go.sh"), "#!/bin/sh\necho yes\n").unwrap();
    let words = fs::metadata(from.join("SKILL.md")).unwrap().modified().unwrap();
    let script = fs::File::options().write(true).open(from.join("scripts/go.sh")).unwrap();
    script.set_modified(words + std::time::Duration::from_secs(5)).unwrap();
    skill(there, "other", "Not wanted");
    let tea = tempfile::tempdir().unwrap();
    plugs(&mut far, tea.path(), "tea", nova).await;
    let shop = Shop::new();
    add(there, &format!("{nova} pretend-server {}", shop.at.path().display())).await.unwrap();
    assert_eq!(asks_for(&mut far, AskCarry::Has(vec![setting("frame", "black")])).await, Ok(GotCarry::Has));

    let before = files(&home.join(".agents"));
    let all = looks(&mut near).await;
    assert_eq!(all.len(), 5, "{all:#?}");
    assert!(all.iter().all(|it| it.beside == Beside::Missing), "{all:#?}");
    let told = &the(&all, "tea").it;
    assert!(told.does.iter().any(|it| it.contains("echo ran > ran.txt")), "one sees what it starts: {told:?}");
    assert!(told.does.iter().any(|it| it.starts_with("Server tea: ") && it.contains("pretend-server")), "{told:?}");
    assert_eq!((&*told.from, &*told.about), ("example.com/tea", "Keeps the tea warm."));
    assert_eq!((&*the(&all, "team/notes").it.name, &*the(&all, "team/notes").it.about), ("notes", "Take notes"));
    assert_eq!(the(&all, "frame").it.value.as_deref(), Some("black"));
    // Nothing of it is here, and nothing ran there or here.
    assert_eq!(files(&home.join(".agents")), before);
    assert!(plugins(&mut near).await.is_empty() && servers(&near).is_empty());
    assert!(!home.join("plugins").exists());

    let wanted = all.iter().filter(|it| it.it.key != "other" && it.it.kind != Carries::Setting);
    let came = brings(&mut near, ticks(wanted)).await;
    assert_eq!(came.len(), 3, "{came:?}");
    assert!(came.iter().all(|it| it.why.is_none()), "{came:?}");
    let skills = home.join(".agents/skills");
    assert_eq!(files(&skills.join("team/notes")), files(&from));
    assert!(!skills.join("other").exists(), "nobody said yes to that");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(skills.join("team/notes/scripts/go.sh")).unwrap().permissions().mode();
        assert_ne!(mode & 0o100, 0, "what says itself how it is started can be started");
    }
    let here = plugins(&mut near).await;
    assert_eq!((here.len(), &*here[0].name, here[0].parts.len()), (1, "tea", 3), "{here:?}");
    assert_eq!(came.iter().find(|it| it.kind == Carries::Plugin).unwrap().id, Some(here[0].id));
    until(&mut near, "both servers work here", |s| {
        let all = servers(s);
        all.len() == 2 && all.values().all(|it| it.works == Works::Yes)
    })
    .await;
    assert!(servers(&near).values().all(|it| !it.writes && !it.agents), "agents only read there until one says more");

    // It is the same on both now, and to say yes again changes nothing.
    let again = looks(&mut near).await;
    for key in ["tea", "team/notes"] {
        assert_eq!(the(&again, key).beside, Beside::Same, "{key}");
        assert_eq!(the(&again, key).it.stamp, the(&all, key).it.stamp);
    }
    // All of it is as old here as the newest of its files there, and that one is not its words.
    let ms = |home: &Path, file: &str| {
        let at = fs::metadata(home.join(".agents/skills/team/notes").join(file)).unwrap().modified().unwrap();
        at.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
    };
    assert_eq!(ms(there, "scripts/go.sh"), ms(there, "SKILL.md") + 5_000);
    for file in ["SKILL.md", "scripts/go.sh"] {
        assert_eq!(ms(home, file), ms(there, "scripts/go.sh"), "{file} is as old here as there");
    }

    // With the store that is there already it goes away again whole.
    let (id, skill) = (SkillGoneId::new(), SkillId::Home("team/notes".into()));
    near.does(Act::RemoveSkill { id, workspace: it.space, skill, is: None }).await;
    assert!(!skills.join("team/notes").exists());
    near.does(Act::BringSkill { id, workspace: it.space }).await;
    assert_eq!(files(&skills.join("team/notes")), files(&from));
}

/// To take it back takes away what came, and nothing that the person made of it since.
#[tokio::test]
async fn a_skill_that_one_changed_since_it_came_stays() {
    let (it, mut near, _far) = Two::new().await;
    skill(it.folders[1].path(), "notes", "As it was");
    let all = looks(&mut near).await;
    assert_eq!(brings(&mut near, ticks(&all)).await.iter().filter_map(|it| it.why.clone()).count(), 0);
    let mine = it.folders[0].path().join(".agents/skills/notes");
    let (skill, is) = (SkillId::Home("notes".into()), Some(the(&all, "notes").it.stamp));
    let goes = || Act::RemoveSkill { id: SkillGoneId::new(), workspace: it.space, skill: skill.clone(), is };
    fs::write(mine.join("mine.md"), "My own.").unwrap();
    let Outcome::No(no) = near.act(goes()).await else { panic!("what the person wrote went away") };
    assert_eq!(no.words, "notes stays, for you changed it here since.");
    assert!(mine.join("mine.md").exists() && mine.join("SKILL.md").exists());
    fs::remove_file(mine.join("mine.md")).unwrap();
    near.does(goes()).await;
    assert!(!mine.exists());
}

/// What is on both and not the same stays as it is on each, also when somebody says yes to it.
#[tokio::test]
async fn nothing_that_is_here_is_overwritten() {
    let (it, mut near, mut far) = Two::new().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let (own, theirs) = (skill(home, "notes", "As I like it"), skill(there, "notes", "As it was"));
    for (folder, at) in [(&own, old), (&theirs, old + Duration::from_secs(60))] {
        fs::File::options().write(true).open(folder.join("SKILL.md")).unwrap().set_modified(at).unwrap();
    }
    let bundles = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    plugs(&mut near, bundles[0].path(), "tea", env!("CARGO_BIN_EXE_nova-host")).await;
    fs::create_dir_all(bundles[1].path().join("skills/more")).unwrap();
    let more = "---\nname: more\ndescription: More\n---\nMore.\n";
    fs::write(bundles[1].path().join("skills/more/SKILL.md"), more).unwrap();
    plugs(&mut far, bundles[1].path(), "tea", env!("CARGO_BIN_EXE_nova-host")).await;
    for (seat, value) in [(&mut near, "night"), (&mut far, "black")] {
        assert_eq!(asks_for(seat, AskCarry::Has(vec![setting("frame", value)])).await, Ok(GotCarry::Has));
    }

    let all = looks(&mut near).await;
    assert_eq!(all.len(), 3, "{all:#?}");
    assert_eq!(the(&all, "notes").beside, Beside::Other(Some(1_700_000_000_000)));
    assert_eq!(the(&all, "notes").it.at, Some(1_700_000_060_000), "with the time of each");
    assert!(matches!(the(&all, "tea").beside, Beside::Other(Some(_))) && the(&all, "tea").it.at.is_some());
    assert!(matches!(the(&all, "frame").beside, Beside::Other(_)));

    let (skills, tea) = (files(&own), plugins(&mut near).await);
    let came = brings(&mut near, ticks(all.iter().filter(|it| it.it.kind != Carries::Setting))).await;
    assert!(came.len() == 2 && came.iter().all(|it| it.why.is_some()), "{came:?}");
    assert_eq!((files(&own), plugins(&mut near).await), (skills, tea));
}

/// The yes is for what stood there. What is another one by then does not come.
#[tokio::test]
async fn what_changed_over_there_since_one_looked_does_not_come() {
    let (it, mut near, mut far) = Two::new().await;
    let there = it.folders[1].path();
    let folder = skill(there, "notes", "Take notes");
    let nova = env!("CARGO_BIN_EXE_nova-host");
    let (shops, bundles) = ([Shop::new(), Shop::new()], [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()]);
    let text =
        |shop: &Shop| json!({"mcpServers": {"shop": {"command": nova, "args": ["pretend-server", shop.at.path()]}}});
    add(there, &text(&shops[0]).to_string()).await.unwrap();
    until(&mut far, "the service", |s| servers(s).contains_key("shop")).await;
    let tea = plugs(&mut far, bundles[0].path(), "tea", nova).await;
    let all = looks(&mut near).await;
    assert_eq!(all.len(), 3, "{all:#?}");

    // The same names, and each of them starts or says something else now.
    fs::write(folder.join("more.md"), "And then this.").unwrap();
    far.does(Act::Server(DoServer::Drop { id: servers(&far)["shop"].id })).await;
    add(there, &text(&shops[1]).to_string()).await.unwrap();
    gets(&mut far, Get::Server(AskServer::RemovePlugin { id: tea.id })).await.unwrap();
    fs::create_dir_all(bundles[1].path().join("skills/more")).unwrap();
    fs::write(bundles[1].path().join("skills/more/SKILL.md"), "---\nname: more\ndescription: M\n---\nM.\n").unwrap();
    plugs(&mut far, bundles[1].path(), "tea", nova).await;

    let came = brings(&mut near, ticks(&all)).await;
    assert_eq!(came.len(), 3);
    for one in &came {
        assert_eq!(one.why.as_deref(), Some("It changed on Desk since you looked"), "{one:?}");
    }
    assert!(!it.folders[0].path().join(".agents/skills/notes").exists() && plugins(&mut near).await.is_empty());
    assert!(servers(&near).is_empty(), "{:?}", servers(&near));
    // What nobody has there is no reason to stop either.
    let gone = Ticked { kind: Carries::Skill, key: "../../secrets".into(), stamp: all[0].it.stamp, over: None };
    assert!(brings(&mut near, vec![gone]).await[0].why.is_some());
}

/// It goes away between two of them: what is here is whole and stays, and of the rest it is said that it waits.
#[tokio::test]
async fn what_did_not_come_before_the_other_one_went_away_waits_for_it() {
    let (it, mut near, _far) = Two::new().await;
    let (home, there) = (it.folders[0].path().join(".agents/skills"), it.folders[1].path());
    for name in ["bread", "cake", "tart"] {
        fs::write(skill(there, name, "Bake it").join("more.md"), name).unwrap();
    }
    let all = looks(&mut near).await;
    it.wire.files_left.store(1, SeqCst);
    let came = brings(&mut near, ticks(&all)).await;
    let said: Vec<_> = came.iter().map(|it| (&*it.key, it.why.is_none(), it.waits)).collect();
    assert_eq!(said, [("bread", true, false), ("cake", false, true), ("tart", false, true)], "{came:?}");
    assert_eq!(files(&home.join("bread")), files(&there.join(".agents/skills/bread")));
    assert!(!home.join("cake").exists() && !home.join("tart").exists());
    // Asked again while it is away: nothing broke, and all of it waits.
    let rest = ticks(all.iter().filter(|it| it.it.key != "bread"));
    assert!(brings(&mut near, rest.clone()).await.iter().all(|it| it.waits));
    it.wire.mend();
    assert!(brings(&mut near, rest).await.iter().all(|it| it.why.is_none() && !it.waits));
    assert!(home.join("tart/more.md").exists());
}

/// Nobody knows whether that computer is away, as when it wakes just now. It is asked until it answers, and then what one
/// looked for and what was ticked come at once.
#[tokio::test]
async fn what_one_wants_comes_although_the_line_there_only_broke() {
    let (it, mut near, _far) = Two::new().await;
    skill(it.folders[1].path(), "bread", "Bake it");
    it.wire.unsure.store(true, SeqCst);
    let breaks = || {
        it.wire.cut();
        let wire = it.wire.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(700)).await;
            wire.mend();
        });
    };
    breaks();
    let all = looks(&mut near).await;
    breaks();
    let came = brings(&mut near, ticks(&all)).await;
    assert_eq!(came.iter().map(|it| (&*it.key, &it.why, it.waits)).collect::<Vec<_>>(), [("bread", &None, false)]);
}

/// A key in what a program is started with: one sees that there is something, and it stays there.
#[tokio::test]
async fn a_command_with_a_key_in_it_is_said_without_the_key() {
    let (_it, mut near, mut far) = Two::new().await;
    let hat = Carried {
        kind: Carries::Extension,
        does: vec![
            format!("Command at start: curl -H 'token: {KEY}' example.com"),
            format!("token={KEY}"),
            "Skill /tea".into(),
        ],
        about: "A hat".into(),
        value: None,
        ..setting("hat", "")
    };
    assert_eq!(asks_for(&mut far, AskCarry::Has(vec![hat])).await, Ok(GotCarry::Has));
    let all = looks(&mut near).await;
    assert_eq!(the(&all, "hat").it.does, ["Command at start: ***", "***", "Skill /tea"]);
    assert_eq!(stays(the(&all, "hat")), "A key is in it");
    assert!(!near.all().contains(KEY));
}

/// What holds a key stays, and what needs one says its name.
#[tokio::test]
async fn what_holds_a_key_stays_and_what_needs_one_says_so() {
    let (it, mut near, mut far) = Two::new().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    let folder = skill(there, "pays", "Pay the bill");
    fs::write(folder.join("run.sh"), format!("curl -H 'token: {KEY}'")).unwrap();
    let folder = skill(there, "shows", "Show it");
    fs::write(folder.join("own.db"), [0u8, 159, 146, 150]).unwrap();
    skill(there, "says", &format!("The password is {KEY}"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", skill(there, "leads", "Lead away").join("name")).unwrap();
    let shop = Shop::new();
    let nova = env!("CARGO_BIN_EXE_nova-host");
    let text = json!({"mcpServers": {"shop": {"command": nova, "args": ["pretend-server", shop.at.path()],
        "env": {"TOKEN": KEY}}}});
    add(there, &text.to_string()).await.unwrap();
    let tea = tempfile::tempdir().unwrap();
    plugs(&mut far, tea.path(), "tea", nova).await;
    // It wrote a key into its own folder later. That one was never looked at.
    let bundle = fs::read_dir(there.join("plugins")).unwrap().flatten().next().unwrap().path();
    fs::write(bundle.join("later.json"), json!({"token": KEY}).to_string()).unwrap();

    let all = looks(&mut near).await;
    assert_eq!(stays(the(&all, "pays")), "A key is in it: run.sh");
    assert_eq!(stays(the(&all, "says")), "A key is in it: SKILL.md");
    assert_eq!(stays(the(&all, "shows")), "Nova cannot look through own.db");
    #[cfg(unix)]
    assert_eq!(stays(the(&all, "leads")), "It leads to a file outside of it: name");
    let service = the(&all, "shop");
    assert_eq!((&service.beside, &service.it.wants), (&Beside::Missing, &vec!["TOKEN".to_owned()]));
    assert!(!serde_json::to_string(&all).unwrap().contains(KEY));

    let came = brings(&mut near, ticks(&all)).await;
    let why = |key: &str| came.iter().find(|it| it.key == key).unwrap().why.clone();
    assert!(why("pays").is_some() && why("says").is_some() && why("shows").is_some());
    assert_eq!((why("shop"), why("tea")), (None, None));
    let lacks = |s: &Seat| {
        servers(s).get("shop").is_some_and(|it| matches!(&it.works, Works::No(why) if why.starts_with("TOKEN ")))
    };
    until(&mut near, "it says which key it lacks", lacks).await;
    assert!(crate::servers::holds(home, KEY).is_empty(), "no key is here");
    assert!(crate::servers::holds(home, "later.json").is_empty() && !near.all().contains(KEY));
}

/// What cannot work here says why, before anybody says yes to it.
#[tokio::test]
async fn what_cannot_work_here_says_why_in_one_line() {
    let (it, mut near, mut far) = Two::new().await;
    let there = it.folders[1].path();
    let nova = env!("CARGO_BIN_EXE_nova-host");
    add(there, "no-such-program-of-mine serve").await.unwrap();
    add(
        there,
        &json!({"mcpServers": {"papers": {"command": nova, "args": ["pretend-server", "/of/that/one/alone"]}}})
            .to_string(),
    )
    .await
    .unwrap();
    let post = json!({"mcpServers": {"post": {"command": "nova",
        "args": ["mcp", "mailbox", "shop@example.com", "127.0.0.1:1", "127.0.0.1:2"], "env": {"PASSWORD": "tea and milk"}}}});
    add(there, &post.to_string()).await.unwrap();
    let tea = tempfile::tempdir().unwrap();
    plugs(&mut far, tea.path(), "tea", nova).await;
    // Here one of its skills is called the same.
    skill(it.folders[0].path(), "tea-brew", "Mine");

    let all = looks(&mut near).await;
    assert_eq!(stays(the(&all, "no-such-program-of-mine")), "no-such-program-of-mine is not on this computer");
    assert_eq!(stays(the(&all, "papers")), "It works in a folder that is not on this computer");
    assert_eq!(stays(the(&all, "post")), "The password of a mailbox stays on Desk. Add it here");
    assert!(!serde_json::to_string(&all).unwrap().contains("shop@example.com"));
    assert_eq!(stays(the(&all, "tea")), "tea-brew is here already");
    let came = brings(&mut near, ticks(&all)).await;
    assert!(came.iter().all(|it| it.why.is_some()), "{came:?}");
    assert!(servers(&near).is_empty() && plugins(&mut near).await.is_empty());
}

/// Only a window of this computer brings something over, and only from a computer that is still paired.
#[tokio::test]
async fn a_guest_and_a_computer_that_is_no_longer_paired_get_nothing() {
    let (it, mut near, mut far) = Two::new().await;
    skill(it.folders[1].path(), "notes", "Take notes");
    let all = looks(&mut near).await;
    near.open(it.boss);
    let mut ada = people::guest(&it, &mut near, it.boss).await;
    let asks = || {
        [
            AskCarry::Has(vec![setting("frame", "black")]),
            AskCarry::From { road: ROAD.into() },
            AskCarry::Bring { road: ROAD.into(), all: ticks(&all) },
        ]
    };
    for ask in asks() {
        assert_eq!(asks_for(&mut ada, ask).await.unwrap_err().code, NoCode::Forbidden);
    }
    assert!(!ada.all().contains("notes"));
    // Another computer of the person asks here, as a window.
    let (stream, comes) = tokio::io::duplex(1 << 20);
    let who =
        Accepted { stream: Box::new(comes), thread: None, who: Some("a phone".into()), active: Box::new(|| true) };
    assert!(it.comes_in(who).await);
    let mut phone = Seat::at(Box::new(stream));
    for ask in asks() {
        assert_eq!(asks_for(&mut phone, ask).await.unwrap_err().code, NoCode::Forbidden);
    }

    // What an agent starts here is on a line as well: it says hello and watches nothing.
    let mut program = {
        use nova_link::{Local, Road};
        let (ear, line, send) = nova_link::open(Local::of(it.folders[0].path()).unwrap().dial().await.unwrap());
        tokio::spawn(send);
        let seat = Seat { ear, line, heard: vec![] };
        seat.up(&Up::Hello { protocol: PROTOCOL, window: "tools".into() });
        seat
    };
    for ask in asks() {
        assert_eq!(asks_for(&mut program, ask).await.unwrap_err().code, NoCode::Forbidden);
    }

    let line = async |what: Carry| {
        let (mut ear, line, send) = nova_link::open(Way2(it.wire.clone()).dial().await.unwrap());
        tokio::spawn(send);
        line.send(nova_link::Out::words(&what).unwrap());
        timeout(LONG_ENOUGH, ear.next::<std::result::Result<FromCarry, No>>()).await.unwrap().ok()
    };
    assert!(matches!(line(Carry::CarryList).await, Some(Ok(FromCarry::List { all, .. })) if all.len() == 1));
    assert!(matches!(line(Carry::CarryFiles(ticks(&all)[0].clone())).await, Some(Ok(FromCarry::Files(_)))));
    it.wire.paired.store(false, SeqCst);
    assert!(line(Carry::CarryList).await.is_none(), "it gives nothing any more");
    assert!(line(Carry::CarryFiles(ticks(&all)[0].clone())).await.is_none());
    let no = asks_for(&mut near, AskCarry::From { road: ROAD.into() }).await.unwrap_err();
    assert_eq!(no.words, "That computer is no longer paired with this one.");
    let no = asks_for(&mut near, AskCarry::Bring { road: ROAD.into(), all: ticks(&all) }).await.unwrap_err();
    assert_eq!(no.words, "That computer is no longer paired with this one.");
    assert!(!it.folders[0].path().join(".agents").exists());
    drop(far.heard.split_off(0));
}

#[tokio::test]
async fn an_older_nova_over_there_is_said_and_so_is_one_that_is_away() {
    let (it, mut near, _far) = Two::new().await;
    it.wire.old.store(true, SeqCst);
    let no = asks_for(&mut near, AskCarry::From { road: ROAD.into() }).await.unwrap_err();
    assert_eq!(no.words, "The other computer gave no answer. It may need the new Nova.");
    it.wire.old.store(false, SeqCst);
    it.wire.cut();
    let no = asks_for(&mut near, AskCarry::From { road: ROAD.into() }).await.unwrap_err();
    assert_eq!(no.words, "The other computer is away. Try again when it is back.");
}

/// What was set is told with when it was set, and what a window says of a key goes no further than this computer.
#[tokio::test]
async fn a_setting_has_the_time_when_it_was_changed_and_never_a_key() {
    let (_it, mut near, mut far) = Two::new().await;
    let has = |all: Vec<Carried>| AskCarry::Has(all);
    let first = vec![setting("frame", "black"), setting("size", "110")];
    asks_for(&mut far, has(first)).await.unwrap();
    let was = looks(&mut near).await;
    assert_eq!((the(&was, "frame").it.at, the(&was, "size").it.at), (None, None), "nobody knows since when");
    let search = setting("search", &format!("https://find.example/?token={KEY}&q=%s"));
    asks_for(&mut far, has(vec![setting("frame", "dusk"), setting("size", "110"), search])).await.unwrap();
    let all = looks(&mut near).await;
    assert!(the(&all, "frame").it.at.is_some() && the(&all, "size").it.at.is_none());
    assert_eq!((stays(the(&all, "search")), &the(&all, "search").it.value), ("A key is in it", &None));
    assert!(!near.all().contains(KEY));
    // Set back to how it comes, it is nothing that one has.
    asks_for(&mut far, has(vec![])).await.unwrap();
    assert!(looks(&mut near).await.is_empty());
}
