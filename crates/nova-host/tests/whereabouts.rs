//! What a session is told of where it works, by the real engine: at its start, and with the next message when that changed.
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::*, *},
    house,
};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::{
    brain::{AskBrain, DoFeed},
    health::{Span, Used},
    rooms::{May, See},
    *,
};
use std::{sync::Arc, time::Duration};

const NEWS: &str = "\n\nNova: ";

struct Place {
    w: Window,
    agent: Arc<Puppet>,
    programs: Programs,
    shop: WorkspaceId,
    _host: Here,
    folder: tempfile::TempDir,
}

impl Place {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (agent, programs) = Puppet::new("claude", Duration::ZERO);
        let host = Here::by(folder.path(), &[&agent], Limits::default(), Some(("nova".into(), vec!["mcp".into()])));
        let mut w = Window::open(folder.path());
        let (shop, at) = (WorkspaceId::new(), folder.path().join("shop"));
        std::fs::create_dir_all(&at).unwrap();
        w.ok(Act::MakeWorkspace { id: shop, name: "shop".into(), folder: Some(at.display().to_string()) }).await;
        Self { w, agent, programs, shop, _host: host, folder }
    }

    async fn make(&mut self) -> ThingId {
        let (id, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick_of("claude")) });
        self.w.ok(Act::Make { id, workspace: self.shop, kind, name: Some("Clerk".into()) }).await;
        self.w.look_at(id).await;
        id
    }

    /// The message as its agent gets it, and the end of that turn.
    async fn hears(&mut self, thing: ThingId, p: &mut Program) -> String {
        let ends = self.w.ends(thing).len();
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
        p.tell(Event::Began(Some(key.clone()))).await;
        p.end(key, Why::Done).await;
        self.w.ended(thing, ends + 1).await;
        text
    }
}

