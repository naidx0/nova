//! Both computers have it and not the same: one of the two stays, by the word of the person, and the other one comes back.
use super::*;
use nova_model::carry::{Over, Stays, Swapped, Undone, Words};
use uuid::Uuid;

const NOVA: &str = env!("CARGO_BIN_EXE_nova-host");

/// The person says it of these, as they saw both.
fn says(stays: Stays, all: &[Coming]) -> Vec<Ticked> {
    let over = |it: &Coming| Over { here: it.here.as_ref().unwrap().stamp, stays };
    let one =
        |it: &Coming| Ticked { kind: it.it.kind, key: it.it.key.clone(), stamp: it.it.stamp, over: Some(over(it)) };
    all.iter().map(one).collect()
}

fn swaps(came: &[Arrived]) -> Vec<Uuid> {
    came.iter().map(|it| it.swap.unwrap_or_else(|| panic!("{it:?}"))).collect()
}

async fn undoes(seat: &mut Seat, here: Vec<Uuid>, there: Vec<Uuid>) -> Vec<Undone> {
    match asks_for(seat, AskCarry::Undo { road: ROAD.into(), here, there }).await {
        Ok(GotCarry::Undone(all)) => all,
        other => panic!("nothing came back: {other:?}"),
    }
}

/// What a window of this computer hears of it.
async fn swapped(seat: &mut Seat) -> Vec<Swapped> {
    match asks_for(seat, AskCarry::Swaps).await {
        Ok(GotCarry::Swaps(all)) => all,
        other => panic!("no list: {other:?}"),
    }
}

/// As a window does: what it is to set it sets, and says so.
async fn sets(seat: &mut Seat) -> Vec<(String, String)> {
    let all: Vec<_> = swapped(seat).await.into_iter().filter_map(|it| Some((it.id, it.key, it.sets?))).collect();
    for (_, key, to) in &all {
        asks_for(seat, AskCarry::Has(vec![setting(key, to)])).await.unwrap();
    }
    asks_for(seat, AskCarry::Set(all.iter().map(|it| it.0).collect())).await.unwrap();
    all.into_iter().map(|it| (it.1, it.2)).collect()
}

fn text(shop: &Shop, key: &str) -> String {
    let it = json!({"command": NOVA, "args": ["pretend-server", shop.at.path()], "env": {"TOKEN": key}});
    json!({"mcpServers": {"shop": it}}).to_string()
}

fn notes(home: &Path) -> String {
    fs::read_to_string(home.join(".agents/skills/notes/SKILL.md")).unwrap_or_default()
}

/// The newest word about a server, and nothing of one that went.
fn shop(seat: &Seat) -> Server {
    servers(seat)["shop"].clone()
}

struct Both {
    it: Two,
    near: Seat,
    far: Seat,
    _keeps: (Vec<Shop>, Vec<tempfile::TempDir>),
}

