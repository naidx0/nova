//! Read both sides of a shared thread, including the reading copy that only an owner can keep.
use super::*;
use iroh::{Endpoint, EndpointAddr, RelayMode, address_lookup::memory::MemoryLookup, endpoint::presets};
use nova_model::{
    PersonId, ThingId,
    rooms::{May, See},
};
use nova_road::{Device, Identity};

async fn endpoint(book: &MemoryLookup) -> Device {
    let id = Identity::open(support::Memory::new()).unwrap();
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let device = id.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

fn line<'a>(view: &'a Value, text: &str) -> &'a Value {
    let mut found = view["rows"].as_array().unwrap().iter().filter(|row| row["text"] == text);
    let result = found.next().expect("the words");
    assert!(found.next().is_none(), "a second copy");
    result
}

fn say(window: &mut Window, thread: ThingId, words: &str) {
    window.press(json!({"action":"edit","thread":thread,"text":words}));
    window.press(json!({"action":"send","thread":thread}));
}

/// An owner and a guest, each on a phone of their own, in one session.
struct Room {
    owner: Window,
    guest: Window,
    thread: ThingId,
    who: PersonId,
    ends: (Device, Device),
    _host: Within,
    _dir: tempfile::TempDir,
}

async fn shared() -> Room {
    let dir = tempfile::tempdir().unwrap();
    let book = MemoryLookup::new();
    let (home, phone) = tokio::join!(endpoint(&book), endpoint(&book));
    let _host = Within::new(
        Options {
            folder: dir.path().into(),
            name: "Beacon".into(),
            limits: Limits::default(),
            agents: vec![Arc::new(Pretend { log: dir.path().join("turns") })],
            tools: None,
            outside: vec![],
            keys: None,
        },
        Some(Box::new(home.door())),
    );
    let mut owner = Window::new(dir.path(), Saved::new(), 81);
    owner.until("owner", |v| v["reach"] == "Here").await;
    let thread = owner.desk.new_tab(nova_desk::Strip::Agent);
    say(&mut owner, thread, "say Before the invitation");
    owner.until("private words", |v| shows(v, "Before the invitation") && v["running"] == false).await;
    let who = owner.desk.invite(thread, May::Read, See::FromNow);
    owner.flush();
    timeout(Duration::from_secs(4), async {
        while owner.desk.room(thread).is_none() {
            owner.desk.hear("web", owner.down.recv().await.unwrap());
            owner.flush();
        }
    })
    .await
    .expect("invitation");
    assert!(tab::view(&owner.desk)["room"].is_null(), "the owner is still alone");
    owner.desk.call_me(thread, "Harbour");
    owner.flush();
    let offer = home.invite_thread(ThingId(who.0)).await.unwrap();
    let road = phone.pair(offer.link(), offer.digits()).await.unwrap();
    let mut guest = Window::on(road, Saved::new(), 82);
    guest
        .until("one shared session", |v| v["threads"].as_array().unwrap().iter().any(|t| t["id"] == json!(thread)))
        .await;
    Room { owner, guest, thread, who, ends: (home, phone), _host, _dir: dir }
}

