//! A whole session goes on at another computer: its talk, its folder, what waits in it. One writes, never both.

use super::*;
use nova_model::afar::{Arrives, Between, Helps, Looked};

/// The computers at which this one can go on, as the window hears it.
async fn places(near: &mut Seat, of: ThingId) -> std::result::Result<Vec<Place>, No> {
    let id = near.heard.len() as u64 + 1_000;
    near.up(&Up::Get { id, get: Get::Elsewhere(of) });
    loop {
        match timeout(LONG_ENOUGH, near.hear()).await.unwrap().unwrap() {
            Down::Got { id: is, got } if is == id => match got {
                Ok(Got::Places(it)) => return Ok(it),
                Err(no) => return Err(no),
                other => panic!("{other:?}"),
            },
            _ => {}
        }
    }
}

async fn desk(near: &mut Seat, of: ThingId) -> Place {
    let all = places(near, of).await.unwrap();
    all.into_iter().find(|it| it.name == "Desk").expect("the other computer")
}

fn wrote(it: &Two, which: usize, name: &str, text: &str) {
    std::fs::write(it.shop(which).join(name), text).unwrap();
}

fn way(it: &Thing) -> Option<Leaving> {
    it.elsewhere.as_ref().map(|it| it.way)
}

/// It is there, and here it says so.
async fn gone(near: &mut Seat, far: &mut Seat, (old, new): (ThingId, ThingId)) -> Thing {
    until_row(near, old, "it went", |it| way(it) == Some(Leaving::Went)).await;
    until_row(far, new, "it is there", |_| true).await
}

async fn notes(it: &Two, which: usize, of: ThingId) -> Vec<String> {
    let mut look = it.seat(which).await;
    look.open(of);
    until(&mut look, "its talk", |s| s.items().iter().any(|it| it.thing == of)).await;
    let note = |it: Item| if let Body::Note(text) = it.body { Some(text) } else { None };
    look.items().into_iter().filter(|it| it.thing == of).filter_map(note).collect()
}

/// Nothing that came lies there and belongs to nobody.
fn nothing_left(it: &Two, which: usize) {
    for name in ["comes", "brought"] {
        let all = std::fs::read_dir(it.folders[which].path().join(name)).into_iter().flatten().flatten();
        let all: Vec<_> = all.map(|it| it.path()).collect();
        assert!(all.is_empty(), "{all:?}");
    }
}

fn all_said(items: &[Item], of: ThingId) -> Vec<(u64, String)> {
    let one = |it: &Item| match &it.body {
        Body::Said(said) => Some((it.n, said.text.clone())),
        Body::Words { text, .. } => Some((it.n, text.clone())),
        _ => None,
    };
    items.iter().filter(|it| it.thing == of).filter_map(one).collect()
}

#[tokio::test]
async fn a_session_goes_on_at_another_computer_with_its_talk_and_what_is_unsaved() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, "say Honey is sold out").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line.contains("Honey")).await;
    near.does(Act::Rename { id: it.boss, name: "Prices of honey".into() }).await;
    near.does(Act::Pin { id: it.boss, pinned: true }).await;
    let draft = DoDraft {
        thing: it.boss,
        draft: DraftId::new(),
        on: "Laptop".into(),
        text: "half a word".into(),
        again: false,
        over: vec![],
        last: None,
    };
    near.does(Act::Draft(draft)).await;
    wrote(&it, 0, "till.txt", "two\n");
    wrote(&it, 0, "new.txt", "new\n");
    wrote(&it, 0, ".env", "KEY=1\n");
    let place = desk(&mut near, it.boss).await;
    assert_eq!((&place.why, &place.stays[..]), (&None, &[".env".to_owned()][..]));

    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(place.host) }).await;
    let there = gone(&mut near, &mut far, (it.boss, new)).await;
    assert_eq!((&*there.name, there.pinned, there.busy()), ("Prices of honey", true, false));
    let moment = |seat: &Seat, id| rows(seat)[&id].moment;
    assert!(there.moment.is_some() && moment(&far, new) == moment(&near, it.boss), "its place in the list");
    let here = rows(&near)[&it.boss].elsewhere.clone().unwrap();
    assert_eq!((&*here.host.name, here.thing), ("Desk", new));
    assert!(!rows(&near)[&it.boss].pinned, "the one that was left is no longer on top");

    // The project lay there just so, so it goes on in that one, and nothing is left beside it.
    assert_eq!(till(&it.shop(1)), "two\n");
    assert_eq!(std::fs::read_to_string(it.shop(1).join("new.txt")).unwrap(), "new\n");
    assert!(!it.shop(1).join(".env").exists());
    nothing_left(&it, 1);
    assert_eq!(
        notes(&it, 1, new).await,
        ["This came from Laptop. It goes on in the project till here. Stayed there: .env."]
    );
    let drafts = far.heard.iter().any(|it| format!("{it:?}").contains("half a word"));
    assert!(drafts, "what was typed in the box is there");

    // The whole talk, each at its place. Its agent there knows what was said here.
    far.open(new);
    until(&mut far, "the talk", |s| !all_said(&s.items(), new).is_empty()).await;
    assert_eq!(all_said(&far.items(), new), all_said(&near.items(), it.boss));
    asks(&mut far, new, "say I know").await;
    far.until_said("I know").await;
    let told = it.told(1);
    assert!(told.contains("Honey is sold out") && told.contains("Stayed there: .env."), "{told}");

    // Here nobody writes any more, nothing is left in the box, and one can put it away.
    let gone = |it: &Down| matches!(it, Down::Rows { rows, .. } if rows.iter().any(|it| matches!(it, Row::Gone(Gone::Draft(_)))));
    assert!(near.heard.iter().any(gone));
    let Outcome::No(no) = near.says(it.boss, "say Too late").await else { panic!("it was taken") };
    assert_eq!(no.words, "This went on at Desk.");
    near.does(Act::Settle { id: it.boss, settled: true, at: None }).await;
    assert_eq!(till(&it.shop(0)), "two\n", "here nothing is taken away");
}

/// Somebody works in the project there, so this one gets a folder of its own, with where one can fetch from.
#[tokio::test]
async fn a_project_in_which_somebody_works_there_is_not_touched() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, "say One").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
    wrote(&it, 0, "till.txt", "two\n");
    wrote(&it, 1, "till.txt", "somebody else's\n");
    let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    let there = gone(&mut near, &mut far, (it.boss, new)).await;
    let space = spaces(&far).into_iter().find(|it| it.id == there.workspace).unwrap();
    let folder = std::path::PathBuf::from(space.folder.unwrap());
    assert!(folder.starts_with(it.folders[1].path().join("brought")) && space.name == "shop", "{folder:?}");
    assert_eq!((till(&folder), till(&it.shop(1))), ("two\n".into(), "somebody else's\n".into()));
    let from = Command::new("git").current_dir(&folder).args(["remote", "get-url", "origin"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&from.stdout).trim(), "https://example.com/acme/shop.git");
    let notes = notes(&it, 1, new).await;
    assert_eq!(notes, ["This came from Laptop. Its project has a folder of its own here."]);
    asks(&mut far, new, "run cat till.txt").await;
    until_row(&mut far, new, "it is done", |it| !it.busy()).await;
}

#[tokio::test]
async fn what_stands_in_the_way_is_said_before_anybody_presses() {
    let (it, mut near, _far) = Two::new().await;
    let why = |it: Place| it.why.unwrap_or_default();
    assert_eq!(why(desk(&mut near, it.boss).await), "");
    git(&it.shop(0), &["checkout", "-q", "--detach"]);
    assert_eq!(why(desk(&mut near, it.boss).await), "its project is on no branch");
    git(&it.shop(0), &["checkout", "-q", "main"]);
    it.wire.old.store(true, SeqCst);
    assert_eq!(why(desk(&mut near, it.boss).await), "needs a newer Nova");
    it.wire.old.store(false, SeqCst);
    it.wire.cut();
    assert_eq!(why(desk(&mut near, it.boss).await), "away");
}

#[tokio::test]
async fn an_agent_that_is_not_there_or_not_signed_in_is_said_and_refused() {
    let all = json!({"Outside": ["o1"], "Gone": ["g1"]});
    let (it, mut near, _far) = with_agents(all, json!({"Outside": ["o1"]})).await;
    for (agent, says) in [("Outside", "Outside is not signed in there"), ("Gone", "Gone is not there")] {
        let pick = Pick { agent: agent.into(), model: None, effort: None };
        near.does(Act::Pick { id: it.boss, pick }).await;
        // Its agent has to have been looked at there.
        let place = async {
            loop {
                let it = desk(&mut near, it.boss).await;
                if it.why.is_some() {
                    return it;
                }
            }
        };
        let place = timeout(LONG_ENOUGH, place).await.unwrap();
        assert_eq!(place.why.as_deref(), Some(says));
        near.does(Act::GoElsewhere { thing: it.boss, new: ThingId::new(), on: Some(place.host) }).await;
        let row = until_row(&mut near, it.boss, "it stayed", |it| it.elsewhere.is_none()).await;
        assert!(!row.busy());
        let last = notes(&it, 0, it.boss).await.pop().unwrap();
        assert_eq!(last, format!("It stayed here. {says}."));
    }
}