/// A skill, a plugin, a service with a key of its own, and a setting, each on both and another one.
async fn both() -> Both {
    let (it, mut near, mut far) = Two::new().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for (folder, words, at) in [(home, "As I like it", 0), (there, "As it is now", 86_400)] {
        let file = skill(folder, "notes", words).join("SKILL.md");
        let file = fs::File::options().write(true).open(file).unwrap();
        file.set_modified(old + Duration::from_secs(at)).unwrap();
    }
    let bundles = vec![tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    plugs(&mut near, bundles[0].path(), "tea", NOVA).await;
    fs::create_dir_all(bundles[1].path().join("skills/more")).unwrap();
    fs::write(bundles[1].path().join("skills/more/SKILL.md"), "---\nname: more\ndescription: M\n---\nM.\n").unwrap();
    plugs(&mut far, bundles[1].path(), "tea", NOVA).await;
    let shops = vec![Shop::new(), Shop::new()];
    add(home, &text(&shops[0], KEY)).await.unwrap();
    add(there, &text(&shops[1], "KEY-of-the-desk-s3cret-9876543210")).await.unwrap();
    for (seat, value) in [(&mut near, "night"), (&mut far, "black")] {
        asks_for(seat, AskCarry::Has(vec![setting("frame", value)])).await.unwrap();
        until(seat, "the service works", |s| servers(s).get("shop").is_some_and(|it| it.works == Works::Yes)).await;
    }
    Both { it, near, far, _keeps: (shops, bundles) }
}

fn args(it: &Server) -> String {
    serde_json::to_string(&it.reach).unwrap()
}

/// The one of the other computer comes, whole and without its key. The one that was here comes back with its own key, also
/// after this computer began again, and then nobody offers the two once more.
#[tokio::test]
async fn the_one_over_there_takes_the_place_and_the_one_from_here_comes_back() {
    let Both { mut it, mut near, mut far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let all = looks(&mut near).await;
    assert_eq!(all.len(), 4, "{all:#?}");
    assert!(all.iter().all(|it| it.here.is_some() && !it.decided), "{all:#?}");
    assert!(!serde_json::to_string(&all).unwrap().contains(KEY));
    assert_eq!(the(&all, "notes").here.as_ref().unwrap().at, Some(1_700_000_000_000));
    let (own, was) = (plugins(&mut near).await, args(&shop(&near)));
    let whole = files(&home.join(".agents/skills/notes"));

    let came = brings(&mut near, says(Stays::There, &all)).await;
    assert!(came.iter().all(|it| it.why.is_none()), "{came:?}");
    let ids = swaps(&came);
    assert!(notes(&home).contains("As it is now"));
    let now = plugins(&mut near).await;
    assert!(now.len() == 1 && now[0].id != own[0].id && now[0].parts.len() == 4, "{now:?}");
    let lacks = |s: &Seat| {
        let it = servers(s).remove("shop");
        it.is_some_and(|it| args(&it) != was && matches!(&it.works, Works::No(why) if why.starts_with("TOKEN ")))
    };
    until(&mut near, "the other service, which wants its key here", lacks).await;
    assert!(crate::servers::holds(&home, "KEY-of-the-desk").is_empty(), "no key goes along");
    // The other computer hears of it at once, also before a window has set it.
    assert_eq!(sets(&mut near).await, [("frame".to_owned(), "black".to_owned())]);
    let again = looks(&mut near).await;
    assert!(again.iter().all(|it| it.beside == Beside::Same), "{again:#?}");
    assert!(swapped(&mut near).await.iter().all(|it| it.by.is_none() && it.sets.is_none()));

    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    assert_eq!(swapped(&mut near).await.len(), 4);
    let back = undoes(&mut near, ids.clone(), vec![]).await;
    assert!(back.len() == 4 && back.iter().all(|it| it.why.is_none()), "{back:?}");
    assert_eq!(files(&home.join(".agents/skills/notes")), whole);
    assert_eq!(plugins(&mut near).await, own);
    let works = |s: &Seat| servers(s).get("shop").is_some_and(|it| args(it) == was && it.works == Works::Yes);
    until(&mut near, "its own service with its own key", works).await;
    assert_eq!(sets(&mut near).await, [("frame".to_owned(), "night".to_owned())]);
    assert!(swapped(&mut near).await.is_empty());
    // Once more changes nothing.
    assert!(undoes(&mut near, ids, vec![]).await.iter().all(|it| it.why.is_none()));
    assert!(notes(&home).contains("As I like it"));
    let after = looks(&mut near).await;
    assert!(after.len() == 4 && after.iter().all(|it| it.decided), "{after:#?}");
    drop(far.heard.split_off(0));
}

/// The one from here goes there over the same line, and that computer says from whom. Each of the two can take it back.
#[tokio::test]
async fn the_one_from_here_takes_the_place_over_there_and_each_of_them_can_take_it_back() {
    let Both { it, mut near, mut far, _keeps } = both().await;
    let there = it.folders[1].path().to_owned();
    let all = looks(&mut near).await;
    let was = args(&shop(&far));
    let came = brings(&mut near, says(Stays::Here, &all)).await;
    assert!(came.iter().all(|it| it.why.is_none()), "{came:?}");
    assert!(notes(&there).contains("As I like it"));
    assert!(crate::servers::holds(&there, KEY).is_empty() && !far.all().contains(KEY), "no key goes along");
    let said = swapped(&mut far).await;
    assert!(said.len() == 4 && said.iter().all(|it| it.by.as_deref() == Some("Laptop")), "{said:?}");
    assert_eq!(sets(&mut far).await, [("frame".to_owned(), "night".to_owned())]);
    assert!(swapped(&mut near).await.is_empty(), "nothing changed here");
    assert!(looks(&mut near).await.iter().all(|it| it.beside == Beside::Same));

    // The skill there, and the rest from here.
    let (notes_id, rest): (Vec<_>, Vec<_>) = came.into_iter().partition(|it| it.key == "notes");
    assert!(undoes(&mut far, swaps(&notes_id), vec![]).await.iter().all(|it| it.why.is_none()));
    assert!(notes(&there).contains("As it is now"));
    it.wire.cut();
    let away = undoes(&mut near, vec![], swaps(&rest)).await;
    assert!(away.len() == 3 && away.iter().all(|it| it.waits && it.why.is_some()), "{away:?}");
    it.wire.mend();
    let back = undoes(&mut near, vec![], swaps(&rest)).await;
    assert!(back.iter().all(|it| it.why.is_none()), "{back:?}");
    assert_eq!(sets(&mut far).await, [("frame".to_owned(), "black".to_owned())]);
    let works = |s: &Seat| servers(s).get("shop").is_some_and(|it| args(it) == was && it.works == Works::Yes);
    until(&mut far, "its own service with its own key", works).await;
    assert!(looks(&mut near).await.iter().all(|it| it.decided));
}

/// What changed since the person looked takes no place, on neither of the two. And nothing new gets there by this way.
#[tokio::test]
async fn what_changed_since_one_looked_stays_on_both() {
    let Both { it, mut near, far: _far, _keeps } = both().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    let all = looks(&mut near).await;
    let one = std::slice::from_ref(the(&all, "notes"));
    skill(there, "notes", "As it is later");
    for stays in [Stays::Here, Stays::There, Stays::Both] {
        let came = brings(&mut near, says(stays, one)).await;
        assert_eq!(came[0].why.as_deref(), Some("It changed on Desk since you looked"));
    }
    skill(there, "notes", "As it is now");
    skill(home, "notes", "As I like it later");
    for stays in [Stays::Here, Stays::There] {
        assert!(brings(&mut near, says(stays, one)).await[0].why.is_some(), "{stays:?}");
    }
    assert!(notes(home).contains("later") && notes(there).contains("As it is now"));
    // By hand, past the window: a skill that nobody has there.
    let put = {
        let mut it = one[0].it.clone();
        it.key = "new".into();
        Carry::CarryPut { computer: "Laptop".into(), over: it.stamp, it: Box::new(it), files: vec![] }
    };
    let (mut ear, line, send) = nova_link::open(Way2(it.wire.clone()).dial().await.unwrap());
    tokio::spawn(send);
    line.send(nova_link::Out::words(&put).unwrap());
    let no = timeout(LONG_ENOUGH, ear.next::<std::result::Result<FromCarry, No>>()).await.unwrap().unwrap();
    assert_eq!(no.err().unwrap().words, "It changed on Desk since you looked");
    assert!(!there.join(".agents/skills/new").exists());
}

/// Each keeps its own, and that stays said until one of the two is another one.
#[tokio::test]
async fn what_one_decided_is_not_offered_again_until_one_of_the_two_changes() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let all = looks(&mut near).await;
    let came = brings(&mut near, says(Stays::Both, &all)).await;
    assert!(came.iter().all(|it| it.why.is_none() && it.swap.is_none()), "{came:?}");
    assert!(notes(it.folders[0].path()).contains("As I like it"));
    it.ends(0);
    it.starts(0);
    let mut near = it.seat(0).await;
    assert!(looks(&mut near).await.iter().all(|it| it.here.is_some() && it.decided));
    skill(it.folders[1].path(), "notes", "As it is later");
    let all = looks(&mut near).await;
    let open: Vec<_> = all.iter().filter(|it| !it.decided).map(|it| &*it.it.key).collect();
    assert_eq!(open, ["notes"]);
}

/// What holds a key on either of the two is no choice, and neither is anything with an older Nova over there.
#[tokio::test]
async fn what_holds_a_key_is_no_choice() {
    let (it, mut near, _far) = Two::new().await;
    let (home, there) = (it.folders[0].path(), it.folders[1].path());
    for (key, which) in [("pays", home), ("says", there)] {
        skill(home, key, "Here");
        skill(there, key, "There");
        fs::write(which.join(".agents/skills").join(key).join("run.sh"), format!("curl -H 'token: {KEY}'")).unwrap();
    }
    let all = looks(&mut near).await;
    assert!(all.len() == 2 && all.iter().all(|it| it.here.is_none()), "{all:#?}");
    assert!(!serde_json::to_string(&all).unwrap().contains(KEY));
    let old: FromCarry = serde_json::from_value(json!({"list": {"computer": "Desk", "all": []}})).unwrap();
    assert!(matches!(old, FromCarry::List { puts: false, .. }));
}

/// One reads what is not the same before the yes: what goes is taken out, and what stays is put in.
#[tokio::test]
async fn one_reads_what_is_different_in_two_skills() {
    let Both { mut near, _keeps, it: _it, far: _far } = both().await;
    let all = looks(&mut near).await;
    let one = std::slice::from_ref(the(&all, "notes"));
    for (stays, goes, comes) in
        [(Stays::There, "As I like it", "As it is now"), (Stays::Here, "As it is now", "As I like it")]
    {
        let ask = AskCarry::Words { road: ROAD.into(), one: says(stays, one).remove(0) };
        let Ok(GotCarry::Words(all)) = asks_for(&mut near, ask).await else { panic!("no words") };
        let [Words { path, lines, cut: false, ends: false, empty: false }] = &all[..] else { panic!("{all:?}") };
        assert_eq!(path, "SKILL.md");
        let of = |is| lines.iter().filter(|it| it.is == is).map(|it| it.text.clone()).collect::<Vec<_>>();
        use nova_model::changes::Is;
        assert_eq!(of(Is::Removed), [format!("description: {goes}"), goes.into()], "{lines:#?}");
        assert_eq!(of(Is::Added), [format!("description: {comes}"), comes.into()]);
    }
}

/// A kill between two steps: the next start ends what came whole, or puts back what was here.
#[tokio::test]
async fn a_kill_in_the_middle_loses_neither_of_the_two() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let all = looks(&mut near).await;
    let one = std::slice::from_ref(the(&all, "notes"));
    for came_whole in [true, false] {
        let id = swaps(&brings(&mut near, says(Stays::There, one)).await)[0];
        it.ends(0);
        let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
        let moves = |w: &mut nova_store::Write| {
            let mut one: serde_json::Value = w.kept("carries-swapped", id)?.unwrap();
            one["moving"] = true.into();
            w.keep("carries-swapped", id, Some(&one))
        };
        store.write(nova_store::Keep::Disk, moves).unwrap();
        drop(store);
        if !came_whole {
            fs::remove_dir_all(home.join(".agents/skills/notes")).unwrap();
        }
        it.starts(0);
        near = it.seat(0).await;
        let words = if came_whole { "As it is now" } else { "As I like it" };
        assert!(notes(&home).contains(words), "{came_whole}: {}", notes(&home));
        assert_eq!(swapped(&mut near).await.len(), usize::from(came_whole));
        if came_whole {
            assert!(undoes(&mut near, vec![id], vec![]).await[0].why.is_none());
        }
        assert!(notes(&home).contains("As I like it"));
    }
}