#[tokio::test]
async fn a_guest_phone_sees_the_writer_and_keeps_a_draft_when_the_grant_changes() {
    let Room { mut owner, mut guest, thread, who, ends: (home, phone), _host, _dir } = shared().await;
    guest.press(json!({"action":"open","thread":thread}));
    owner.until("the guest arrived", |v| v["room"] == "ask").await;
    say(&mut owner, thread, "A light on the pier");
    let screen = guest.until("the new words", |v| shows(v, "A light on the pier")).await;
    assert!(!screen.to_string().contains("Before the invitation"));
    let shown = line(&screen, "A light on the pier");
    assert_ne!(shown["by"], "you", "the words came from the owner");
    assert_eq!(shown["from"], "Harbour");
    assert_eq!(screen["room"], "read");
    assert!(guest.desk.nova().is_none());
    assert!(!tab::act(&mut guest.desk, r#"{"action":"new"}"#));
    for command in [
        json!({"action":"rename","thread":thread,"was":screen["threads"][0]["name"],"name":"Another name"}),
        json!({"action":"pin","thread":thread,"pinned":true}),
        json!({"action":"settle","thread":thread,"settled":true}),
        json!({"action":"group","thread":thread,"was":null,"group":"Weekend"}),
    ] {
        assert!(!tab::act(&mut guest.desk, &command.to_string()), "only the owner sorts the list");
    }
    let edit = json!({"action":"edit","thread":thread,"text":"A word in reserve"}).to_string();
    assert!(!tab::act(&mut guest.desk, &edit));
    let mut draft = tab::Draft::default();
    draft.shown(&guest.desk);
    assert!(!draft.finish(&mut guest.desk, &edit));
    assert!(!with_saved(&guest.desk, &mut Vec::new()).1);
    owner.desk.let_guest(thread, who, May::Write);
    owner.flush();
    guest.until("may write", |v| v["room"] == "write").await;
    draft.shown(&guest.desk);
    guest.desk.call_me(thread, "Tower");
    guest.flush();
    say(&mut guest, thread, "From the hill");
    let view = owner.until("the other writer", |v| shows(v, "From the hill")).await;
    assert_eq!(line(&view, "From the hill")["from"], "Tower");
    assert_eq!(line(&view, "A light on the pier")["by"], "you");
    let mut page = Vec::new();
    assert!(with_saved(&owner.desk, &mut page).1);
    let mut offline = Desk::open(owner.saved.clone(), 1_750_000_001_000, [83; 16]);
    offline.link("web");
    let _ = offline.take();
    let cold = with_saved(&offline, &mut page).0;
    assert_eq!(cold["saved"], true);
    assert_eq!(line(&cold, "From the hill")["from"], "Tower");
    assert_eq!(line(&cold, "A light on the pier")["by"], "you");
    // The first format knew a person spoke but did not keep who it was.
    let old =
        (1u8, owner.desk.nova().unwrap(), thread, "Harbour", vec![(nova_model::ItemId::new(), true, "Old words")]);
    let mut buf = [0; 256];
    let mut bytes = postcard::to_slice(&old, &mut buf).unwrap().to_vec();
    let (before, changed) = with_saved(&offline, &mut bytes);
    assert!(!changed);
    assert!(line(&before, "Old words")["by"].is_null());
    assert!(line(&before, "Old words")["from"].is_null());
    bytes.push(1);
    assert!(!shows(&with_saved(&offline, &mut bytes).0, "Old words"));
    assert!(tab::act(&mut guest.desk, &edit));
    guest.flush();
    owner.desk.let_guest(thread, who, May::Read);
    owner.flush();
    let view = guest.until("read only again", |v| v["room"] == "read").await;
    assert_eq!(view["draft"], "A word in reserve");
    assert_eq!(line(&view, "From the hill")["by"], "you");
    draft.shown(&guest.desk);
    for action in ["send", "steer", "stop"] {
        assert!(!tab::act(&mut guest.desk, &json!({"action":action,"thread":thread}).to_string()));
        assert!(!draft.finish(&mut guest.desk, &json!({"action":action,"thread":thread}).to_string()));
    }
    assert_eq!(tab::view(&guest.desk)["draft"], "A word in reserve");
    assert!(
        !draft.finish(&mut guest.desk, &json!({"action":"edit","thread":ThingId::new(),"text":"Other"}).to_string())
    );
    assert!(draft.finish(&mut guest.desk, &edit.replace("reserve", "reserve.")));
    assert_eq!(tab::view(&guest.desk)["draft"], "A word in reserve.");
    assert!(!guest.desk.take().iter().any(|it| matches!(it, Out::Say { up: Up::Do(_), .. })));
    tokio::join!(home.close(), phone.close());
}

/// The page still said that the computer is here, and the net was gone already. What a guest said in that moment may have arrived or
/// not, and who leaves the room then is asked before those words are lost.
#[tokio::test]
async fn a_guest_is_asked_about_words_of_which_nobody_knows_whether_they_arrived() {
    let Room { mut owner, mut guest, thread, who, ends: (home, phone), _host, _dir } = shared().await;
    owner.desk.let_guest(thread, who, May::Write);
    owner.flush();
    guest.press(json!({"action":"open","thread":thread}));
    guest.until("may write", |v| v["room"] == "write").await;
    say(&mut guest, thread, "From the bridge");
    assert_eq!(guest.screen()["unsent"], false, "they are on their way");
    guest.desk.hear("web", Down::Bye { words: nova_link::COMING.into() });
    assert_eq!(guest.screen()["unsent"], true);
    let press = json!({"action":"leave","thread":thread,"discard":false}).to_string();
    assert_eq!(tab::leave(&mut guest.desk, &press), None, "nobody knows whether these words arrived");
    tokio::join!(home.close(), phone.close());
}

/// The line broke, and nobody knows yet whether the computer is away. What a guest says waits for it like the words of the
/// owner, and a phone that is offline can leave the room by itself.
#[tokio::test]
async fn a_guest_writes_and_leaves_while_the_line_is_made_anew() {
    let Room { mut owner, mut guest, thread, who, ends: (home, phone), _host, _dir } = shared().await;
    let breaks = |it: &mut Window| it.desk.hear("web", Down::Bye { words: nova_link::COMING.into() });
    guest.press(json!({"action":"open","thread":thread}));
    owner.until("the guest arrived", |v| v["room"] == "ask").await;
    breaks(&mut guest);
    assert_eq!(guest.screen()["room"], "read", "a break gives nobody more than they may");
    owner.desk.let_guest(thread, who, May::Write);
    owner.flush();
    // That one hears nothing until its line is there again.
    let mut guest = Window::on(phone.road(home.id()).unwrap(), Saved::new(), 84);
    guest.until("the session", |v| v["threads"].as_array().unwrap().iter().any(|t| t["id"] == json!(thread))).await;
    guest.press(json!({"action":"open","thread":thread}));
    guest.until("may write", |v| v["room"] == "write").await;
    breaks(&mut guest);
    assert_eq!(guest.screen()["room"], "write");
    say(&mut guest, thread, "From the tunnel");
    assert!(shows(&guest.screen(), "From the tunnel"));
    let mut leaves = |discard| {
        let press = json!({"action":"leave","thread":thread,"discard":discard}).to_string();
        tab::leave(&mut guest.desk, &press)
    };
    assert_eq!(leaves(false), None, "nobody has heard these words yet");
    assert_eq!(leaves(true), Some(nova_desk::Reach::Coming), "nobody there has to hear of it first");
    tokio::join!(home.close(), phone.close());
}