/// It works to the end of its turn. What waits behind that goes along, and is done there, once.
#[tokio::test]
async fn one_at_work_goes_when_its_turn_is_over_and_what_waits_goes_along() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    near.open(it.boss);
    asks(&mut near, it.boss, "hold\nsay The first is done").await;
    until_row(&mut near, it.boss, "it works", Thing::busy).await;
    until_told(&it, 0, "hold").await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    until_row(&mut near, it.boss, "it goes later", |it| way(it) == Some(Leaving::Waits) && it.busy()).await;
    asks(&mut near, it.boss, "say The second is done").await;
    quiet(&mut near).await;
    assert!(!rows(&far).contains_key(&new));
    std::fs::write(it.folders[0].path().join("go"), "").unwrap();
    gone(&mut near, &mut far, (it.boss, new)).await;
    far.open(new);
    far.until_said("The second is done").await;
    assert!(far.talk().iter().any(|it| it.1 == "The first is done"));
    assert!(!it.told(0).contains("The second is done"));
    let sent = |s: &Seat| {
        let said = |it: Item| if let Body::Said(it) = it.body { Some((it.text, it.sent)) } else { None };
        s.items().into_iter().filter_map(said).find(|it| it.0 == "say The second is done").map(|it| it.1)
    };
    assert_eq!(sent(&near), Some(Sent::TakenBack), "it waits there and not here");
    assert!(!near.talk().iter().any(|it| it.0.is_none() && it.1 == "The second is done"));
}

async fn quiet(seat: &mut Seat) {
    let more = async { while seat.hear().await.is_ok() {} };
    let _ = timeout(Duration::from_millis(700), more).await;
}

#[tokio::test]
async fn it_can_stay_here_after_all_and_stop_makes_it_go_now() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    near.open(it.boss);
    asks(&mut near, it.boss, "hold\nsay The first is done").await;
    until_row(&mut near, it.boss, "it works", Thing::busy).await;
    until_told(&it, 0, "hold").await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    asks(&mut near, it.boss, "say The second is done").await;
    near.does(Act::GoElsewhere { thing: it.boss, new, on: None }).await;
    until_row(&mut near, it.boss, "it stays", |it| it.elsewhere.is_none()).await;
    let go = it.folders[0].path().join("go");
    std::fs::write(&go, "").unwrap();
    near.until_said("The second is done").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy()).await;
    assert!(!rows(&far).contains_key(&new));

    std::fs::remove_file(go).unwrap();
    asks(&mut near, it.boss, "hold\nsay Never").await;
    until_row(&mut near, it.boss, "it works", Thing::busy).await;
    until_told(&it, 0, "Never").await;
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    near.does(Act::Stop { thing: it.boss }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    let no = near.act(Act::GoElsewhere { thing: it.boss, new, on: None }).await;
    assert!(matches!(&no, Outcome::No(no) if no.words == "It is there already."), "{no:?}");
}

/// The line breaks while all of it goes over. Here it is as it was, and there is nothing of it.
#[tokio::test]
async fn what_breaks_on_its_way_stays_here_as_it_was() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    near.open(it.boss);
    asks(&mut near, it.boss, "say One").await;
    near.until_said("One").await;
    let mut seed = 7_u32;
    let large = (0..30_000_000).map(|_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    });
    std::fs::write(it.shop(0).join("large.bin"), large.collect::<Vec<_>>()).unwrap();
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    until_row(&mut near, it.boss, "it goes", |it| way(it) == Some(Leaving::Goes)).await;
    let comes = it.folders[1].path().join("comes");
    let begun = async {
        while std::fs::read_dir(&comes).map_or(0, Iterator::count) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(LONG_ENOUGH, begun).await.unwrap();
    it.wire.cut();
    until_row(&mut near, it.boss, "it stays", |it| it.elsewhere.is_none()).await;
    assert_eq!(notes(&it, 0, it.boss).await.pop().unwrap(), "It stayed here. Desk went away while it was sent.");
    asks(&mut near, it.boss, "say Two").await;
    near.until_said("Two").await;
    // The next time nothing of the first one is in the way, and then nothing of it is left.
    it.wire.mend();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    nothing_left(&it, 1);
}

/// Ended and cut at any step, as often as chance wants it: the message that waits is done once, at one of the two, and the
/// other one is closed or knows nothing of it.
#[tokio::test]
async fn whatever_breaks_one_of_them_goes_on_and_never_both() {
    let mut luck = 11_u64;
    let mut next = |most: u64| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) % most
    };
    let (mut went, mut stayed) = (0, 0);
    for round in 0..16 {
        let (mut it, mut near, far) = Two::new().await;
        let host = desk(&mut near, it.boss).await.host;
        wrote(&it, 0, "till.txt", "two\n");
        asks(&mut near, it.boss, "hold\nsay The first").await;
        until_row(&mut near, it.boss, "it works", Thing::busy).await;
        until_told(&it, 0, "hold").await;
        let new = ThingId::new();
        near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        asks(&mut near, it.boss, "say The second").await;
        std::fs::write(it.folders[0].path().join("go"), "").unwrap();
        drop((near, far));
        // Each second time from where it is on its way already, so that all steps have their turn.
        let comes = it.folders[1].path().join("comes");
        let begun = async {
            while round % 2 == 1 && std::fs::read_dir(&comes).map_or(0, Iterator::count) == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        timeout(LONG_ENOUGH, begun).await.unwrap();
        for _ in 0..round % 4 {
            tokio::time::sleep(Duration::from_millis(next(80))).await;
            match next(4) {
                0 => {
                    it.ends(0);
                    it.starts(0);
                }
                1 => {
                    it.ends(1);
                    it.starts(1);
                }
                2 => {
                    it.wire.cut();
                    tokio::time::sleep(Duration::from_millis(next(200))).await;
                    it.wire.mend();
                }
                _ => it.wire.hiccup(),
            }
        }
        let (mut near, mut far) = (it.seat(0).await, it.seat(1).await);
        let settled = |it: &Thing| !it.busy() && it.elsewhere.as_ref().is_none_or(|it| it.way == Leaving::Went);
        let here = until_row(&mut near, it.boss, "it is settled which one goes on", settled).await;
        let id = if here.elsewhere.is_some() {
            went += 1;
            until_row(&mut far, new, "it rests there", |it| !it.busy()).await;
            far.open(new);
            until(&mut far, "it was done there", |s| s.talk().iter().any(|it| it.1 == "say The second")).await;
            1
        } else {
            stayed += 1;
            0
        };
        quiet(&mut near).await;
        quiet(&mut far).await;
        assert_eq!(rows(&far).contains_key(&new), id == 1, "round {round}");
        // What a turn was in when its engine ended is not done again by itself, so none is fine and two never are. Or once more with
        // the word that it may not have reached its agent, as the engine ended in that very moment.
        let [here, there] = [0, 1].map(|which| {
            let log = it.told(which);
            let (along, told): (Vec<_>, Vec<_>) = log
                .lines()
                .filter(|it| it.contains("say The second"))
                .map(String::from)
                .partition(|it| it.starts_with("say Nova ended in the middle"));
            [told, along]
        });
        let said = format!("round {round}: {here:?} here and {there:?} there, and {id} goes on");
        assert!(here[0].len() + there[0].len() <= 1 && here[1].len() + there[1].len() <= 1, "{said}");
        assert!([&there, &here][id].iter().all(Vec::is_empty), "{said}");
    }
    assert!(went > 3, "{went} went and {stayed} stayed");
}

#[tokio::test]
async fn a_folder_without_git_and_a_session_without_a_project_go_too() {
    let (it, mut near, mut far) = Two::new().await;
    let folder = it.work.path().join("letters");
    std::fs::create_dir_all(folder.join("drafts")).unwrap();
    std::fs::write(folder.join("a.txt"), "a letter\n").unwrap();
    std::fs::write(folder.join("id_rsa"), "a key\n").unwrap();
    let space = WorkspaceId::new();
    let at = Some(folder.display().to_string());
    near.does(Act::MakeWorkspace { id: space, name: "Letters".into(), folder: at }).await;
    let bare = WorkspaceId::new();
    near.does(Act::MakeWorkspace { id: bare, name: "Loose".into(), folder: None }).await;
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    let mut ids = vec![];
    for workspace in [space, bare] {
        let id = ThingId::new();
        near.does(Act::Make { id, workspace, kind: Kind::Thread { pick: pick.clone() }, name: None }).await;
        asks(&mut near, id, "say Hello").await;
        until_row(&mut near, id, "it rests", |it| !it.busy() && it.line == "Hello").await;
        let place = desk(&mut near, id).await;
        assert_eq!(place.why, None);
        let new = ThingId::new();
        near.does(Act::GoElsewhere { thing: id, new, on: Some(place.host) }).await;
        ids.push((gone(&mut near, &mut far, (id, new)).await, place.stays));
    }
    let of = |it: &Thing| spaces(&far).into_iter().find(|space| space.id == it.workspace).unwrap();
    let (letters, stays) = &ids[0];
    let at = std::path::PathBuf::from(of(letters).folder.unwrap());
    assert_eq!((&*of(letters).name, &stays[..]), ("Letters", &["id_rsa".to_owned()][..]));
    assert_eq!(std::fs::read_to_string(at.join("a.txt")).unwrap(), "a letter\n");
    assert!(at.join("drafts").is_dir() && !at.join("id_rsa").exists() && !at.join(".git").exists());
    assert!(of(&ids[1].0).folder.is_none());
}