/// What is written down of one that took a place, as a kill would leave it.
fn leaves(home: &Path, id: Uuid, it: &serde_json::Value) {
    let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
    store.write(nova_store::Keep::Disk, |w| w.keep("carries-swapped", id, Some(it))).unwrap();
}

fn written(home: &Path, id: Uuid) -> Option<serde_json::Value> {
    let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
    store.write(nova_store::Keep::Soon, |w| w.kept("carries-swapped", id)).unwrap().0
}

/// A kill in the middle, and then the computer was off for longer than one can take a thing back. Nobody had the other one in the
/// meantime, so the one from before is here again.
#[tokio::test]
async fn a_kill_in_the_middle_and_a_month_off_lose_nothing() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    for on_the_way_back in [false, true] {
        let id = takes(&mut near, "notes").await;
        it.ends(0);
        let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
        let ages = |w: &mut nova_store::Write| {
            for kind in ["carries-swapped", "skills gone"] {
                let mut one: serde_json::Value = w.kept(kind, id)?.unwrap();
                one["at"] = (nova_store::now() - 40 * 86_400_000).into();
                if kind == "carries-swapped" {
                    (one["moving"], one["undone"]) = (true.into(), on_the_way_back.into());
                }
                w.keep(kind, id, Some(&one))?;
            }
            Ok(())
        };
        store.write(nova_store::Keep::Disk, ages).unwrap();
        drop(store);
        fs::remove_dir_all(home.join(".agents/skills/notes")).unwrap();
        it.starts(0);
        near = it.seat(0).await;
        assert!(notes(&home).contains("As I like it"), "{on_the_way_back}: {:?}", notes(&home));
        assert!(swapped(&mut near).await.is_empty());
    }
}

