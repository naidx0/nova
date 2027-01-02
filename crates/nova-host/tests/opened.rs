//! What an agent opened goes away by itself when nobody needs it, and comes back when it is named.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    tools::{self, Deed, What, short},
    *,
};
use serde_json::json;

struct Place {
    w: Window,
    one: ThingId,
    _host: Engine,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

fn tool(name: &str, given: serde_json::Value) -> String {
    format!("tool {name} {given}")
}

fn site(n: usize) -> String {
    format!("https://shop.example/{n}")
}

impl Place {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let host = Engine::start(folder.path());
        let mut w = Window::open(folder.path());
        let (workspace, one, shop) = (WorkspaceId::new(), ThingId::new(), folder.path().join("shop"));
        std::fs::create_dir(&shop).unwrap();
        let shop = Some(shop.display().to_string());
        w.ok(Act::MakeWorkspace { id: workspace, name: "shop".into(), folder: shop }).await;
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        w.ok(Act::Make { id: one, workspace, kind, name: Some("Opens".into()) }).await;
        w.look_at(one).await;
        Self { folder, _host: host, w, one }
    }

    async fn does(&mut self, script: &str) -> Vec<String> {
        let (words, ends) = (self.w.words(self.one).len(), self.w.ends(self.one).len());
        self.w.say(self.one, script).await;
        let one = self.one;
        self.w.until("the end of the turn", |w| w.ends(one).len() > ends).await;
        self.w.words(one)[words..].iter().map(|it| it.to_string()).collect()
    }

    /// The person asked for these, so all of them stand beside. Gives what they became.
    async fn opens(&mut self, all: std::ops::Range<usize>) -> Vec<ThingId> {
        let script: Vec<_> = all.clone().map(|n| tool("open", json!({ "what": site(n), "asked": true }))).collect();
        let said = self.does(&script.join("\n")).await;
        assert!(said.iter().all(|it| it.starts_with("Opened ")), "{said:?}");
        all.map(|n| self.page(&site(n))).collect()
    }

    fn page(&self, address: &str) -> ThingId {
        let its = |it: &&Thing| matches!(&it.kind, Kind::Page { url, .. } if url == address);
        let all: Vec<_> = self.w.things.values().filter(its).map(|it| it.id).collect();
        assert_eq!(all.len(), 1, "one page for {address}");
        all[0]
    }

    fn away(&self, all: &[ThingId]) -> Vec<usize> {
        (0..all.len()).filter(|n| self.w.thing(all[*n]).settled).collect()
    }

    /// The last row of what it opened, as it goes to the window.
    fn row(&self) -> serde_json::Value {
        let did = |it: &Item| match &it.body {
            Body::Did(did) if did.what == What::Opened => Some((it.n, serde_json::to_value(did).unwrap())),
            _ => None,
        };
        self.w.items[&self.one].values().filter_map(did).max_by_key(|it| it.0).expect("a row").1
    }

    /// Lets the window do what it is asked for, and gives that and what the agent hears then.
    async fn shows(&mut self, what: &str) -> (tools::DoHere, String) {
        let (one, words, had) = (self.one, self.w.words(self.one).len(), self.w.heres.len());
        let ends = self.w.ends(one).len();
        self.w.say(one, &tool("open", json!({ "what": what, "asked": true }))).await;
        self.w.until("the window is asked", |w| w.heres.len() > had).await;
        let here = self.w.heres[had].clone();
        let answer = PageAnswer { ok: true, text: "Tabs: Diary".into(), ..PageAnswer::default() };
        self.w.send(Up::Paged { id: here.id, answer });
        self.w.until("the end of the turn", |w| w.ends(one).len() > ends).await;
        (here, self.w.words(one)[words].to_string())
    }

    fn open(&self) -> usize {
        self.w.things.values().filter(|it| it.from == Some(self.one) && !it.settled).count()
    }
}

#[tokio::test]
async fn of_thirty_pages_twenty_four_stay_and_those_that_are_needed_are_among_them() {
    let mut p = Place::new().await;
    let mut all = p.opens(0..5).await;
    // The first stands in front of the person, and they wrote something in the second.
    p.w.send(Up::Keeps(all[..2].to_vec()));
    p.w.ok(Act::Pin { id: all[2], pinned: true }).await;
    all.extend(p.opens(5..30).await);
    assert_eq!(p.open(), 24);
    assert_eq!(p.away(&all), [3, 4, 5, 6, 7, 8], "the longest unused, and none that somebody needs");
    // They are elsewhere now. What they have seen goes before what they have not.
    p.w.send(Up::Keeps(vec![]));
    let more = p.opens(30..31).await;
    assert_eq!(p.away(&all), [0, 3, 4, 5, 6, 7, 8]);
    assert!(!p.w.thing(more[0]).settled);
}