#[tokio::test]
async fn helpers_have_their_own_way_and_nothing_gets_more_rights_there() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    near.open(it.boss);
    asks(&mut near, it.boss, &tool("start", json!({"name": "Count", "words": "say One"}))).await;
    let one = helper(&mut near, it.boss, "Count").await.id;
    until_row(&mut near, one, "it is done", |it| !it.busy()).await;
    assert!(places(&mut near, one).await.is_err());
    let no = near.act(Act::GoElsewhere { thing: one, new: ThingId::new(), on: Some(host) }).await;
    assert!(matches!(no, Outcome::No(_)));

    until_row(&mut near, it.boss, "it rests", |it| !it.busy()).await;
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Reads) }).await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    let there = gone(&mut near, &mut far, (it.boss, new)).await;
    assert_eq!(there.rights.map(|it| it.rights), Some(Rights::Reads));
}

/// What the person gave it goes along, and its places are those of the other computer.
#[tokio::test]
async fn files_that_were_given_along_lie_there_too() {
    let (it, mut near, mut far) = Two::new().await;
    let pasted = it.folders[0].path().join("pasted").join(ThingId::new().0.simple().to_string()).join("list.txt");
    std::fs::create_dir_all(pasted.parent().unwrap()).unwrap();
    std::fs::write(&pasted, "a list\n").unwrap();
    let elsewhere = it.work.path().join("private.txt");
    std::fs::write(&elsewhere, "private\n").unwrap();
    let files = [pasted, it.shop(0).join("till.txt"), elsewhere.clone()].map(|it| it.display().to_string());
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Read", How::Next) else { panic!() };
    near.does(Act::Say { thing, item, text, files: files.to_vec(), pick, how, chosen, by_hand: vec![] }).await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "Read").await;
    let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    far.open(new);
    let files = |s: &Seat| {
        s.items().into_iter().find_map(|it| if let Body::Said(said) = it.body { Some(said.files) } else { None })
    };
    until(&mut far, "what was said", |s| files(s).is_some()).await;
    let there = files(&far).unwrap();
    assert_eq!(std::fs::read_to_string(&there[0]).unwrap(), "a list\n");
    assert!(Path::new(&there[0]).starts_with(it.folders[1].path().join("pasted")), "{there:?}");
    assert_eq!(Path::new(&there[1]), it.shop(1).join("till.txt"));
    // A file that lies in neither is only named. Nothing of it went.
    assert_eq!(there[2], elsewhere.display().to_string());
}

/// All of it lies there and it is closed here, and then the line breaks: nobody writes until they hear of each other again.
#[tokio::test]
async fn a_line_that_breaks_when_it_is_handed_over_leaves_nobody_or_one() {
    let mut closed = 0;
    for _ in 0..6 {
        let (mut it, mut near, far) = Two::new().await;
        drop(far);
        let host = desk(&mut near, it.boss).await.host;
        let new = ThingId::new();
        near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        let over = |it: &Thing| matches!(way(it), Some(Leaving::Closed | Leaving::Went));
        until_row(&mut near, it.boss, "it is closed here", over).await;
        it.wire.cut();
        let Outcome::No(_) = near.says(it.boss, "say Mine").await else { panic!("both write") };
        let row = rows(&near)[&it.boss].clone();
        if way(&row) == Some(Leaving::Closed) {
            closed += 1;
            // Also after a new start of either of them it waits for that word.
            it.ends(0);
            it.ends(1);
            it.starts(1);
            it.starts(0);
            near = it.seat(0).await;
            quiet(&mut near).await;
            assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Closed));
        }
        it.wire.mend();
        let mut far = it.seat(1).await;
        gone(&mut near, &mut far, (it.boss, new)).await;
        asks(&mut far, new, "say Mine now").await;
        until_row(&mut far, new, "it goes on there", |it| it.line == "Mine now").await;
    }
    println!("{closed} times it was closed here and not yet open there");
}

/// Nothing is laid under the hands of an agent, and on a project with a part of its history nothing can build.
#[tokio::test]
async fn a_project_there_in_which_an_agent_works_or_that_is_a_part_is_left_alone() {
    let (it, mut near, mut far) = Two::new().await;
    asks(&mut near, it.boss, "say One").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
    wrote(&it, 0, "till.txt", "two\n");
    let host = desk(&mut near, it.boss).await.host;
    let theirs = it.shop(1).display().to_string();
    let space = spaces(&far).into_iter().find(|it| it.folder.as_deref() == Some(&*theirs)).unwrap().id;
    let own = ThingId::new();
    let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
    far.does(Act::Make { id: own, workspace: space, kind, name: None }).await;
    asks(&mut far, own, "hold\nsay Mine").await;
    until_row(&mut far, own, "it works", Thing::busy).await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    let there = gone(&mut near, &mut far, (it.boss, new)).await;
    assert!(there.workspace != space && till(&it.shop(1)) == "one\n");
    std::fs::write(it.folders[1].path().join("go"), "").unwrap();
    until_row(&mut far, own, "its own is done", |it| !it.busy() && it.line == "Mine").await;

    // Only its last commit lies there, and here is one more, so it has a folder of its own there.
    git(&it.shop(0), &["commit", "-qam", "Two"]);
    let head = Command::new("git").current_dir(it.shop(1)).args(["rev-parse", "HEAD"]).output().unwrap();
    std::fs::write(it.shop(1).join(".git/shallow"), head.stdout).unwrap();
    let old = ThingId::new();
    let kind = Kind::Thread { pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }) };
    near.does(Act::Make { id: old, workspace: it.space, kind, name: None }).await;
    asks(&mut near, old, "say Two").await;
    until_row(&mut near, old, "it rests", |it| !it.busy() && it.line == "Two").await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: old, new, on: Some(host) }).await;
    let there = gone(&mut near, &mut far, (old, new)).await;
    let folder = spaces(&far).into_iter().find(|it| it.id == there.workspace).unwrap().folder.unwrap();
    assert_eq!(till(Path::new(&folder)), "two\n");
    git(Path::new(&folder), &["fsck", "--strict"]);
    assert!(!Path::new(&folder).join(".git/shallow").exists(), "all of the history came");
}

/// Nova was ended while it unpacked: what is half there goes, and what lies beside it stays.
#[tokio::test]
async fn what_was_half_unpacked_goes_when_nova_begins_again() {
    let (mut it, _near, _far) = Two::new().await;
    it.ends(1);
    let all = it.folders[1].path().join("brought");
    let (half, whole) = (all.join(".0a1b.half"), all.join("shop"));
    [&half, &whole].map(|it| std::fs::create_dir_all(it).unwrap());
    std::fs::write(half.join("till.txt"), "one\n").unwrap();
    it.starts(1);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while half.exists() {
        assert!(std::time::Instant::now() < end, "it is still there");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(whole.exists());
}

// From here on: of somebody who read it.

/// So many bytes that no program makes smaller.
fn noise(many: usize) -> Vec<u8> {
    let mut seed = 7_u64;
    let one = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as u8
    };
    std::iter::repeat_with(one).take(many).collect()
}