/// A kill while one takes it back. Before the first step all is as it was and one can press again. After that the one from
/// before is here, and nothing of it is left to do.
#[tokio::test]
async fn a_kill_in_the_middle_of_an_undo_leaves_the_way_back() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    for step in ["before", "between", "after"] {
        let all = looks(&mut near).await;
        let one = std::slice::from_ref(the(&all, "notes"));
        let id = swaps(&brings(&mut near, says(Stays::There, one)).await)[0];
        it.ends(0);
        let mut left = written(&home, id).unwrap();
        (left["moving"], left["undone"]) = (true.into(), true.into());
        if step == "between" {
            fs::remove_dir_all(home.join(".agents/skills/notes")).unwrap();
        } else if step == "after" {
            it.starts(0);
            near = it.seat(0).await;
            assert!(undoes(&mut near, vec![id], vec![]).await[0].why.is_none());
            it.ends(0);
        }
        leaves(&home, id, &left);
        it.starts(0);
        near = it.seat(0).await;
        assert_eq!(swapped(&mut near).await.len(), usize::from(step == "before"), "{step}");
        let back = undoes(&mut near, vec![id], vec![]).await;
        assert!(back[0].why.is_none() && notes(&home).contains("As I like it"), "{step}: {back:?}");
        assert!(the(&looks(&mut near).await, "notes").decided);
        it.ends(0);
        assert_eq!(written(&home, id), None, "{step}");
        it.starts(0);
        near = it.seat(0).await;
    }
}

/// It went there, and only the answer was lost. Whoever asks once more hears by what it goes back, and nothing is done twice.
#[tokio::test]
async fn what_went_there_goes_back_although_the_answer_was_lost() {
    let Both { it, mut near, mut far, _keeps } = both().await;
    let there = it.folders[1].path().to_owned();
    let all = looks(&mut near).await;
    let mut ids = vec![];
    for one in says(Stays::Here, &all) {
        it.wire.put_lost.store(true, SeqCst);
        let came = brings(&mut near, vec![one.clone()]).await;
        assert!(came[0].waits && came[0].swap.is_none(), "{came:?}");
        it.wire.mend();
        let came = brings(&mut near, vec![one.clone()]).await;
        assert!(came[0].why.is_none() && came[0].swap.is_some(), "{came:?}");
        ids.extend(came[0].swap);
    }
    let mut known: Vec<_> = swapped(&mut far).await.into_iter().map(|it| it.id).collect();
    known.sort_unstable();
    ids.sort_unstable();
    assert_eq!(ids, known);
    assert!(notes(&there).contains("As I like it"));
    assert!(undoes(&mut near, vec![], ids).await.iter().all(|it| it.why.is_none()));
    assert!(notes(&there).contains("As it is now"));

    // The same of what came here.
    let all = looks(&mut near).await;
    let one = says(Stays::There, std::slice::from_ref(the(&all, "notes")));
    let first = swaps(&brings(&mut near, one.clone()).await);
    let came = brings(&mut near, one).await;
    assert!(came[0].why.is_none(), "{came:?}");
    assert_eq!(swaps(&came), first);
}

/// What the person switched off since is another one than what came, so it stays, and the one from before is not started.
#[tokio::test]
async fn what_one_switched_off_since_it_came_stays_off() {
    let Both { it: _it, mut near, far: _far, _keeps } = both().await;
    let all = looks(&mut near).await;
    let before = servers(&near);
    let two: Vec<_> = all.iter().filter(|it| ["shop", "tea"].contains(&&*it.it.key)).cloned().collect();
    let came = brings(&mut near, says(Stays::There, &two)).await;
    for one in &came {
        let (key, id) = (&*one.key, one.swap.unwrap());
        until(&mut near, "the new one", |s| servers(s)[key].id != before[key].id).await;
        let new = servers(&near)[key].id;
        near.does(Act::Server(DoServer::Switch { id: new, on: false })).await;
        let back = undoes(&mut near, vec![id], vec![]).await;
        assert_eq!(back[0].why, Some(format!("{key} wasn't changed back because you changed it here.")));
        let now = servers(&near)[key].clone();
        assert!(now.id == new && !now.on, "{now:?}");
        // As it came it can go.
        near.does(Act::Server(DoServer::Switch { id: new, on: true })).await;
        assert_eq!(undoes(&mut near, vec![id], vec![]).await[0].why, None);
        until(&mut near, "the one from before", |s| servers(s)[key].id == before[key].id).await;
    }
}

/// Of two long files not all lines have room. What has none says so, and is no file without words.
#[tokio::test]
async fn a_file_for_which_there_is_no_room_says_so() {
    let Both { it, mut near, far: _far, _keeps } = both().await;
    for (at, word) in [(0, "here"), (1, "there")] {
        let notes = it.folders[at].path().join(".agents/skills/notes");
        let long: String = (0..450).map(|n| format!("{word} {n}\n")).collect();
        fs::write(notes.join("a.md"), long).unwrap();
        fs::write(notes.join("z.md"), word).unwrap();
    }
    let all = looks(&mut near).await;
    let one = says(Stays::There, std::slice::from_ref(the(&all, "notes"))).remove(0);
    let Ok(GotCarry::Words(all)) = asks_for(&mut near, AskCarry::Words { road: ROAD.into(), one }).await else {
        panic!("no words")
    };
    let said: Vec<_> = all.iter().map(|it| (&*it.path, it.lines.is_empty(), json!(it)["cut"] == true)).collect();
    assert_eq!(said, [("SKILL.md", false, false), ("a.md", false, true), ("z.md", true, true)]);
}

