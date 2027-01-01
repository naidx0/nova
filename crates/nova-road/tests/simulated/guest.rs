//! One real guest window, and another caller that supplies ids from outside its thread.
use super::*;
use nova_model::{
    Act, ActId, Do, Get, ItemId, MemoryId, NoCode, Outcome, Row,
    rooms::{May, See},
};

/// The engine writes down what the guest may, and the road ties the key to that.
async fn invite(host: &Host, own: &mut Window, key: &Device, thread: ThingId) -> nova_road::Road {
    let guest = own.desk.invite(thread, May::Ask, See::All);
    own.until(|w| w.desk.room(thread).is_some()).await.expect("a room");
    enter(host, key, ThingId(guest.0)).await
}

async fn enter(host: &Host, key: &Device, guest: ThingId) -> nova_road::Road {
    let offer = host.device.invite_thread(guest).await.expect("one guest");
    key.pair(offer.link(), offer.digits()).await.expect("pair")
}

#[tokio::test(start_paused = true)]
async fn a_guest_can_say_answer_steer_and_stop_in_one_thread() {
    let net = Net::new(47, clear());
    let host = Host::start(&net, 0, "inside").await;
    let owner = device(&net, 1).await;
    let key = device(&net, 2).await;
    let mut own = Window::new(host.pair(&owner).await, Saved::new(), 1);
    let shared = work(&mut own, "shared").await;
    let private = work(&mut own, "private").await;
    let mut guest = Window::new(invite(&host, &mut own, &key, shared).await, Saved::new(), 2);
    guest.until(|w| w.here() && w.listed).await.expect("guest list");
    assert!(guest.desk.thing(shared).is_some() && guest.desk.thing(private).is_none());
    assert!(guest.desk.nova().is_none());
    guest.open(shared).await.expect("guest opens");
    guest.say(shared, "@agent\nchoose left, right\nsay all set\nwait").expect("speak");
    guest.until(|w| question(w, shared).is_some()).await.expect("choice");
    let ask = question(&guest, shared).expect("own choice");
    guest.desk.answer(shared, ask, Answer::Picked(vec![1]));
    guest.until(|w| w.view(shared).contains(&(false, "all set".into()))).await.expect("answer");
    guest.desk.typed(shared, "@agent carry on");
    guest.desk.send(shared, Some(How::Now));
    guest.until(|w| w.view(shared).iter().any(|(mine, text)| !mine && text.contains("carry on"))).await.expect("steer");
    guest.desk.stop(shared);
    guest.until(|w| w.desk.thing(shared).is_some_and(|t| t.mark == Mark::Seen)).await.expect("stop");
    own.desk.rename(private, "kept here");
    own.desk.rename(shared, "everyone sees this");
    own.until(|w| w.desk.thing(shared).is_some_and(|t| t.name == "everyone sees this")).await.expect("rename");
    guest.until(|w| w.desk.thing(shared).is_some_and(|t| t.name == "everyone sees this")).await.expect("change");
    assert!(guest.desk.thing(private).is_none(), "a live update brought back another session");
    assert_eq!(host.log().lines().filter(|line| line.starts_with("steer ") && line.contains("carry on")).count(), 1);
    host.device.remove(key.id()).await.expect("remove guest");
    guest.until(|w| !w.here() && w.byes > 0).await.expect("guest away");
    host.end().await;
    tokio::join!(owner.close(), key.close());
}

struct Caller {
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    thread: ThingId,
}

impl Caller {
    async fn hear(&mut self) -> Down {
        let down = timeout(Duration::from_secs(4), self.down.recv()).await.expect("reply").expect("still open");
        match &down {
            Down::Welcome { nova, .. } => assert!(nova.0.is_nil(), "the main agent was named"),
            Down::Rows { rows, .. } => {
                for row in rows {
                    match row {
                        Row::Thing(t) => assert!(t.id == self.thread && t.from.is_none()),
                        Row::Room(r) => assert!(r.thing == self.thread),
                        Row::Workspace(w) => assert!(w.folder.is_none() && w.name == "Shared"),
                        _ => panic!("a guest received a row outside the session"),
                    }
                }
            }
            Down::Items { thing, items, .. } => {
                assert!(*thing == self.thread && items.iter().all(|item| item.thing == self.thread));
            }
            Down::Grow { thing, .. } => assert!(*thing == self.thread),
            Down::Done { .. } | Down::Got { .. } | Down::NotOpen { .. } => {}
            _ => panic!("unexpected answer to a guest"),
        }
        down
    }