#[tokio::test]
async fn what_it_opened_for_itself_goes_first_then_what_was_seen_and_it_hears_what_went() {
    let mut p = Place::new().await;
    let mut all = p.opens(0..22).await;
    // The person looked at the sixth, and is elsewhere now.
    p.w.send(Up::Keeps(vec![all[5]]));
    p.w.send(Up::Keeps(vec![]));
    let one = p.one;
    let ends = p.w.ends(one).len();
    p.w.say(one, &tool("open", json!({"what": site(22), "read": true}))).await;
    p.w.until("the page", |w| w.things.values().any(|it| it.behind)).await;
    let own = p.page(&site(22));
    p.w.send(Up::Pages(vec![own]));
    p.w.until("a look", |w| w.pages.len() == 1).await;
    let answer = PageAnswer { ok: true, text: "Prices".into(), ..Default::default() };
    p.w.send(Up::Paged { id: p.w.pages[0].id, answer });
    p.w.until("the end", |w| w.ends(one).len() > ends).await;
    p.w.send(Up::Pages(vec![]));
    all.push(own);
    all.extend(p.opens(23..24).await);
    assert_eq!(p.away(&all), Vec::<usize>::new(), "as many as may stay");
    for (n, goes) in [(24, 22), (25, 5), (26, 0)] {
        let said = p.does(&tool("open", json!({ "what": site(n), "asked": true }))).await;
        let away = p.w.thing(all[goes]);
        assert!(said[0].ends_with(&format!(" Closed: {} \"{}\".", short(away.id.0), away.name)), "{said:?}");
    }
    assert_eq!((p.away(&all), p.open()), (vec![0, 5, 22], 24));
}

#[tokio::test]
async fn what_is_away_is_back_when_its_agent_names_it() {
    let mut p = Place::new().await;
    std::fs::write(p.folder.path().join("shop/notes.md"), "# Some notes").unwrap();
    p.does(&tool("open", json!({"what": "notes.md"}))).await;
    let notes = p.w.things.values().find(|it| it.name == "notes.md").unwrap().id;
    p.w.ok(Act::Settle { id: notes, settled: true, at: None }).await;
    let said = p.does(&tool("read", json!({ "what": short(notes.0) }))).await;
    assert!(said[0].contains("# Some notes"), "{said:?}");
    assert!(!p.w.thing(notes).settled);
}

/// It says only which pages are alive there, and one of these can be in front.
#[tokio::test]
async fn an_older_window_keeps_all_its_live_pages() {
    let mut p = Place::new().await;
    let mut all = p.opens(0..3).await;
    p.w.send(Up::Pages(vec![all[0]]));
    all.extend(p.opens(3..26).await);
    assert_eq!(p.away(&all), [1, 2]);
}

#[tokio::test]
async fn the_same_address_twice_is_one_page_open_or_away() {
    let mut p = Place::new().await;
    let page = p.opens(0..1).await[0];
    assert!(p.w.again.is_empty(), "the first time nothing is loaded anew");
    let again = tool("open", json!({"what": format!("{}/", site(0))}));
    let said = p.does(&again).await;
    assert!(said[0].contains(&short(page.0)), "{said:?}");
    p.w.until("loaded anew", |w| w.again == [page]).await;
    p.w.ok(Act::Settle { id: page, settled: true, at: None }).await;
    p.does(&again).await;
    p.w.until("loaded anew once more", |w| w.again == [page, page]).await;
    assert!(!p.w.thing(page).settled);
    assert_eq!(p.w.things.values().filter(|it| it.from == Some(p.one)).count(), 1);
}

#[tokio::test]
async fn it_puts_away_and_brings_back_several_by_id_or_name_and_all() {
    let mut p = Place::new().await;
    let all = p.opens(0..4).await;
    p.w.send(Up::Keeps(vec![all[3]]));
    let ids = format!("{}, {}", short(all[0].0), short(all[1].0));
    let settings = |what: &str, to: &str| tool("settings", json!({"what": what, "to": to}));
    let said = p.does(&settings("settle", &ids)).await;
    assert!(said[0].starts_with("Closed: "), "{said:?}");
    assert_eq!(p.away(&all), [0, 1]);
    let said = p.does(&settings("back", &short(all[1].0))).await;
    assert!(said[0].starts_with("Back: "), "{said:?}");
    assert_eq!(p.away(&all), [0]);
    // One that is not there: nothing is done by halves.
    let said = p.does(&settings("settle", &format!("{}, nothing", short(all[1].0)))).await;
    assert!(said[0].starts_with("No: ") && said[0].contains("nothing"), "{said:?}");
    assert_eq!(p.away(&all), [0]);
    let said = p.does(&settings("settle", "all")).await;
    assert!(said[0].contains("The person has these") && said[0].contains(&short(all[3].0)), "{said:?}");
    assert_eq!(p.away(&all), [0, 1, 2]);
    assert!(!p.w.thing(p.one).settled);
}