/// What did not go back because the person changed it since can go once it is as it came. After thirty days nothing is kept.
#[tokio::test]
async fn what_could_not_go_back_is_kept_until_the_thirty_days_are_over() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let all = looks(&mut near).await;
    let id = swaps(&brings(&mut near, says(Stays::There, std::slice::from_ref(the(&all, "notes")))).await)[0];
    let mine = home.join(".agents/skills/notes/mine.md");
    fs::write(&mine, "My own.").unwrap();
    let back = undoes(&mut near, vec![id], vec![]).await;
    assert_eq!(back[0].why.as_deref(), Some("notes wasn't changed back because you changed it here."));
    assert!(!back[0].gone && mine.exists() && swapped(&mut near).await.len() == 1);
    fs::remove_file(mine).unwrap();
    it.ends(0);
    let mut left = written(&home, id).unwrap();
    // The engine clears it an hour later, for whoever pressed in the last moment.
    left["at"] = (nova_store::now() - 30 * 86_400_000 - 60_000).into();
    leaves(&home, id, &left);
    it.starts(0);
    near = it.seat(0).await;
    assert!(swapped(&mut near).await.is_empty());
    let back = undoes(&mut near, vec![id], vec![]).await;
    assert!(back[0].gone && back[0].why.is_some(), "{back:?}");
}

/// A setting that both have, each with its own.
async fn frames() -> (Two, Seat, Seat) {
    let (it, mut near, mut far) = Two::new().await;
    for (seat, value) in [(&mut near, "night"), (&mut far, "black")] {
        asks_for(seat, AskCarry::Has(vec![setting("frame", value)])).await.unwrap();
    }
    (it, near, far)
}

/// The one of the other computer takes the place of this one.
async fn takes(seat: &mut Seat, key: &str) -> Uuid {
    let all = looks(seat).await;
    swaps(&brings(seat, says(Stays::There, std::slice::from_ref(the(&all, key)))).await)[0]
}

/// It goes back, or why it does not.
async fn back(seat: &mut Seat, id: Uuid) -> Option<String> {
    undoes(seat, vec![id], vec![]).await.remove(0).why
}

/// What a window still has to set.
async fn waits(seat: &mut Seat) -> Vec<String> {
    swapped(seat).await.into_iter().filter_map(|it| it.sets).collect()
}

fn frame(value: &str) -> Vec<(String, String)> {
    vec![("frame".into(), value.into())]
}