fn plan(percent: u8) -> Used {
    let until = Some(nova_store::now() + 3_600_000);
    let span = Span { minutes: Some(300), model: String::new(), percent, until };
    Used { spans: vec![span], plan: "max".into(), ..Used::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_hears_where_it_is_and_then_only_what_changed() {
    let mut p = Place::new().await;
    *p.agent.plan.lock().unwrap() = Some(plan(91));
    let one = p.make().await;
    p.w.say(one, "Hello").await;
    let mut program = p.programs.next().await;
    let about = program.about.clone();
    assert!(about.contains("\n\nYou run in Nova on Here ("), "{about}");
    assert!(about.contains("You have their sign-ins, nobody checks: delete, send, pay only as asked."), "{about}");
    assert!(about.contains(tools::BROWSER) && !about.contains(tools::SIGNED_IN), "{about}");
    for not in ["plan Max", "their Inbox with", "connected:", "Also theirs"] {
        assert!(!about.contains(not), "nobody knows that yet, {not}: {about}");
    }
    assert_eq!(p.hears(one, &mut program).await, "Hello");

    // Its program says the plan after a turn.
    p.w.until("the plan", |w| w.used.iter().any(|it| it.plan == "max")).await;
    p.w.say(one, "And now?").await;
    let text = p.hears(one, &mut program).await;
    assert!(text.starts_with(&format!("And now?{NEWS}You run as ")) && text.contains(" on their plan Max."), "{text}");
    assert!(text.contains("91% of the plan"), "{text}");
    p.w.say(one, "Go on").await;
    assert_eq!(p.hears(one, &mut program).await, "Go on", "once is enough");

    // A new one hears all of that at its start.
    let other = p.make().await;
    p.w.say(other, "Hello").await;
    let mut second = p.programs.next().await;
    assert!(second.about.contains(" on their plan Max."), "{}", second.about);
    let text = p.hears(other, &mut second).await;
    assert!(text.contains("91%") && !text.contains("You run as"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn who_may_use_any_browser_is_not_told_to_use_no_other() {
    let mut p = Place::new().await;
    let one = p.make().await;
    p.w.say(one, "Hello").await;
    let mut program = p.programs.next().await;
    p.hears(one, &mut program).await;
    let any = "For the web any browser will do.";
    for (by, says) in [(Browser::Any, any), (Browser::Nova, tools::BROWSER)] {
        let id = p.w.nova.unwrap();
        p.w.ok(Act::Browses { id, by }).await;
        p.w.say(one, "And now?").await;
        let text = p.hears(one, &mut program).await;
        assert!(text.starts_with(&format!("And now?{NEWS}{says}")), "{text}");
    }
    let id = p.w.nova.unwrap();
    p.w.ok(Act::Browses { id, by: Browser::Any }).await;
    let new = p.make().await;
    p.w.say(new, "Hello").await;
    let about = p.programs.next().await.about.clone();
    assert!(about.contains(any) && !about.contains(tools::BROWSER), "{about}");
}

/// One other letter there, and its provider reads all of the talk anew.
#[tokio::test(flavor = "multi_thread")]
async fn what_changed_while_its_program_was_away_goes_with_the_message_and_not_into_the_start() {
    let mut p = Place::new().await;
    let one = p.make().await;
    p.w.say(one, "Hello").await;
    let mut program = p.programs.next().await;
    let about = program.about.clone();
    p.hears(one, &mut program).await;

    let notes = p.folder.path().join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    let key = || "meetings".to_owned();
    for does in [DoFeed::Meetings(notes.display().to_string()), DoFeed::Agents(true)] {
        let had = p.w.got.len();
        p.w.send(Up::Get { id: 7, get: Get::Inbox(AskBrain::Feed { key: key(), does }) });
        p.w.until("the inbox", |w| w.got.len() > had).await;
    }
    // Another right is another start of its program.
    p.w.ok(Act::RightsHere { thing: one, rights: Some(Rights::Asks) }).await;
    p.w.say(one, "When do we meet?").await;
    let mut again = p.programs.next().await;
    assert!(again.resume.is_some());
    assert_eq!(again.about, about);
    let text = p.hears(one, &mut again).await;
    let news = "Commands are asked first. Their Inbox holds meetings (`inbox`).";
    assert_eq!(text, format!("When do we meet?{NEWS}{news}"));

    let new = p.make().await;
    p.w.say(new, "Hello").await;
    let program = p.programs.next().await;
    assert!(program.about.contains("their Inbox with meetings (`inbox`)"), "{}", program.about);
}

/// The phone of the owner stands in a session of theirs. Where a guest is, nothing of it does, and nothing else of theirs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_room_hears_nothing_of_what_is_only_the_owners() {
    let (house, mut owner) = house::House::new().await;
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("phone-key".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(door).await.is_ok());
    let _phone = house::Seat::at_as(Box::new(near), "iPhone");
    let here =
        |s: &house::Seat| s.heard.iter().any(|it| matches!(it, Down::Devices(all) if all.iter().any(|it| it.here)));
    owner.until("the phone", here).await;

    let mine = ThingId::new();
    let pick = Some(pick_of("pretend"));
    owner.does(Act::Make { id: mine, workspace: house.space, kind: Kind::Thread { pick }, name: None }).await;
    owner.open(mine);
    owner.says(mine, "say of my own").await;
    owner.until_said("of my own").await;
    let log = house.log();
    assert!(log.contains("Also theirs: iPhone (connected)."), "the control: {log}");

    let (_, _guest) = house.guest(&mut owner, May::Write, See::FromNow, "Sam").await;
    let before = house.log().len();
    owner.says(house.thread, "@agent\nsay to all").await;
    owner.until_said("to all").await;
    let log = house.log()[before..].to_owned();
    assert!(log.contains("about ") && log.contains("say to all"), "{log}");
    // It opens no page there, so it hears of no browser either.
    for not in
        [tools::BROWSER, "iPhone", "The computer", "their Inbox", "on their plan", "nobody checks", tools::SIGNED_IN]
    {
        assert!(!log.contains(not), "{not}: {log}");
    }
}