/// Point 3. While it is unpacked another one takes the place that was free before. That one is not thrown away.
#[tokio::test]
async fn read_a_folder_that_was_put_there_meanwhile_stays() {
    let (it, mut near, _far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    std::fs::write(it.shop(0).join("large.bin"), noise(60_000_000)).unwrap();
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    let all = it.folders[1].path().join("brought");
    let half = || {
        let all = std::fs::read_dir(&all).into_iter().flatten().flatten();
        all.into_iter().any(|it| it.file_name().to_string_lossy().ends_with(".half"))
    };
    let begun = async {
        while !half() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    timeout(LONG_ENOUGH, begun).await.unwrap();
    // As a branch that is brought for a helper of another session does it.
    std::fs::create_dir(all.join("shop")).unwrap();
    std::fs::write(all.join("shop/mine.txt"), "of another session\n").unwrap();
    let over = |it: &Thing| it.elsewhere.is_none() || way(it) == Some(Leaving::Went);
    until_row(&mut near, it.boss, "it is over", over).await;
    quiet(&mut near).await;
    assert!(all.join("shop/mine.txt").exists(), "the folder of another session was thrown away");
}

/// Points 1 and 5. Nova is ended while all of it is packed or sent. No copy of the talk and the folder is left.
#[tokio::test]
async fn read_what_was_packed_when_nova_ended_does_not_stay() {
    let (mut it, mut near, _far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    std::fs::write(it.shop(0).join("large.bin"), noise(30_000_000)).unwrap();
    near.does(Act::GoElsewhere { thing: it.boss, new: ThingId::new(), on: Some(host) }).await;
    let comes = it.folders[1].path().join("comes");
    let begun = async {
        while std::fs::read_dir(&comes).map_or(0, Iterator::count) == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    timeout(LONG_ENOUGH, begun).await.unwrap();
    // A program that is killed clears nothing away, so what it had then is put back.
    let home = it.folders[0].path().to_path_buf();
    let goes = || {
        let all = std::fs::read_dir(&home).unwrap().flatten().map(|it| it.path());
        all.filter(|it| it.file_name().unwrap().to_string_lossy().starts_with("goes-")).collect::<Vec<_>>()
    };
    let was = goes().pop().expect("what is sent");
    it.ends(0);
    std::fs::create_dir_all(&was).unwrap();
    std::fs::write(was.join("talk"), "all that was said\n").unwrap();
    it.starts(0);
    let mut near = it.seat(0).await;
    until_row(&mut near, it.boss, "it went", |it| way(it) == Some(Leaving::Went)).await;
    quiet(&mut near).await;
    assert!(!was.exists(), "{was:?}");
}

/// Point 1. A key that the person once gave it in a message.
#[tokio::test]
async fn read_a_key_that_was_given_along_stays_and_is_named() {
    let (it, mut near, mut far) = Two::new().await;
    let below = format!("{}/id_rsa", ThingId::new().0.simple());
    let pasted = it.folders[0].path().join("pasted").join(&below);
    std::fs::create_dir_all(pasted.parent().unwrap()).unwrap();
    std::fs::write(&pasted, "-----BEGIN OPENSSH PRIVATE KEY-----\npretend\n").unwrap();
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Read", How::Next) else { panic!() };
    near.does(Act::Say {
        thing,
        item,
        text,
        files: vec![pasted.display().to_string()],
        pick,
        how,
        chosen,
        by_hand: vec![],
    })
    .await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "Read").await;
    let place = desk(&mut near, it.boss).await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(place.host) }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    let went = it.folders[1].path().join("pasted").join(&below).exists();
    assert_eq!((went, place.stays.iter().any(|it| it.contains("id_rsa"))), (false, true));
}

/// Point 2. The person let this one only read. There all only read by now, and that is changed later.
#[tokio::test]
async fn read_rights_that_were_chosen_for_it_count_there_also_later() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    near.does(Act::RightsHere { thing: it.boss, rights: Some(Rights::Reads) }).await;
    far.does(Act::Rights(Rights::Reads)).await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    far.does(Act::Rights(Rights::All)).await;
    quiet(&mut far).await;
    let rights = rows(&far)[&new].rights.map(|it| it.rights);
    assert_eq!(rights, Some(Rights::Reads), "what was chosen for it is forgotten there");
}

/// Point 4. Neither a guest in it nor a helper makes one go, and one with others in it stays.
#[tokio::test]
async fn read_no_guest_sends_one_away_and_one_with_guests_stays() {
    let (it, mut near, far) = Two::new().await;
    near.open(it.boss);
    asks(&mut near, it.boss, "say One").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
    let host = desk(&mut near, it.boss).await.host;
    let mut ada = people::guest(&it, &mut near, it.boss).await;
    let new = ThingId::new();
    for seat in [&mut ada, &mut near] {
        let no = seat.act(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        assert!(matches!(no, Outcome::No(_)), "{no:?}");
    }
    quiet(&mut near).await;
    assert!(rows(&near)[&it.boss].elsewhere.is_none() && !rows(&far).contains_key(&new));
}

/// Point 4. Somebody is let in after the press, while it still works. Then it stays as well.
#[tokio::test]
async fn read_one_that_others_came_into_after_the_press_stays() {
    let (it, mut near, mut far) = Two::new().await;
    near.open(it.boss);
    let host = desk(&mut near, it.boss).await.host;
    asks(&mut near, it.boss, "hold\nsay One").await;
    until_row(&mut near, it.boss, "it works", Thing::busy).await;
    until_told(&it, 0, "hold").await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    let _ada = people::guest(&it, &mut near, it.boss).await;
    std::fs::write(it.folders[0].path().join("go"), "").unwrap();
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
    let over = |it: &Thing| it.elsewhere.is_none() || way(it) == Some(Leaving::Went);
    until_row(&mut near, it.boss, "it is over", over).await;
    quiet(&mut near).await;
    quiet(&mut far).await;
    let (here, there) = (way(&rows(&near)[&it.boss]), rows(&far).contains_key(&new));
    assert_eq!((here, there), (None, false), "it went away from under the others");
}

/// Point 5. The disk there is full just when it becomes that computer's own. The project there is as it was, or it is there.
#[tokio::test]
async fn read_a_full_disk_when_it_is_handed_over_leaves_both_as_they_were() {
    let (it, mut near, _far) = Two::new().await;
    let pasted = it.folders[0].path().join("pasted").join(ThingId::new().0.simple().to_string()).join("list.txt");
    std::fs::create_dir_all(pasted.parent().unwrap()).unwrap();
    std::fs::write(&pasted, "a list\n").unwrap();
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Read", How::Next) else { panic!() };
    near.does(Act::Say {
        thing,
        item,
        text,
        files: vec![pasted.display().to_string()],
        pick,
        how,
        chosen,
        by_hand: vec![],
    })
    .await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "Read").await;
    wrote(&it, 0, "till.txt", "two\n");
    let host = desk(&mut near, it.boss).await.host;
    // Nothing can be written there where such files lie.
    std::fs::write(it.folders[1].path().join("pasted"), "").unwrap();
    near.does(Act::GoElsewhere { thing: it.boss, new: ThingId::new(), on: Some(host) }).await;
    until_row(&mut near, it.boss, "it is closed or stays", |it| {
        it.elsewhere.is_none() || way(it) == Some(Leaving::Closed)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    quiet(&mut near).await;
    let here = way(&rows(&near)[&it.boss]);
    assert_eq!((here, &*till(&it.shop(1))), (None, "one\n"), "closed here, and the project there is another one");
}

/// Point 5. It was closed here, and then that computer is no longer one of the person's. It is not lost for them.
#[tokio::test]
async fn read_one_that_was_handed_to_a_computer_that_is_no_longer_paired_can_be_had_back() {
    for _ in 0..8 {
        let (it, mut near, _far) = Two::new().await;
        let host = desk(&mut near, it.boss).await.host;
        it.wire.yours.store(1, SeqCst);
        near.does(Act::GoElsewhere { thing: it.boss, new: ThingId::new(), on: Some(host) }).await;
        let over = |it: &Thing| matches!(way(it), Some(Leaving::Closed | Leaving::Went));
        until_row(&mut near, it.boss, "it is closed here", over).await;
        it.wire.cut();
        quiet(&mut near).await;
        if way(&rows(&near)[&it.boss]) != Some(Leaving::Closed) {
            continue;
        }
        it.wire.paired.store(false, SeqCst);
        tokio::time::sleep(Duration::from_secs(8)).await;
        let back = near.act(Act::GoElsewhere { thing: it.boss, new: ThingId::new(), on: None }).await;
        assert!(!matches!(back, Outcome::No(_)), "{back:?}");
        // It goes on here, and says what the person has to know.
        near.open(it.boss);
        asks(&mut near, it.boss, "say Here").await;
        until_row(&mut near, it.boss, "it goes on here", |it| !it.busy() && it.line == "Here").await;
        let notes = notes(&it, 0, it.boss).await;
        assert_eq!(notes.last().unwrap(), "It goes on here again. It may go on at Desk too.");
        return;
    }
    panic!("it was never caught in between");
}

/// There another file may lie at the same place, and its agent would read that one.
#[tokio::test]
async fn a_file_of_this_computer_that_a_waiting_message_names_stays_and_is_named() {
    let (it, mut near, mut far) = Two::new().await;
    let host = desk(&mut near, it.boss).await.host;
    let outside = it.folders[0].path().join("elsewhere on this one.txt");
    std::fs::write(&outside, "only here\n").unwrap();
    near.does(say(it.boss, "hold\nsay One", How::Next)).await;
    until_told(&it, 0, "hold").await;
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Two", How::Next) else { panic!() };
    let inside = it.shop(0).join("till.txt").display().to_string();
    let files = vec![outside.display().to_string(), inside];
    near.does(Act::Say { thing, item, text, files, pick, how, chosen, by_hand: vec![] }).await;
    let place = desk(&mut near, it.boss).await;
    assert_eq!(place.stays, ["elsewhere on this one.txt"]);
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    std::fs::write(it.folders[0].path().join("go"), "").unwrap();
    gone(&mut near, &mut far, (it.boss, new)).await;
    until_row(&mut far, new, "what waited is done there", |it| !it.busy() && it.line == "Two").await;
    far.open(new);
    until(&mut far, "the talk", |s| !all_said(&s.items(), new).is_empty()).await;
    let files = far.items().into_iter().filter(|it| it.thing == new).find_map(|it| match it.body {
        Body::Said(said) if said.text == "say Two" => Some(said.files),
        _ => None,
    });
    assert_eq!(files.unwrap(), [it.shop(1).join("till.txt").display().to_string()]);
    let notes = notes(&it, 1, new).await;
    assert!(notes.iter().any(|it| it.contains("Stayed there: elsewhere on this one.txt.")), "{notes:?}");
}

/// What another paired computer says to the second one, in place of the first.
async fn another_says(it: &Two, what: Arrives) -> Looked {
    let door = it.wire.door.lock().unwrap().clone().unwrap();
    let (near, far) = tokio::io::duplex(1 << 16);
    let active = Box::new(|| true);
    let far = Accepted { stream: Box::new(far), thread: None, who: Some("a third".into()), active };
    door.send(far).await.map_err(drop).unwrap();
    let (mut ear, line, send) = nova_link::open(Box::new(near));
    let _still = tokio::spawn(send);
    let first = Helps::Look { repo: None, stands: false, room_for: None, takes: None, arrives: Some(what) };
    line.send(nova_link::Out::words(&Between::Helpers(first)).unwrap());
    timeout(LONG_ENOUGH, ear.next::<Looked>()).await.unwrap().unwrap()
}

/// Only the computer that it came from says that it begins, or that it does not come.
#[tokio::test]
async fn another_computer_says_nothing_of_one_that_comes() {
    for _ in 0..8 {
        let (it, mut near, mut far) = Two::new().await;
        let host = desk(&mut near, it.boss).await.host;
        let new = ThingId::new();
        it.wire.yours.store(1, SeqCst);
        near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        let over = |it: &Thing| matches!(way(it), Some(Leaving::Closed | Leaving::Went));
        until_row(&mut near, it.boss, "it is closed here", over).await;
        it.wire.cut();
        quiet(&mut near).await;
        quiet(&mut far).await;
        if way(&rows(&near)[&it.boss]) != Some(Leaving::Closed) || rows(&far).contains_key(&new) {
            continue;
        }
        let no = another_says(&it, Arrives::Yours(new)).await;
        assert!(matches!(no, Looked::No(_)), "{no:?}");
        another_says(&it, Arrives::Stays(new)).await;
        quiet(&mut far).await;
        assert!(!rows(&far).contains_key(&new), "another one began it");
        it.wire.yours.store(0, SeqCst);
        it.wire.mend();
        gone(&mut near, &mut far, (it.boss, new)).await;
        return;
    }
    panic!("it was never caught in between");
}

// The same reader, of what was mended since.

/// All of a session that went over the line, as it is there.
fn went_over(it: &Two) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let heard = String::from_utf8_lossy(&it.wire.heard.lock().unwrap()).into_owned();
    let parts = heard.split("{\"part\":\"").skip(1).filter_map(|it| STANDARD.decode(it.split('"').next()?).ok());
    parts.map(|it| String::from_utf8_lossy(&it).into_owned()).collect()
}

/// With which of several sign-ins it worked here is nobody's business there: not in the row, not in a message.
#[tokio::test]
async fn read_the_sign_in_that_it_ran_with_does_not_go_over_the_line() {
    let (mut it, near, mut far) = Two::new().await;
    drop(near);
    it.ends(0);
    let accounts = it.folders[0].path().join("accounts");
    std::fs::create_dir_all(&accounts).unwrap();
    it.starts(0);
    let mut near = it.seat(0).await;
    asks(&mut near, it.boss, "say Zero").await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "Zero").await;
    let (agent, account) = (String::from("pretend"), String::from("2"));
    near.does(Act::Account(DoAccount::New { agent: agent.clone(), account: account.clone() })).await;
    std::fs::write(accounts.join("pretend-2/in"), "").unwrap();
    let second = |it: &Accounts| it.get("2").is_some_and(|it| it.signed_in == Some(true));
    let is_in = async {
        while !near.heard.iter().any(|it| {
            matches!(it, Down::Got { got: Ok(Got::Agents(all)), .. }
                if all.iter().any(|it| it.accounts.as_ref().is_some_and(second)))
        }) {
            near.up(&Up::Get { id: 9_999, get: Get::Agents });
            while timeout(Duration::from_millis(50), near.hear()).await.is_ok() {}
        }
    };
    timeout(LONG_ENOUGH, is_in).await.expect("the second sign-in");
    near.does(Act::Account(DoAccount::Use { agent, account })).await;
    asks(&mut near, it.boss, "say One").await;
    let row = until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
    assert_eq!(row.account.as_deref(), Some("pretend@2"), "else this proves nothing");

    let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    gone(&mut near, &mut far, (it.boss, new)).await;
    let all = went_over(&it);
    assert!(all.contains("say One"), "the talk went");
    let at: Vec<_> = all.match_indices("pretend@2").map(|it| &all[it.0.saturating_sub(60)..it.0 + 9]).collect();
    assert_eq!(at, Vec::<&str>::new());
}

/// A message that waits names a key of its project. That one stays, and over there the same path is another key.
#[tokio::test]
async fn read_a_message_that_waits_does_not_take_what_stayed_from_the_project_there() {
    let (it, mut near, mut far) = Two::new().await;
    wrote(&it, 0, ".env", "KEY=here\n");
    std::fs::write(it.shop(1).join(".git/info/exclude"), ".env\n").unwrap();
    wrote(&it, 1, ".env", "KEY=there\n");
    let host = desk(&mut near, it.boss).await.host;
    near.does(say(it.boss, "hold\nsay One", How::Next)).await;
    until_told(&it, 0, "hold").await;
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Two", How::Next) else { panic!() };
    let files = [".env", "till.txt"].map(|name| it.shop(0).join(name).display().to_string()).to_vec();
    near.does(Act::Say { thing, item, text, files, pick, how, chosen, by_hand: vec![] }).await;
    let new = ThingId::new();
    near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
    std::fs::write(it.folders[0].path().join("go"), "").unwrap();
    gone(&mut near, &mut far, (it.boss, new)).await;
    until_row(&mut far, new, "what waited is done there", |it| !it.busy() && it.line == "Two").await;
    far.open(new);
    until(&mut far, "the talk", |s| !all_said(&s.items(), new).is_empty()).await;
    let files = far.items().into_iter().filter(|it| it.thing == new).find_map(|it| match it.body {
        Body::Said(said) if said.text == "say Two" => Some(said.files),
        _ => None,
    });
    assert_eq!(files.unwrap(), [it.shop(1).join("till.txt").display().to_string()]);
}

/// It goes on here after that computer was taken away, and later it goes there all the same. What lay there of the first
/// time is thrown away a day later, and nothing of the second one with it.
#[tokio::test]
async fn read_what_is_left_of_a_first_time_takes_nothing_from_the_second() {
    let (mut it, mut near, mut far) = Two::new().await;
    let below = format!("{}/list.txt", ThingId::new().0.simple());
    let [here, there] = [0, 1].map(|which| it.folders[which].path().join("pasted").join(&below));
    std::fs::create_dir_all(here.parent().unwrap()).unwrap();
    std::fs::write(&here, "a list\n").unwrap();
    let Act::Say { thing, item, text, pick, how, chosen, .. } = say(it.boss, "say Read", How::Next) else { panic!() };
    near.does(Act::Say {
        thing,
        item,
        text,
        files: vec![here.display().to_string()],
        pick,
        how,
        chosen,
        by_hand: vec![],
    })
    .await;
    until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "Read").await;

    it.wire.yours.store(1, SeqCst);
    let (first, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
    near.does(Act::GoElsewhere { thing: it.boss, new: first, on: Some(host) }).await;
    until_row(&mut near, it.boss, "it is closed here", |it| way(it) == Some(Leaving::Closed)).await;
    it.wire.paired.store(false, SeqCst);
    until_row(&mut near, it.boss, "nobody gets there", |it| way(it) == Some(Leaving::Lost)).await;
    near.does(Act::GoElsewhere { thing: it.boss, new: first, on: None }).await;
    asks(&mut near, it.boss, "say Here").await;
    until_row(&mut near, it.boss, "it goes on here", |it| !it.busy() && it.line == "Here").await;

    // Paired again. Nobody tells it to begin the first one, and the second one is there.
    it.wire.paired.store(true, SeqCst);
    it.wire.yours.store(0, SeqCst);
    let second = ThingId::new();
    let place = async {
        loop {
            let it = desk(&mut near, it.boss).await;
            if it.why.is_none() {
                return it;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let host = timeout(LONG_ENOUGH, place).await.expect("it is there again").host;
    near.does(Act::GoElsewhere { thing: it.boss, new: second, on: Some(host) }).await;
    gone(&mut near, &mut far, (it.boss, second)).await;
    assert!(!rows(&far).contains_key(&first) && there.exists());

    drop(far);
    it.ends(1);
    let mut store = nova_store::Store::open(&it.folders[1].path().join("nova.db")).unwrap();
    let ages = |w: &mut nova_store::Write| {
        let mut it = w.kept::<serde_json::Value>("comes from elsewhere", first.0)?.expect("it lies there");
        it["at"] = (it["at"].as_i64().unwrap() - 2 * 24 * 60 * 60 * 1_000).into();
        w.keep("comes from elsewhere", first.0, Some(&it))
    };
    store.write(nova_store::Keep::Disk, ages).unwrap();
    drop(store);
    it.starts(1);
    let mut far = it.seat(1).await;
    let comes = it.folders[1].path().join("comes");
    let swept = async {
        while std::fs::read_dir(&comes).map_or(0, Iterator::count) > 0 {
            quiet(&mut far).await;
        }
    };
    timeout(LONG_ENOUGH, swept).await.expect("the first one goes");
    assert!(there.exists(), "the second one lost what the person gave it");
}

/// What the other one that reads asks: whoever presses what, one of the two goes on and never both.
mod writes {
    use super::*;

    async fn went(it: &Two, near: &mut Seat, far: &mut Seat, old: ThingId) -> ThingId {
        let (new, host) = (ThingId::new(), desk(near, old).await.host);
        near.does(Act::GoElsewhere { thing: old, new, on: Some(host) }).await;
        gone(near, far, (old, new)).await;
        let _ = it;
        new
    }

    /// A plan that nobody began stands at the computer that was left. Pressed there its helpers work in the old folder.
    #[tokio::test]
    async fn a_plan_of_one_that_went_does_not_begin_here() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        let steps = json!([{"words": "say Counted them", "helper": true}, {"words": "say Next"}]);
        asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
        until(&mut near, "the plan", |s| plan(s).is_some()).await;
        until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
        assert!(desk(&mut near, it.boss).await.plan, "it stays, and that is said before anybody presses");
        let new = went(&it, &mut near, &mut far, it.boss).await;
        let says = notes(&it, 1, new).await;
        assert!(says.iter().any(|it| it.contains("Its plan stayed there.")), "{says:?}");
        quiet(&mut far).await;
        println!("plan there: {:?}", plan(&far).map(|it| (it.thing == new, it.steps.len())));
        println!("said there: {:?}", notes(&it, 1, new).await);
        let begun = near.act(Act::Plan(plan(&near).unwrap().start())).await;
        quiet(&mut near).await;
        println!("{begun:?}, {:?}", plan(&near).unwrap().steps.iter().map(|it| &it.state).collect::<Vec<_>>());
        assert!(helpers(&near, it.boss).is_empty(), "a helper works here for one that went");
        assert!(matches!(begun, Outcome::No(_)), "{begun:?}");
    }

    /// A plan at work: it waits for it, or what it began ends.
    #[tokio::test]
    async fn a_plan_at_work_does_not_go_on_here() {
        for stops in [false, true] {
            let (it, mut near, mut far) = Two::new().await;
            near.open(it.boss);
            let steps =
                json!([{"words": "hold\nsay Counted them", "helper": true}, {"words": "say Next", "helper": true}]);
            asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
            until(&mut near, "the plan", |s| plan(s).is_some()).await;
            until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
            near.does(Act::Plan(plan(&near).unwrap().start())).await;
            until(&mut near, "at work", |s| plan(s).unwrap().steps[0].at_work()).await;
            let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
            near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
            quiet(&mut near).await;
            assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Waits));
            if stops {
                println!("{:?}", near.act(Act::Stop { thing: it.boss }).await);
            } else {
                std::fs::write(it.folders[0].path().join("go"), "").unwrap();
            }
            gone(&mut near, &mut far, (it.boss, new)).await;
            quiet(&mut near).await;
            let states: Vec<_> = plan(&near).unwrap().steps.iter().map(|it| it.state.clone()).collect();
            let works: Vec<_> = helpers(&near, it.boss).iter().map(|it| (it.name.clone(), it.busy())).collect();
            println!("stops {stops}: {states:?} {works:?}");
            assert!(works.iter().all(|it| !it.1), "stops {stops}: {works:?}");
        }
    }

    /// Stop has it go now. Then nobody works for it in the folder that it left, or it waits for who does.
    #[tokio::test]
    async fn no_helper_works_on_here_after_it_went() {
        for presses in [1, 2] {
            let (it, mut near, mut far) = Two::new().await;
            near.open(it.boss);
            let words =
                format!("{}\nsay On it", tool("start", json!({"name": "Counts", "words": "hold\nsay Forty two"})));
            near.does(say(it.boss, &words, How::Next)).await;
            helper(&mut near, it.boss, "Counts").await;
            until_told(&it, 0, "hold").await;
            near.until_said("On it").await;
            until_row(&mut near, it.boss, "its turn is over", |it| it.line == "Waits for Counts").await;
            let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
            near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
            quiet(&mut near).await;
            assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Waits), "it waits for its helper");
            for _ in 0..presses {
                println!("{:?}", near.act(Act::Stop { thing: it.boss }).await);
            }
            quiet(&mut near).await;
            quiet(&mut near).await;
            let went = way(&rows(&near)[&it.boss]) == Some(Leaving::Went);
            let works: Vec<_> = helpers(&near, it.boss).iter().map(|it| (it.name.clone(), it.busy() && went)).collect();
            println!("went {went}, {:?}", rows(&near)[&it.boss].line);
            std::fs::write(it.folders[0].path().join("go"), "").unwrap();
            gone(&mut near, &mut far, (it.boss, new)).await;
            quiet(&mut near).await;
            far.open(new);
            quiet(&mut far).await;
            let heard = |s: &Seat, of| {
                s.items().iter().any(|i| i.thing == of && format!("{:?}", i.body).contains("Forty two is") || i.thing == of && matches!(&i.body, Body::Said(s) if s.text.contains("Forty two") && !s.text.contains("tool")))
            };
            println!("its answer: here {}, there {}", heard(&near, it.boss), heard(&far, new));
            assert!(works.iter().all(|it| !it.1), "it went and {works:?} works on here");
        }
    }

    /// All lies there and it is closed here, and that computer never comes back: one true sentence, and one way on.
    #[tokio::test]
    async fn one_that_is_closed_here_and_whose_computer_is_taken_back_has_a_way_on() {
        for answer_lost in [false, true] {
            let (it, mut near, mut far) = Two::new().await;
            it.wire.yours.store(if answer_lost { 2 } else { 1 }, SeqCst);
            let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
            near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
            until_row(&mut near, it.boss, "it is closed here", |it| way(it) == Some(Leaving::Closed)).await;
            quiet(&mut far).await;
            it.wire.cut();
            it.wire.paired.store(false, SeqCst);
            tokio::time::sleep(Duration::from_secs(3)).await;
            quiet(&mut near).await;
            assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Lost));
            let says = near.says(it.boss, "say Mine").await;
            let stays = near.act(Act::GoElsewhere { thing: it.boss, new, on: None }).await;
            let theirs = far.says(new, "say Theirs").await;
            println!("answer lost {answer_lost}\nsay: {says:?}\nstay: {stays:?}\nthere: {theirs:?}");
            assert!([&says, &stays].iter().any(|it| matches!(it, Outcome::Ok)), "nobody can go on with it here");
        }
    }

    /// Twice, out of two windows, and while it goes: it is there once.
    #[tokio::test]
    async fn two_presses_make_one() {
        let (it, mut near, mut far) = Two::new().await;
        let mut other = it.seat(0).await;
        let host = desk(&mut near, it.boss).await.host;
        let news = [ThingId::new(), ThingId::new()];
        let before = rows(&far).len();
        let press = |new| Act::GoElsewhere { thing: it.boss, new, on: Some(host) };
        let (a, b) = tokio::join!(near.act(press(news[0])), other.act(press(news[1])));
        println!("{a:?} {b:?}");
        assert!(matches!((&a, &b), (Outcome::Ok, Outcome::No(_)) | (Outcome::No(_), Outcome::Ok)));
        let new = if matches!(a, Outcome::Ok) { news[0] } else { news[1] };
        gone(&mut near, &mut far, (it.boss, new)).await;
        println!("{:?}", near.act(press(ThingId::new())).await);
        quiet(&mut far).await;
        assert_eq!(rows(&far).len(), before + 1, "{:?}", rows(&far).values().map(|it| &it.name).collect::<Vec<_>>());
    }

    /// Stay and go by turns as quick as one can: in the end it is at one of them, and the word that waits is done once.
    #[tokio::test]
    async fn go_and_stay_by_turns_end_with_one() {
        for round in 0..8_u64 {
            let (it, mut near, mut far) = Two::new().await;
            let host = desk(&mut near, it.boss).await.host;
            let mut last = None;
            for turn in 0..6_u64 {
                let new = ThingId::new();
                if matches!(near.act(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await, Outcome::Ok) {
                    last = Some(new);
                }
                tokio::time::sleep(Duration::from_millis((round * 37 + turn * 53) % 190)).await;
                near.act(Act::GoElsewhere { thing: it.boss, new, on: None }).await;
            }
            let over = |it: &Thing| it.elsewhere.as_ref().is_none_or(|it| it.way == Leaving::Went);
            let row = until_row(&mut near, it.boss, "it is settled", over).await;
            let here = near.says(it.boss, "say Mine").await;
            quiet(&mut far).await;
            let there: Vec<_> = rows(&far).into_values().filter(|it| it.name == "Boss").map(|it| it.id).collect();
            println!("{round}: went {} there {}", row.elsewhere.is_some(), there.len());
            match row.elsewhere {
                Some(to) => assert!(there == [to.thing] && Some(to.thing) == last && matches!(here, Outcome::No(_))),
                None => assert!(there.is_empty() && matches!(here, Outcome::Ok), "{there:?} {here:?}"),
            }
        }
    }

    /// There, and back again: each one that was left leads on, and only the last one writes.
    #[tokio::test]
    async fn one_that_goes_back_again_writes_in_one_place() {
        let (it, mut near, mut far) = Two::new().await;
        asks(&mut near, it.boss, "say One").await;
        until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
        let there = went(&it, &mut near, &mut far, it.boss).await;
        asks(&mut far, there, "say Two").await;
        until_row(&mut far, there, "it rests", |it| !it.busy() && it.line == "Two").await;
        wrote(&it, 1, "till.txt", "two\n");
        it.wire.both.store(true, SeqCst);
        let all = places(&mut far, there).await.unwrap();
        println!("{all:?}");
        let host = all.iter().find(|it| it.why.is_none()).map(|it| it.host).expect("the first one");
        let back = ThingId::new();
        far.does(Act::GoElsewhere { thing: there, new: back, on: Some(host) }).await;
        gone(&mut far, &mut near, (there, back)).await;
        for (seat, old) in [(&mut near, it.boss), (&mut far, there)] {
            assert!(matches!(seat.says(old, "say Late").await, Outcome::No(_)));
        }
        near.does(say(back, "say Three", How::Next)).await;
        until_row(&mut near, back, "it goes on", |it| it.line == "Three").await;
        println!("{:?}", notes(&it, 0, back).await);
    }

    /// The old one sleeps for two days at the worst moment. That computer threw it away, so it goes on here, and once.
    #[tokio::test]
    async fn two_days_between_the_two_leave_it_here() {
        let (mut it, mut near, far) = Two::new().await;
        drop(far);
        it.wire.yours.store(1, SeqCst);
        let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
        near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        until_row(&mut near, it.boss, "it is closed here", |it| way(it) == Some(Leaving::Closed)).await;
        it.wire.cut();
        it.ends(1);
        let mut store = nova_store::Store::open(&it.folders[1].path().join("nova.db")).unwrap();
        let ages = |w: &mut nova_store::Write| {
            let mut it = w.kept::<serde_json::Value>("comes from elsewhere", new.0)?.expect("it lies there");
            it["at"] = (it["at"].as_i64().unwrap() - 2 * 24 * 60 * 60 * 1_000).into();
            w.keep("comes from elsewhere", new.0, Some(&it))
        };
        store.write(nova_store::Keep::Disk, ages).unwrap();
        drop(store);
        it.starts(1);
        let mut far = it.seat(1).await;
        quiet(&mut far).await;
        it.wire.yours.store(0, SeqCst);
        it.wire.mend();
        until_row(&mut near, it.boss, "it stays", |it| it.elsewhere.is_none()).await;
        println!("{:?}", notes(&it, 0, it.boss).await);
        near.does(say(it.boss, "say Mine", How::Next)).await;
        until_row(&mut near, it.boss, "it goes on", |it| it.line == "Mine").await;
        assert!(!rows(&far).contains_key(&new));
        nothing_left(&it, 1);
    }

    /// It began there and only the answer is lost, and both sleep and wake. It is never here as well.
    #[tokio::test]
    async fn an_answer_that_is_lost_leaves_it_there_alone() {
        let (mut it, mut near, mut far) = Two::new().await;
        it.wire.yours.store(2, SeqCst);
        let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
        near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
        until_row(&mut near, it.boss, "it is closed here", |it| way(it) == Some(Leaving::Closed)).await;
        until_row(&mut far, new, "it is there", |_| true).await;
        asks(&mut far, new, "say Theirs").await;
        until_row(&mut far, new, "it works there", |it| it.line == "Theirs").await;
        assert!(matches!(near.says(it.boss, "say Mine").await, Outcome::No(_)));
        drop((near, far));
        it.ends(0);
        it.ends(1);
        it.starts(0);
        it.starts(1);
        it.wire.yours.store(0, SeqCst);
        let (mut near, mut far) = (it.seat(0).await, it.seat(1).await);
        gone(&mut near, &mut far, (it.boss, new)).await;
        assert!(matches!(near.says(it.boss, "say Mine").await, Outcome::No(_)));
        assert_eq!(rows(&far)[&new].line, "Theirs");
    }

    /// Its agent asked and rests. It goes when that is answered, and a Stop has it go without the question.
    #[tokio::test]
    async fn a_question_that_stands_open_is_answered_here_or_over() {
        for stops in [false, true] {
            let (it, mut near, mut far) = Two::new().await;
            near.open(it.boss);
            asks(&mut near, it.boss, &tool("ask", json!({"question": "Which till?"}))).await;
            until_row(&mut near, it.boss, "it asks", |it| it.mark == Mark::Asks).await;
            let (new, host) = (ThingId::new(), desk(&mut near, it.boss).await.host);
            near.does(Act::GoElsewhere { thing: it.boss, new, on: Some(host) }).await;
            quiet(&mut near).await;
            assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Waits));
            let ask = |s: &Seat| {
                s.items().into_iter().rev().find_map(|i| if let Body::Ask(it) = i.body { Some(it) } else { None })
            };
            if stops {
                println!("{:?}", near.act(Act::Stop { thing: it.boss }).await);
            } else {
                let ask = ask(&near).unwrap().id;
                near.does(Act::Answer { ask, answer: Answer::Words("say Left".into()) }).await;
            }
            gone(&mut near, &mut far, (it.boss, new)).await;
            far.open(new);
            quiet(&mut far).await;
            let there = ask(&far).expect("the question");
            println!("stops {stops}: {:?}, {:?}", there.state, rows(&far)[&new].mark);
            assert!(!matches!(there.state, AskState::Open), "nobody waits for its answer any more");
        }
    }

    /// Who helped it stays here. Whoever speaks to that one by mistake works on in the folder that was left.
    #[tokio::test]
    async fn nobody_goes_on_here_with_a_helper_of_one_that_went() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        asks(&mut near, it.boss, &tool("start", json!({"name": "Counts", "words": "say Forty two"}))).await;
        let helper = helper(&mut near, it.boss, "Counts").await.id;
        until_row(&mut near, helper, "it is done", |it| !it.busy() && it.line == "Forty two").await;
        until_row(&mut near, it.boss, "it heard it", |it| !it.busy()).await;
        went(&it, &mut near, &mut far, it.boss).await;
        let says = near.says(helper, "say Once more").await;
        quiet(&mut near).await;
        println!("{says:?}, {:?}", rows(&near)[&helper].line);
        assert!(matches!(says, Outcome::No(_)), "it works on here for one that went");
    }

    /// All that could bring the old one back to life says no, with where it is.
    #[tokio::test]
    async fn no_press_brings_the_old_one_back_to_life() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        asks(&mut near, it.boss, "say One").await;
        until_row(&mut near, it.boss, "it rests", |it| !it.busy() && it.line == "One").await;
        let said = near.items().into_iter().find(|it| matches!(it.body, Body::Said(_))).unwrap().id;
        went(&it, &mut near, &mut far, it.boss).await;
        let told = it.told(0);
        let pick = Pick { agent: "pretend".into(), model: None, effort: None };
        let all = [
            Act::SendAgain { item: said },
            Act::SendAgainWith { item: said, pick: pick.clone() },
            Act::SendNow { item: said },
            Act::TakeBack { item: said },
            Act::Switch { thing: it.boss, pick: pick.clone() },
            Act::Shorten { thing: it.boss },
            Act::Stop { thing: it.boss },
            Act::GoOn { thing: it.boss, new: ThingId::new(), on: None },
            Act::StartNow { thing: it.boss, at: None },
            Act::Pick { id: it.boss, pick },
            Act::NameAnew { id: it.boss },
        ];
        for act in all {
            println!("{act:?}: {:?}", near.act(act.clone()).await);
        }
        quiet(&mut near).await;
        let row = rows(&near)[&it.boss].clone();
        assert!(!row.busy() && way(&row) == Some(Leaving::Went), "{row:?}");
        assert_eq!(it.told(0), told);
    }
}