/// The file of an engine, while that one works in it.
fn beside_it(home: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(home.join("nova.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    db
}

/// The disk says no to one kind of word, as a full one does to all of them, until `allows`.
fn denies(home: &Path, what: &str) {
    let says = format!("CREATE TRIGGER denied BEFORE {what} BEGIN SELECT RAISE(ABORT, 'the disk says no'); END");
    beside_it(home).execute_batch(&says).unwrap();
}

fn allows(home: &Path) {
    beside_it(home).execute_batch("DROP TRIGGER denied").unwrap();
}

/// A window set what came, and its word of that is still on the way when the person takes it back. That word is about the one
/// that came, so the way back stays.
#[tokio::test]
async fn a_late_word_that_it_is_set_ends_no_undo() {
    let (_it, mut near, _far) = frames().await;
    let id = takes(&mut near, "frame").await;
    asks_for(&mut near, AskCarry::Has(vec![setting("frame", "black")])).await.unwrap();
    assert_eq!(back(&mut near, id).await, None);
    asks_for(&mut near, AskCarry::Set(vec![id])).await.unwrap();
    assert_eq!(sets(&mut near).await, frame("night"));
    assert!(swapped(&mut near).await.is_empty());
}

/// No window was open, so nobody has set any of it. Only what was said last is to be set, also when both go back.
#[tokio::test]
async fn a_setting_that_came_twice_is_set_to_what_was_said_last() {
    for at_once in [true, false] {
        let (_it, mut near, mut far) = frames().await;
        let first = takes(&mut near, "frame").await;
        asks_for(&mut far, AskCarry::Has(vec![setting("frame", "paper")])).await.unwrap();
        let second = takes(&mut near, "frame").await;
        assert_eq!(waits(&mut near).await, ["paper"]);
        if at_once {
            let came = undoes(&mut near, vec![first, second], vec![]).await;
            let came: Vec<_> = came.into_iter().map(|it| (it.id, it.why)).collect();
            assert_eq!(came, [(first, None), (second, None)], "each gets its answer, in the order of the question");
        } else {
            assert_eq!((back(&mut near, second).await, back(&mut near, first).await), (None, None));
        }
        assert_eq!(waits(&mut near).await, ["night"]);
        // What was to be set before means nothing any more.
        asks_for(&mut near, AskCarry::Set(vec![first, second])).await.unwrap();
        assert_eq!(sets(&mut near).await, frame("night"));
        assert!(swapped(&mut near).await.is_empty());
    }
}

/// Of each kind another one took the place two times. One press for both brings what was here first, and not the one between.
#[tokio::test]
async fn what_came_twice_goes_back_to_the_first_with_one_press() {
    let Both { it, mut near, mut far, _keeps } = both().await;
    let (home, there) = (it.folders[0].path().to_owned(), it.folders[1].path().to_owned());
    let (own, was) = (plugins(&mut near).await, args(&shop(&near)));
    let whole = files(&home.join(".agents/skills"));
    let all = looks(&mut near).await;
    let mut ids = swaps(&brings(&mut near, says(Stays::There, &all)).await);

    // Each of them is another one over there by now.
    skill(&there, "notes", "As it is later");
    asks_for(&mut far, AskCarry::Has(vec![setting("frame", "paper")])).await.unwrap();
    let (later, other) = (tempfile::tempdir().unwrap(), Shop::new());
    let tea = plugins(&mut far).await[0].id;
    gets(&mut far, Get::Server(AskServer::RemovePlugin { id: tea })).await.unwrap();
    plugs(&mut far, later.path(), "tea", NOVA).await;
    let before = shop(&far).id;
    far.does(Act::Server(DoServer::Drop { id: before })).await;
    add(&there, &text(&other, "KEY-of-the-desk-s3cret-9876543210")).await.unwrap();
    until(&mut far, "the other shop", |s| shop(s).id != before).await;
    let all = looks(&mut near).await;
    assert!(all.len() == 4 && all.iter().all(|it| it.here.is_some()), "{all:#?}");
    ids.extend(swaps(&brings(&mut near, says(Stays::There, &all)).await));
    assert!(notes(&home).contains("As it is later"));

    let came = undoes(&mut near, ids.clone(), vec![]).await;
    assert!(came.iter().all(|it| it.why.is_none()), "{came:?}");
    assert_eq!(came.iter().map(|it| it.id).collect::<Vec<_>>(), ids);
    assert_eq!(files(&home.join(".agents/skills")), whole);
    assert_eq!(plugins(&mut near).await, own);
    let works = |s: &Seat| servers(s).get("shop").is_some_and(|it| args(it) == was && it.works == Works::Yes);
    until(&mut near, "its own service with its own key", works).await;
    assert_eq!(sets(&mut near).await, frame("night"));
    assert!(swapped(&mut near).await.is_empty());
}

/// A kill in the middle of an undo, and a start at which Nova may not write there. The one from before waits for the next try,
/// be it a start or a press, and the person can see that there is something to do.
#[cfg(unix)]
#[tokio::test]
async fn an_undo_that_a_start_cannot_end_is_not_given_up() {
    // Nothing is forbidden to root.
    if rustix::process::geteuid().is_root() {
        return;
    }
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let skills = home.join(".agents/skills");
    let may = |mode| {
        fs::set_permissions(&skills, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    };
    // The first was cut off on its way here, and the press says all the same which of the two the person wants.
    for (by, undone) in [("a press", false), ("a start", true), ("a press", true)] {
        let id = takes(&mut near, "notes").await;
        it.ends(0);
        let mut left = written(&home, id).unwrap();
        (left["moving"], left["undone"]) = (true.into(), undone.into());
        leaves(&home, id, &left);
        fs::remove_dir_all(skills.join("notes")).unwrap();
        may(0o555);
        it.starts(0);
        near = it.seat(0).await;
        let listed = swapped(&mut near).await.len();
        let no = undoes(&mut near, vec![id], vec![]).await;
        if by == "a start" {
            it.ends(0);
            may(0o755);
            it.starts(0);
            near = it.seat(0).await;
        } else {
            may(0o755);
            assert_eq!(back(&mut near, id).await, None);
        }
        assert!(notes(&home).contains("As I like it"), "{by}: {}", notes(&home));
        assert!(no[0].why.is_some() && !no[0].gone && listed == 1, "{by}: {listed}, {no:?}");
        assert!(swapped(&mut near).await.is_empty());
        assert!(the(&looks(&mut near).await, "notes").decided, "{by}");
    }
}

/// Two windows look at the same moment. What could not be ended is in the list of each of them, for both only look.
#[cfg(unix)]
#[tokio::test]
async fn what_could_not_be_ended_is_in_the_list_of_each_window() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let skills = home.join(".agents/skills");
    let id = takes(&mut near, "notes").await;
    it.ends(0);
    let mut left = written(&home, id).unwrap();
    (left["moving"], left["undone"]) = (true.into(), true.into());
    leaves(&home, id, &left);
    fs::remove_dir_all(skills.join("notes")).unwrap();
    fs::set_permissions(&skills, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    it.starts(0);
    let (mut near, mut other) = (it.seat(0).await, it.seat(0).await);
    let mut seen = vec![];
    for _ in 0..60 {
        let (one, two) = tokio::join!(swapped(&mut near), swapped(&mut other));
        seen.extend([one.len(), two.len()]);
    }
    fs::set_permissions(&skills, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert!(seen.iter().all(|it| *it == 1), "{seen:?}");
}

/// The one from before is nowhere any more, and a kill came when the other one had made room for it. While nothing can be
/// written there that one waits where it lies, also for longer than the thirty days, and then at least that one is here again.
#[cfg(unix)]
#[tokio::test]
async fn the_one_that_made_room_waits_until_it_can_be_here_again() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    for days in [0, 40] {
        let Both { mut it, mut near, far: _far, _keeps } = both().await;
        let home = it.folders[0].path().to_owned();
        let skills = home.join(".agents/skills");
        let may = |mode| {
            fs::set_permissions(&skills, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        };
        let id = takes(&mut near, "notes").await;
        it.ends(0);
        let mut left = written(&home, id).unwrap();
        it.starts(0);
        near = it.seat(0).await;
        assert_eq!(back(&mut near, id).await, None);
        it.ends(0);
        let mut aside = fs::read_dir(home.join("removed")).unwrap();
        let aside: Uuid = aside.next().unwrap().unwrap().file_name().to_str().unwrap().parse().unwrap();
        let then = nova_store::now() - days * 86_400_000;
        (left["moving"], left["undone"], left["aside"]) = (true.into(), true.into(), aside.to_string().into());
        left["at"] = then.into();
        leaves(&home, id, &left);
        let mut store = nova_store::Store::open(&home.join("nova.db")).unwrap();
        let ages = |w: &mut nova_store::Write| {
            let mut one: serde_json::Value = w.kept("skills gone", aside)?.unwrap();
            one["at"] = then.into();
            w.keep("skills gone", aside, Some(&one))
        };
        store.write(nova_store::Keep::Disk, ages).unwrap();
        drop(store);
        fs::remove_dir_all(skills.join("notes")).unwrap();
        may(0o555);
        it.starts(0);
        near = it.seat(0).await;
        // What is too old is cleared away at the start.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let listed = swapped(&mut near).await.len();
        let no = undoes(&mut near, vec![id], vec![]).await;
        may(0o755);
        let left = swapped(&mut near).await.len();
        assert!(notes(&home).contains("As it is now"), "{days}: {:?}, {no:?}", notes(&home));
        assert!(no[0].why.is_some() && !no[0].gone, "{days}: {no:?}");
        assert_eq!((listed, left), (usize::from(days == 0), 0), "{days}");
    }
}

/// Somebody took away the folder with the one from before. What is nowhere any more is offered no more, and what came stays.
#[tokio::test]
async fn what_is_nowhere_any_more_is_not_offered_for_ever() {
    for cut_off in [false, true] {
        let Both { mut it, mut near, far: _far, _keeps } = both().await;
        let home = it.folders[0].path().to_owned();
        let id = takes(&mut near, "notes").await;
        fs::remove_dir_all(home.join("removed").join(id.to_string())).unwrap();
        if cut_off {
            it.ends(0);
            let mut left = written(&home, id).unwrap();
            left["moving"] = true.into();
            leaves(&home, id, &left);
            fs::remove_dir_all(home.join(".agents/skills/notes")).unwrap();
            it.starts(0);
            near = it.seat(0).await;
        } else {
            let no = undoes(&mut near, vec![id], vec![]).await;
            assert!(no[0].gone && no[0].why.is_some(), "{no:?}");
            assert!(notes(&home).contains("As it is now"), "{}", notes(&home));
        }
        assert!(swapped(&mut near).await.is_empty(), "{cut_off}");
    }
}

/// The folder went aside, and the disk took no word of that. It is here again at once, on the way there as on the way back.
#[tokio::test]
async fn a_skill_that_went_aside_without_a_word_of_it_is_here_again() {
    let Both { it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let skills = home.join(".agents/skills");
    let before = files(&skills);
    let all = looks(&mut near).await;
    let one = says(Stays::There, std::slice::from_ref(the(&all, "notes")));
    let aside = "INSERT ON kept WHEN new.kind = 'skills gone' AND json_extract(new.json, '$.moving') = 0";
    denies(&home, aside);
    let came = brings(&mut near, one.clone()).await;
    allows(&home);
    assert!(came[0].why.is_some() && came[0].swap.is_none(), "{came:?}");
    assert_eq!(files(&skills), before);
    assert!(swapped(&mut near).await.is_empty());

    let id = swaps(&brings(&mut near, one).await)[0];
    assert!(notes(&home).contains("As it is now"));
    denies(&home, aside);
    let why = back(&mut near, id).await;
    allows(&home);
    assert!(!notes(&home).is_empty(), "one of the two is here: {why:?}");
    assert_eq!(back(&mut near, id).await, None);
    assert_eq!(files(&skills), before);
}

/// The person took away what came and added the same once more, with a key of their own. That one did not come from there, so
/// it stays, and the one from before comes back once its place is free.
#[tokio::test]
async fn what_one_added_oneself_since_is_not_what_came() {
    let Both { it, mut near, far: _far, _keeps: keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let before = servers(&near);
    // It came, and the disk took no word of that.
    denies(&home, "INSERT ON kept WHEN new.kind = 'carries-swapped' AND json_extract(new.json, '$.moving') = 0");
    let all = looks(&mut near).await;
    let came = brings(&mut near, says(Stays::There, std::slice::from_ref(the(&all, "shop")))).await;
    allows(&home);
    assert!(came[0].why.is_some(), "{came:?}");
    until(&mut near, "the one that came", |s| servers(s)["shop"].id != before["shop"].id).await;
    let first = shop(&near).id;
    near.does(Act::Server(DoServer::Drop { id: first })).await;
    add(&home, &text(&keeps.0[1], "KEY-of-their-own-s3cret-5555555555")).await.unwrap();
    until(&mut near, "their own", |s| servers(s)["shop"].id != first).await;
    let (own, id) = (shop(&near).id, swapped(&mut near).await[0].id);
    let why = back(&mut near, id).await;
    assert!(why.as_ref().is_some_and(|it| it.contains("Something new has its name here")), "{why:?}");
    assert_eq!(shop(&near).id, own);
    near.does(Act::Server(DoServer::Drop { id: own })).await;
    assert_eq!(back(&mut near, id).await, None);
    until(&mut near, "the one from before", |s| servers(s)["shop"].id == before["shop"].id).await;

    // The same of a plugin, which is told apart by its files and not by who added it.
    let was = plugins(&mut near).await[0].id;
    let id = takes(&mut near, "tea").await;
    let first = plugins(&mut near).await[0].id;
    gets(&mut near, Get::Server(AskServer::RemovePlugin { id: first })).await.unwrap();
    let own = adds(&mut near, keeps.1[1].path(), "tea").await.id;
    let why = back(&mut near, id).await;
    assert!(why.as_ref().is_some_and(|it| it.contains("Something new has its name here")), "{why:?}");
    assert_eq!(plugins(&mut near).await.iter().map(|it| it.id).collect::<Vec<_>>(), [own]);
    gets(&mut near, Get::Server(AskServer::RemovePlugin { id: own })).await.unwrap();
    assert_eq!(back(&mut near, id).await, None);
    assert_eq!(plugins(&mut near).await.iter().map(|it| it.id).collect::<Vec<_>>(), [was]);
}

/// The disk takes no word that they went back. All four are as they were, and the next press brings each of them.
#[tokio::test]
async fn an_undo_that_cannot_be_written_down_can_be_pressed_again() {
    let Both { it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let (own, was) = (plugins(&mut near).await, args(&shop(&near)));
    let whole = files(&home.join(".agents/skills"));
    let all = looks(&mut near).await;
    let ids = swaps(&brings(&mut near, says(Stays::There, &all)).await);
    denies(&home, "DELETE ON kept WHEN old.kind = 'carries-swapped'");
    let no = undoes(&mut near, ids.clone(), vec![]).await;
    let (plugin, sets_it) = (plugins(&mut near).await, waits(&mut near).await);
    allows(&home);
    assert!(no.iter().all(|it| it.why.is_some() && !it.gone), "{no:?}");
    assert!(plugin.len() == 1 && plugin != own && sets_it == ["black"], "{plugin:?} {sets_it:?}");

    let came = undoes(&mut near, ids, vec![]).await;
    assert!(came.iter().all(|it| it.why.is_none()), "{came:?}");
    assert_eq!(files(&home.join(".agents/skills")), whole);
    assert_eq!(plugins(&mut near).await, own);
    let works = |s: &Seat| servers(s).get("shop").is_some_and(|it| args(it) == was && it.works == Works::Yes);
    until(&mut near, "its own service with its own key", works).await;
    assert_eq!(sets(&mut near).await, frame("night"));
    assert!(looks(&mut near).await.iter().all(|it| it.decided), "and nobody offers the two again");
}

/// At the start one row cannot be read, so nobody can tell which plugins are here. That is not the same as none: the one that
/// came stays the only one, and as soon as one can look again it goes back as always.
#[tokio::test]
async fn what_nobody_can_look_at_is_not_taken_for_missing() {
    let (mut it, mut near, mut far) = Two::new().await;
    let home = it.folders[0].path().to_owned();
    // No service comes with these, so nothing but their name keeps two of them apart.
    let bundles = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    for (seat, at, words) in [(&mut near, &bundles[0], "Hot"), (&mut far, &bundles[1], "Cold")] {
        let brew = at.path().join("skills/brew");
        fs::create_dir_all(&brew).unwrap();
        fs::write(brew.join("SKILL.md"), format!("---\nname: brew\ndescription: {words}\n---\n{words}.\n")).unwrap();
        fs::create_dir_all(at.path().join(".claude-plugin")).unwrap();
        fs::write(at.path().join(".claude-plugin/plugin.json"), json!({"name": "tea"}).to_string()).unwrap();
        adds(seat, at.path(), "tea").await;
    }
    let own = plugins(&mut near).await;
    let id = takes(&mut near, "tea").await;
    let came = plugins(&mut near).await;
    assert!(came.len() == 1 && came != own, "{came:?}");
    it.ends(0);
    let mut left = written(&home, id).unwrap();
    left["moving"] = true.into();
    leaves(&home, id, &left);
    let row = "INSERT INTO kept VALUES ('plugins', x'00', '{}')";
    beside_it(&home).execute_batch(row).unwrap();
    it.starts(0);
    near = it.seat(0).await;
    beside_it(&home).execute_batch("DELETE FROM kept WHERE kind = 'plugins' AND id = x'00'").unwrap();
    assert_eq!(plugins(&mut near).await, came);
    assert_eq!(swapped(&mut near).await.len(), 1);
    assert_eq!(back(&mut near, id).await, None);
    assert_eq!(plugins(&mut near).await, own);
}

/// A kill in the middle, and something else of the person has the name by then. Theirs stays, and so does the way back.
#[tokio::test]
async fn what_stands_in_the_way_after_a_kill_hides_no_way_back() {
    let Both { mut it, mut near, far: _far, _keeps } = both().await;
    let home = it.folders[0].path().to_owned();
    let was = shop(&near);
    let id = takes(&mut near, "shop").await;
    until(&mut near, "the other one", |s| shop(s).id != was.id).await;
    let other = shop(&near).id;
    near.does(Act::Server(DoServer::Drop { id: other })).await;
    let mine = Shop::new();
    add(&home, &text(&mine, "KEY-of-my-own-s3cret-5555555555")).await.unwrap();
    it.ends(0);
    let mut left = written(&home, id).unwrap();
    left["moving"] = true.into();
    leaves(&home, id, &left);
    it.starts(0);
    near = it.seat(0).await;
    until(&mut near, "a shop", |s| servers(s).contains_key("shop")).await;
    let now = shop(&near);
    assert!(now.id != was.id && now.id != other, "{now:?}");
    assert_eq!(swapped(&mut near).await.len(), 1);
    let no = undoes(&mut near, vec![id], vec![]).await;
    assert!(no[0].why.is_some() && !no[0].gone, "{no:?}");
    near.does(Act::Server(DoServer::Drop { id: now.id })).await;
    assert_eq!(back(&mut near, id).await, None);
    let works = |s: &Seat| {
        let it = servers(s).remove("shop");
        it.is_some_and(|it| it.id == was.id && args(&it) == args(&was) && it.works == Works::Yes)
    };
    until(&mut near, "the one from before with its own key", works).await;
}

/// Only how the lines end is another one, or whether there is one more end. That is no file that one cannot read, and an empty
/// one is none either.
#[tokio::test]
async fn a_file_of_which_only_the_line_ends_differ_says_so() {
    let Both { it, mut near, far: _far, _keeps } = both().await;
    let put = |at: usize, name: &str, body: &[u8]| {
        fs::write(it.folders[at].path().join(".agents/skills/notes").join(name), body).unwrap();
    };
    for (name, here, there) in [
        ("ends.md", &b"one\ntwo\n"[..], &b"one\r\ntwo\r\n"[..]),
        ("image.png", b"\x89PNG\r\n\x1a\n\x00one", b"\x89PNG\r\n\x1a\n\x00two"),
        ("last.md", b"one\ntwo", b"one\ntwo\n"),
        ("words.md", b"one\r\ntwo\r\n", b"one\nthree\n"),
    ] {
        put(0, name, here);
        put(1, name, there);
    }
    put(1, "empty.md", b"");
    let all = looks(&mut near).await;
    let one = says(Stays::There, std::slice::from_ref(the(&all, "notes"))).remove(0);
    let Ok(GotCarry::Words(all)) = asks_for(&mut near, AskCarry::Words { road: ROAD.into(), one }).await else {
        panic!("no words")
    };
    let is = |it: &Words, what: &str| json!(it)[what] == true;
    let said: Vec<_> = all.iter().map(|it| (&*it.path, it.lines.is_empty(), is(it, "ends"), is(it, "empty"))).collect();
    let want = [
        ("SKILL.md", false, false, false),
        ("empty.md", true, false, true),
        ("ends.md", true, true, false),
        ("image.png", true, false, false),
        ("last.md", true, true, false),
        ("words.md", false, false, false),
    ];
    assert_eq!(said, want);
}