    async fn denied(&mut self, act: Act) {
        let id = ActId::new();
        self.up.send(Up::Do(Do { id, act })).expect("act");
        loop {
            if let Down::Done { id: done, outcome } = self.hear().await {
                assert!(id == done && matches!(outcome, Outcome::No(no) if no.code == NoCode::Forbidden));
                return;
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn naming_another_thread_its_question_or_its_files_never_gives_access() {
    let net = Net::new(48, clear());
    let host = Host::start(&net, 0, "inside").await;
    let owner = device(&net, 1).await;
    let key = device(&net, 2).await;
    let mut own = Window::new(host.pair(&owner).await, Saved::new(), 1);
    let shared = work(&mut own, "shared").await;
    let private = own.desk.new_tab(Strip::Agent);
    own.say(private, "choose blue, red\nsay private choice").expect("private turn");
    own.until(|w| question(w, private).is_some()).await.expect("question");
    let ask = question(&own, private).expect("owner's choice");
    let (up, down) = connect(invite(&host, &mut own, &key, shared).await, "owner");
    let mut c = Caller { up, down, thread: shared };
    assert!(matches!(c.hear().await, Down::Welcome { .. }));
    c.up.send(Up::Watch { since: None }).expect("list");
    assert!(matches!(c.hear().await, Down::Rows { rows, .. } if rows.iter().any(|r|matches!(r,Row::Thing(_)))));
    c.up.send(Up::Open { thing: shared, since: None, last: 50 }).expect("open");
    assert!(matches!(c.hear().await, Down::Items { items, .. } if !items.is_empty()));
    c.up.send(Up::Open { thing: private, since: None, last: 50 }).expect("another session");
    assert!(matches!(c.hear().await, Down::NotOpen { no, .. } if no.code == NoCode::Forbidden));
    for get in [
        Get::Older { thing: private, before: 300, count: 100, light: false },
        Get::Find { text: "private".into(), count: 100 },
        Get::Unknown(serde_json::json!({"other":true})),
    ] {
        c.up.send(Up::Get { id: 9, get }).expect("ask");
        assert!(matches!(c.hear().await, Down::Got { got: Err(no), .. } if no.code==NoCode::Forbidden));
    }
    for (thing, files) in [(private, vec![]), (shared, vec!["outside".into()])] {
        c.denied(Act::Say {
            thing,
            item: ItemId::new(),
            text: "@agent\nsay refused".into(),
            files,
            pick: None,
            how: How::Next,
            chosen: vec![],
            by_hand: vec![],
        })
        .await;
    }
    c.denied(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    c.denied(Act::Stop { thing: private }).await;
    c.denied(Act::Stop { thing: own.desk.nova().expect("main agent") }).await;
    c.denied(Act::Delete { id: shared }).await;
    c.denied(Act::Remember { id: MemoryId::new(), text: "outside".into(), folder: None, at: None }).await;
    assert!(!host.log().contains("refused"));
    own.desk.answer(private, ask, Answer::Picked(vec![1]));
    own.until(|w| w.has(private, "private choice")).await.expect("the owner can still answer");
    host.end().await;
    tokio::join!(owner.close(), key.close());
}

/// The rows of a guest are made for them alone. What the owner's other computer has says nothing to them, whatever their
/// program says that it can read.
#[tokio::test]
async fn a_guest_gets_whole_rows_and_no_piece_of_the_owners() {
    let net = Net::new(49, clear());
    let host = Host::start(&net, 0, "inside").await;
    let (owner, key) = (device(&net, 1).await, device(&net, 2).await);
    let road = host.pair(&owner).await;
    let mut own = Window::new(road.clone(), Saved::new(), 1);
    let shared = work(&mut own, "shared").await;
    let private = work(&mut own, "a private name").await;
    let guest = invite(&host, &mut own, &key, shared).await;
    let mut ears = vec![];
    for road in [&road, &guest] {
        let (ear, line, send) = nova_link::open(nova_link::Road::dial(road).await.expect("line"));
        let send = tokio::spawn(send);
        let hello = nova_link::Greeting::Hello {
            protocol: nova_model::PROTOCOL,
            window: "raw".into(),
            short_times: true,
            changes: true,
            leaves_out: true,
        };
        line.send(nova_link::Out::words(&hello).expect("words"));
        line.send(nova_link::Out::words(&Up::Watch { since: None }).expect("words"));
        ears.push((ear, line, send));
    }
    let steps: String = (0..6).map(|n| format!("run step {n}\nsleep 60\nran step {n} => ok\n")).collect();
    for thing in [private, shared] {
        own.say(thing, &format!("@agent\n{steps}say all of it")).expect("a turn");
    }
    for thing in [private, shared] {
        own.open(thing).await.expect("open");
        own.until(|w| w.has(thing, "all of it")).await.expect("the end of the turn");
    }
    let mut heard = vec![];
    for (ear, ..) in &mut ears {
        let mut all = String::new();
        let end = tokio::time::Instant::now() + Duration::from_secs(1);
        while let Ok(frame) = tokio::time::timeout_at(end, ear.frame()).await {
            all += &(String::from_utf8_lossy(&frame.expect("line")).into_owned() + "\n");
        }
        heard.push(all);
    }
    assert!(heard[0].contains("{\"changed\":"), "the other computer gets pieces: {}", heard[0]);
    assert!(heard[0].contains("\"ran\""), "and in them where each ran: {}", heard[0]);
    assert!(heard[1].matches("{\"rows\":").count() > 3, "{}", heard[1]);
    for hidden in ["\"changed\"", "\"short_times\"", "\"ran\"", "a private name", &private.to_string()] {
        assert!(!heard[1].contains(hidden), "{hidden} in {}", heard[1]);
    }
    drop(ears);
    drop(own);
    host.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_permission_and_new_memory_stay_with_the_owner() {
    use nova_model::{Body, Got};
    let net = Net::new(49, clear());
    let host = Host::start(&net, 0, "inside").await;
    let owner = device(&net, 1).await;
    let key = device(&net, 2).await;
    let mut own = Window::new(host.pair(&owner).await, Saved::new(), 1);
    let shared = work(&mut own, "shared").await;
    let (up, down) = connect(invite(&host, &mut own, &key, shared).await, "guest");
    let mut c = Caller { up, down, thread: shared };
    assert!(matches!(c.hear().await, Down::Welcome { .. }));
    c.up.send(Up::Watch { since: None }).expect("watch");
    assert!(matches!(c.hear().await, Down::Rows { .. }));
    let (write, mut done) = connect(owner.road(host.device.id()).expect("paired"), "owner");
    let memory = Act::Remember { id: MemoryId::new(), text: "Keep the chair here.".into(), folder: None, at: None };
    let id = ActId::new();
    write.send(Up::Do(Do { id, act: memory })).expect("add a memory");
    assert!(matches!(done.recv().await, Some(Down::Welcome { .. })));
    assert!(matches!(done.recv().await, Some(Down::Done { id: i, outcome: Outcome::Ok }) if i == id));
    own.say(shared, "@agent\nask example\nsay decided").expect("permission");
    own.until(|w| question(w, shared).is_some()).await.expect("with owner");
    let ask = question(&own, shared).expect("owner's permission");
    c.denied(Act::Answer { ask, answer: Answer::Allow }).await;
    c.up.send(Up::Get { id: 1, get: Get::Older { thing: shared, before: 500, count: 100, light: false } })
        .expect("history");
    loop {
        if let Down::Got { got: Ok(Got::Older { items, .. }), .. } = c.hear().await {
            let row = items.iter().find(|i| i.id == ItemId(ask.0)).expect("same place in history");
            assert!(matches!(row.body, Body::Note(_)), "the guest saw a permission request");
            break;
        }
    }
    own.desk.answer(shared, ask, Answer::Deny);
    own.until(|w| question(w, shared).is_none()).await.expect("the owner can decide");
    host.end().await;
    tokio::join!(owner.close(), key.close());
}

#[tokio::test(start_paused = true)]
async fn the_main_agent_and_an_unknown_thread_cannot_be_invited() {
    let net = Net::new(50, clear());
    let host = Host::start(&net, 0, "inside").await;
    let owner = device(&net, 1).await;
    let key = device(&net, 2).await;
    let mut own = Window::new(host.pair(&owner).await, Saved::new(), 1);
    own.until(|w| w.here() && w.listed).await.expect("owner list");
    for bad in [own.desk.nova().expect("main agent"), ThingId::new()] {
        let (_up, mut down) = connect(enter(&host, &key, bad).await, "guest");
        assert!(matches!(timeout(Duration::from_secs(4), down.recv()).await, Ok(Some(Down::Bye { .. }))));
        host.device.remove(key.id()).await.expect("clear refused grant");
    }
    host.end().await;
    tokio::join!(owner.close(), key.close());
}

/// Three writers queue messages in their own outboxes while the room host sleeps for a simulated hour.
#[tokio::test(start_paused = true)]
async fn the_computer_of_the_room_sleeps_for_an_hour_while_three_write() {
    let net = Net::new(51, clear());
    let host = Host::start(&net, 0, "inside").await;
    let owner = device(&net, 1).await;
    let mut own = Window::new(host.pair(&owner).await, Saved::new(), 1);
    let shared = work(&mut own, "shared").await;
    let (mut keys, mut guests) = (vec![], vec![]);
    for n in 0..3u8 {
        let key = device(&net, 2 + n).await;
        let mut guest = Window::new(invite(&host, &mut own, &key, shared).await, Saved::new(), 10 + u128::from(n));
        guest.until(|w| w.desk.thing(shared).is_some() && w.listed).await.expect("list");
        guest.open(shared).await.expect("open");
        guest.desk.call_me(shared, ["Ada", "Ben", "Cem"][n as usize]);
        guest.until(|w| w.desk.room(shared).is_some_and(|r| r.guests.len() == n as usize + 1)).await.expect("name");
        keys.push(key);
        guests.push(guest);
    }
    let last = guests[0].view(shared);
    let turns = host.log().lines().filter(|l| l.starts_with("say ")).count();

    net.cut();
    for (n, guest) in guests.iter_mut().enumerate() {
        // It said no goodbye, so it is only not reached for a while, and then away.
        guest
            .until(|w| w.desk.paper(shared).away)
            .await
            .unwrap_or_else(|e| panic!("guest {n} does not see that it is away: {e:?}"));
    }
    let slept = tokio::time::Instant::now();
    for round in 0..20 {
        for (n, guest) in guests.iter_mut().enumerate() {
            // The last one asks the agent, once.
            let ask = round == 7 && n == 2;
            let words = if ask { "@agent\nsay only once".into() } else { format!("{n} wrote {round}") };
            guest.say(shared, &words).expect("into the outbox");
            // What has not left is there for the one who wrote it, under what was there before. A window that was closed
            // meanwhile has kept their own words, but not the talk. The first stands in the talk, and those behind it at the
            // box, since what nobody has read yet stands there.
            let mut view = guest.view(shared);
            view.extend(guest.desk.said_waiting(shared).into_iter().map(|it| (true, it.text.to_owned())));
            let whole = n == 1 && round > 10 || view.starts_with(&last);
            assert!(whole && view.last().is_some_and(|(_, text)| *text == words), "{view:?}");
            assert!(guest.desk.paper(shared).away);
        }
        // One window is closed in between, and opened again with what it had kept.
        if round == 10 {
            let kept = std::mem::take(&mut guests[1].saved);
            let road = keys[1].road(host.device.id()).expect("still paired");
            guests[1] = Window::new(road, kept, 99);
            assert_eq!(guests[1].desk.thing(shared).map(|t| t.id), Some(shared));
        }
        for guest in &mut guests {
            let _ = timeout(Duration::from_secs(60), guest.until(|w| w.here())).await;
        }
    }
    assert!(slept.elapsed() >= Duration::from_secs(3_600), "only {:?}", slept.elapsed());
    assert_eq!(host.log().lines().filter(|l| l.starts_with("say ")).count(), turns, "something arrived in its sleep");
    net.restore();

    let wrote = |view: &[(bool, String)], n: usize| {
        let mine =
            view.iter().filter(|(_, t)| t.starts_with(&format!("{n} wrote ")) || n == 2 && t.starts_with("@agent"));
        mine.map(|(_, t)| t.clone()).collect::<Vec<_>>()
    };
    let all =
        |w: &Window| w.here() && w.has(shared, "only once") && (0..3).all(|n| wrote(&w.view(shared), n).len() >= 20);
    guests[1].desk.go(nova_desk::View::Thing(shared));
    let [one, two, three] = &mut guests[..] else { unreachable!() };
    tokio::try_join!(own.until(all), one.until(all), two.until(all), three.until(all))
        .expect("everybody has all of it");
    let view = own.view(shared);
    for n in 0..3 {
        let should: Vec<String> = (0..20)
            .map(|r| if r == 7 && n == 2 { "@agent\nsay only once".into() } else { format!("{n} wrote {r}") })
            .collect();
        assert_eq!(wrote(&view, n), should, "each word once, in the order it was written");
    }
    let words = |w: &Window| w.view(shared).into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    for guest in &guests {
        assert_eq!(words(guest), words(&own));
    }
    assert_eq!(host.log().lines().filter(|l| l.contains("say only once")).count(), 1);
    host.end().await;
}