/// The last reading: what the mends of the first one leave open, and the whole way as a person goes it.
mod again {
    use super::*;

    async fn goes(near: &mut Seat, old: ThingId) -> ThingId {
        let (new, host) = (ThingId::new(), desk(near, old).await.host);
        near.does(Act::GoElsewhere { thing: old, new, on: Some(host) }).await;
        new
    }

    fn go(it: &Two) {
        std::fs::write(it.folders[0].path().join("go"), "").unwrap();
    }

    /// A helper has a helper of its own. That one works in the folder too.
    #[tokio::test]
    async fn nobody_deeper_down_works_on_here_after_it_went() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        let deep = format!("{}\nsay Given on", tool("start", json!({"name": "Deep", "words": "hold\nsay Forty two"})));
        near.does(say(
            it.boss,
            &format!("{}\nsay On it", tool("start", json!({"name": "Counts", "words": deep}))),
            How::Next,
        ))
        .await;
        let first = helper(&mut near, it.boss, "Counts").await.id;
        let deep = helper(&mut near, first, "Deep").await.id;
        until_told(&it, 0, "hold").await;
        until_row(&mut near, first, "it gave it on", |it| it.line == "Waits for Deep").await;
        near.does(Act::Stop { thing: first }).await;
        until_row(&mut near, first, "it is stopped", |it| !it.busy()).await;
        quiet(&mut near).await;
        let new = goes(&mut near, it.boss).await;
        quiet(&mut near).await;
        quiet(&mut near).await;
        let (went, works) = (way(&rows(&near)[&it.boss]) == Some(Leaving::Went), rows(&near)[&deep].busy());
        assert!(works && !went, "went {went}, the helper of its helper works {works}");
        go(&it);
        gone(&mut near, &mut far, (it.boss, new)).await;
        until_row(&mut near, deep, "it rests", |it| !it.busy()).await;
        let says = near.says(deep, "say Once more").await;
        quiet(&mut near).await;
        assert!(matches!(says, Outcome::No(_)), "it works on here for one that went: {says:?}");
    }

    /// A helper asks the person. It is waited for, also after Stop, and its question can be answered here as long as it stands.
    #[tokio::test]
    async fn what_a_helper_asks_is_answered_before_it_goes() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        let words = json!({"name": "Counts", "words": tool("ask", json!({"question": "Which till?"}))});
        near.does(say(it.boss, &format!("{}\nsay On it", tool("start", words)), How::Next)).await;
        let helper = helper(&mut near, it.boss, "Counts").await.id;
        until_row(&mut near, helper, "it asks", |it| it.mark == Mark::Asks).await;
        until_row(&mut near, it.boss, "its turn is over", |it| it.line == "Waits for Counts").await;
        let new = goes(&mut near, it.boss).await;
        near.does(Act::Stop { thing: it.boss }).await;
        quiet(&mut near).await;
        assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Waits));
        near.open(helper);
        let asks =
            |s: &Seat| s.items().into_iter().find_map(|i| if let Body::Ask(it) = i.body { Some(it.id) } else { None });
        until(&mut near, "its question", |s| asks(s).is_some()).await;
        near.does(Act::Answer { ask: asks(&near).unwrap(), answer: Answer::Words("say Left".into()) }).await;
        gone(&mut near, &mut far, (it.boss, new)).await;
        assert!(!rows(&near).values().any(|it| it.mark == Mark::Asks || it.busy()), "nobody asks or works here");
    }

    /// From the press to the talk over there and back, with a plan, a helper and a message that waits.
    #[tokio::test]
    async fn the_whole_way_there_and_back() {
        let (it, mut near, mut far) = Two::new().await;
        near.open(it.boss);
        let steps = json!([{"words": "say Counted", "helper": true}, {"words": "say Next"}]);
        asks(&mut near, it.boss, &tool("plan", json!({"title": "Till", "steps": steps}))).await;
        until(&mut near, "the plan", |s| plan(s).is_some()).await;
        until_row(&mut near, it.boss, "its turn is over", |it| !it.busy()).await;
        let words = format!("{}\nhold\nsay On it", tool("start", json!({"name": "Counts", "words": "say Forty two"})));
        near.does(say(it.boss, &words, How::Next)).await;
        helper(&mut near, it.boss, "Counts").await;
        until_told(&it, 0, "hold").await;
        near.does(say(it.boss, "say The message that waited", How::Next)).await;
        wrote(&it, 0, "till.txt", "counted\n");
        let place = desk(&mut near, it.boss).await;
        println!("{place:?}");
        let new = goes(&mut near, it.boss).await;
        quiet(&mut near).await;
        assert_eq!(way(&rows(&near)[&it.boss]), Some(Leaving::Waits));
        assert!(!rows(&far).contains_key(&new));
        go(&it);
        gone(&mut near, &mut far, (it.boss, new)).await;
        far.open(new);
        until_row(&mut far, new, "the message goes over there", |it| {
            !it.busy() && it.line == "The message that waited"
        })
        .await;
        let said = all_said(&far.items(), new);
        println!("{said:#?}");
        let many = |said: &[(u64, String)], what: &str| said.iter().filter(|it| it.1 == what).count();
        for what in ["On it", "say The message that waited", "The message that waited"] {
            assert_eq!(many(&said, what), 1, "{what}");
        }
        quiet(&mut near).await;
        assert!(
            !all_said(&near.items(), it.boss).iter().any(|it| it.1 == "The message that waited"),
            "it went here too"
        );
        let row = &rows(&far)[&new];
        assert_eq!((row.name.as_str(), way(row)), (rows(&near)[&it.boss].name.as_str(), None));
        asks(&mut far, new, "say Two").await;
        until_row(&mut far, new, "it rests", |it| !it.busy() && it.line == "Two").await;
        it.wire.both.store(true, SeqCst);
        let all = places(&mut far, new).await.unwrap();
        let host = all.iter().find(|it| it.why.is_none()).map(|it| it.host).expect("the first one");
        let back = ThingId::new();
        far.does(Act::GoElsewhere { thing: new, new: back, on: Some(host) }).await;
        gone(&mut far, &mut near, (new, back)).await;
        near.open(back);
        asks(&mut near, back, "say Three").await;
        until_row(&mut near, back, "it goes on", |it| !it.busy() && it.line == "Three").await;
        let said = all_said(&near.items(), back);
        println!("{said:#?}\n{:#?}", notes(&it, 0, back).await);
        for what in ["On it", "The message that waited", "Two", "Three"] {
            assert_eq!(many(&said, what), 1, "{what}");
        }
        let now = rows(&near);
        println!(
            "{:?}",
            now.values()
                .map(|it| (&it.name, &it.line, way(it), it.mark.clone(), it.from.is_some()))
                .collect::<Vec<_>>()
        );
        let writes = [(&mut near, it.boss, false), (&mut far, new, false)];
        for (seat, of, can) in writes {
            assert_eq!(matches!(seat.says(of, "say Late").await, Outcome::Ok), can);
        }
    }

    /// It goes on here because that computer was given away, and then the two are paired once more. What waited is said once
    /// here, and nothing closes it again.
    #[tokio::test]
    async fn one_that_goes_on_here_again_stays_open_when_the_two_are_paired_again() {
        for began in [false, true] {
            let (it, mut near, mut far) = Two::new().await;
            it.wire.yours.store(if began { 2 } else { 1 }, SeqCst);
            let new = goes(&mut near, it.boss).await;
            until_row(&mut near, it.boss, "it is closed here", |it| way(it) == Some(Leaving::Closed)).await;
            quiet(&mut far).await;
            it.wire.cut();
            it.wire.paired.store(false, SeqCst);
            until_row(&mut near, it.boss, "it is lost", |it| way(it) == Some(Leaving::Lost)).await;
            near.does(Act::GoElsewhere { thing: it.boss, new, on: None }).await;
            near.does(say(it.boss, "say Mine", How::Next)).await;
            until_row(&mut near, it.boss, "it goes on", |it| it.line == "Mine").await;
            it.wire.yours.store(0, SeqCst);
            it.wire.paired.store(true, SeqCst);
            it.wire.mend();
            tokio::time::sleep(Duration::from_secs(4)).await;
            quiet(&mut near).await;
            quiet(&mut far).await;
            assert_eq!(way(&rows(&near)[&it.boss]), None);
            println!("began {began}: there {:?}", rows(&far).get(&new).map(way));
            assert_eq!(rows(&far).contains_key(&new), began, "it begins there although it goes on here");
            near.does(say(it.boss, "say Still mine", How::Next)).await;
            until_row(&mut near, it.boss, "it goes on", |it| it.line == "Still mine").await;
        }
    }
}