#[tokio::test]
async fn it_puts_away_what_it_opened_when_no_window_is_there() {
    let mut p = Place::new().await;
    let all = p.opens(0..3).await;
    let one = p.one;
    p.w.say(one, "proof\nwait").await;
    let words = p.w.words(one).len();
    p.w.until("its proof", |w| w.words(one).len() > words).await;
    let proof = p.w.words(one).last().unwrap().to_string();
    let Place { w, _host, folder, .. } = p;
    w.close().await;
    let mut raw = Raw::open(folder.path()).await;
    let to = format!("{}, {}", short(all[0].0), short(all[2].0));
    let want = json!({"settings": {"what": "settle", "to": to}});
    raw.say(&json!({"get": {"id": 1, "get": {"use": {"proof": proof, "id": ActId::new(), "want": want}}}}));
    let got = loop {
        if let Down::Got { got, .. } = raw.hear().await {
            break got;
        }
    };
    assert!(matches!(&got, Ok(Got::Used { text, .. }) if text.starts_with("Closed: ")), "{got:?}");
    let mut w = Window::open(folder.path());
    w.until("both away", |w| {
        all.iter().map(|it| w.things.get(it).map(|it| it.settled)).eq([Some(true), Some(false), Some(true)])
    })
    .await;
}

/// What nobody asked for stands beside once in a turn. The rest are rows, and a press on one of them leads there.
#[tokio::test]
async fn of_what_nobody_asked_for_one_in_a_turn_stands_beside() {
    let mut p = Place::new().await;
    let open = |n: usize| tool("open", json!({ "what": site(n) }));
    let asked = tool("open", json!({ "what": site(3), "asked": true }));
    let said = p.does(&[open(0), open(1), open(2), asked].join("\n")).await;
    let behind: Vec<_> = (0..4).map(|n| p.w.thing(p.page(&site(n))).behind).collect();
    assert_eq!(behind, [false, true, true, false], "{said:?}");
    let extra: Vec<_> = (0..4).map(|n| p.w.thing(p.page(&site(n))).extra).collect();
    assert_eq!(extra, behind);
    assert!(said[0].contains("beside this session") && said[1].contains("as a row"), "{said:?}");
    // It stands there already, so this brings nothing new.
    let said = p.does(&[open(0), open(4)].join("\n")).await;
    assert!(!p.w.thing(p.page(&site(4))).behind, "{said:?}");
    // What it reads it works on, however many there are.
    let reads = |n: usize| tool("open", json!({ "what": site(n), "read": true }));
    p.does(&[open(5), reads(6), reads(1)].join("\n")).await;
    for n in [6, 1] {
        let it = p.w.thing(p.page(&site(n)));
        assert_eq!((it.behind, it.extra), (true, false), "{n}");
    }
    assert!(p.row().get("shown").is_none(), "{}", p.row());
    p.does(&open(7)).await;
    assert_eq!(p.row()["shown"], true);
}

/// What it shows is what the person is to look at, however old it is and whatever it is. What it opens to work on is not, nor is a
/// page of the net.
#[tokio::test]
async fn the_last_thing_that_it_shows_is_what_came_out_of_the_turn() {
    let mut p = Place::new().await;
    let shop = p.folder.path().join("shop");
    let old = std::fs::File::create(shop.join("prices.txt")).unwrap();
    old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000)).unwrap();
    for name in ["shop.html", "draft.html"] {
        std::fs::write(shop.join(name), "<h1>Bread</h1>").unwrap();
    }
    let came = |p: &Place| {
        let name = |it: &String| it.rsplit('/').next().unwrap().to_owned();
        let end = p.w.all(p.one).filter_map(|it| if let Body::Ended(it) = &it.body { Some(it) } else { None }).last();
        let end = end.unwrap();
        (end.made.iter().map(name).collect::<Vec<_>>(), end.shown.as_ref().map(name))
    };
    let open = |what: &str| tool("open", json!({ "what": what }));
    let reads = |what: &str| tool("open", json!({ "what": what, "read": true }));
    let (first, last) = (open("shop.html"), open("prices.txt"));
    let script = [&*first, &last, &reads("draft.html"), &open(&site(0)), "say See shop.html."].join("\n");
    p.does(&script).await;
    assert_eq!(came(&p), (vec!["shop.html".into()], Some("prices.txt".into())));
    // Its step has the address, so a window shows it at once. What it works on has none.
    let steps: Vec<_> =
        p.w.all(p.one).filter_map(|it| if let Body::Did(it) = &it.body { Some(it) } else { None }).collect();
    let steps: Vec<_> = steps.iter().map(|it| it.url.as_deref().map(|it| it.rsplit_once('/').unwrap().1)).collect();
    assert_eq!(steps.iter().flatten().collect::<Vec<_>>(), [&"shop.html", &"prices.txt"]);
    // That was the turn before.
    p.does("say It is as it was.").await;
    assert_eq!(came(&p), (vec![], None));
}

/// A server that runs on and the page that it serves belong together.
#[tokio::test]
async fn a_command_leaves_the_place_beside_for_the_page_it_serves() {
    let mut p = Place::new().await;
    let run = |words: &str| tool("open", json!({ "what": format!("$ echo {words}") }));
    let said = p.does(&[run("one"), tool("open", json!({ "what": site(0) })), run("two")].join("\n")).await;
    assert!(!p.w.thing(p.page(&site(0))).behind, "{said:?}");
    assert!(said[0].contains("beside this session") && said[2].contains("as a row"), "{said:?}");
}

#[tokio::test]
async fn what_the_person_closed_comes_back_beside_only_when_they_ask() {
    let mut p = Place::new().await;
    let open = tool("open", json!({ "what": site(0) }));
    p.does(&open).await;
    let page = p.page(&site(0));
    // Its agent put it away itself, so it may bring it back.
    p.does(&tool("settings", json!({ "what": "settle", "to": short(page.0) }))).await;
    p.does(&open).await;
    assert!(!p.w.thing(page).settled && !p.w.thing(page).behind);
    p.w.ok(Act::Settle { id: page, settled: true, at: None }).await;
    for _ in 0..2 {
        let said = p.does(&open).await;
        assert!(p.w.thing(page).behind && said[0].contains("as a row"), "{said:?}");
    }
    let said = p.does(&tool("open", json!({ "what": site(0), "asked": true }))).await;
    assert!(!p.w.thing(page).behind && p.w.thing(page).wanted, "{said:?}");
    // From then on it is as any other.
    p.does(&tool("settings", json!({ "what": "settle", "to": short(page.0) }))).await;
    p.does(&open).await;
    assert!(!p.w.thing(page).behind);
}

#[tokio::test]
async fn it_leads_to_another_session_by_name_or_id_and_shows_it_only_when_asked() {
    let mut p = Place::new().await;
    let (other, workspace) = (ThingId::new(), p.w.thing(p.one).workspace);
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    p.w.ok(Act::Make { id: other, workspace, kind, name: Some("Checkout flow".into()) }).await;
    let there = p.w.things.len();
    for what in ["checkout flow", &*short(other.0)] {
        let said = p.does(&tool("open", json!({ "what": what }))).await;
        assert!(said[0].contains("as a row"), "{what}: {said:?}");
        let row = p.row();
        assert_eq!((&row["name"], &row["thing"]), (&json!("Checkout flow"), &json!(other)), "{what}");
    }
    assert!(p.w.heres.is_empty(), "nothing moved in the window");
    let (here, said) = p.shows("Checkout flow").await;
    assert_eq!((here.deed, here.what), (Deed::Show, Some(other)));
    assert!(!said.contains("Diary"), "which tabs are open is not told: {said}");
    assert_eq!(p.w.things.len(), there, "nothing was made for it");
    let said = p.does(&tool("open", json!({ "what": "No such name" }))).await;
    assert!(said[0].starts_with("No: "), "{said:?}");
}

#[tokio::test]
async fn it_leads_to_a_page_of_nova_and_to_the_inbox_with_a_search() {
    let mut p = Place::new().await;
    for (what, leads, name) in [
        ("settings", "settings", "Settings"),
        ("Usage", "usage", "Usage"),
        ("inbox", "inbox", "Inbox"),
        ("inbox: paper prices", "inbox:paper prices", "paper prices in the Inbox"),
    ] {
        let said = p.does(&tool("open", json!({ "what": what }))).await;
        assert!(said[0].contains("as a row"), "{what}: {said:?}");
        let row = p.row();
        assert_eq!((&row["leads"], &row["name"]), (&json!(leads), &json!(name)), "{what}");
    }
    assert!(p.w.heres.is_empty());
    let (here, _) = p.shows("inbox: paper prices").await;
    assert_eq!((here.place, here.to.as_deref()), (Some(tools::Place::Inbox), Some("inbox:paper prices")));
    let (here, _) = p.shows("memory").await;
    assert_eq!(here.place, Some(tools::Place::Memory));
    // A file with such a name is said with its folder.
    std::fs::write(p.folder.path().join("shop/usage"), "Tea").unwrap();
    p.does(&tool("open", json!({ "what": "./usage" }))).await;
    assert!(p.w.things.values().any(|it| it.kind.file().is_some_and(|it| it.ends_with("usage"))));
}
