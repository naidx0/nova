use super::{
    search::{call, find},
    *,
};
use nova_model::ServerUses;

async fn uses(w: &mut Window) -> ServerUses {
    let (before, errors) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 45, get: Get::Server(AskServer::Uses) });
    w.until("which services were used", |w| w.got.len() > before || w.no.len() > errors).await;
    assert_eq!(w.no.len(), errors, "{:?}", w.no);
    let Got::ServerUses(uses) = w.got.pop().unwrap() else { panic!("not the uses of the services") };
    uses
}

/// Looking for a tool, a try and a refusal are none. A call is one, and it is there after a restart until the service goes.
#[tokio::test]
async fn a_service_says_how_often_which_agent_used_it_and_when_last() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let begins = nova_store::now();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let (stand, other) = (added(&mut w, at, &shop.config("stand")).await, Shop::new());
    added(&mut w, at, &other.config("other")).await;
    let thread = w.thread().await;
    let tool = &find(&mut w, thread, "stand find").await[0];
    w.ok(Act::Server(DoServer::Try { id: stand })).await;
    works(&mut w, stand).await;
    let before = uses(&mut w).await;
    assert!((begins..=nova_store::now()).contains(&before.since), "since when it counts");
    assert_eq!(before.uses, []);
    for n in 1..=2 {
        assert_eq!(answer(&mut w, thread, &call(tool, "tea")).await, "find: tea");
        let now = uses(&mut w).await;
        let [(id, one)] = &now.uses[..] else { panic!("one service, not {now:?}") };
        assert_eq!((*id, one.times, &*one.agent), (stand, n, "pretend"));
        assert!(one.last >= begins && now.since == before.since);
    }
    w.ok(Act::Server(DoServer::Switch { id: stand, on: false })).await;
    assert!(answer(&mut w, thread, &call(tool, "tea")).await.starts_with("No: "));
    let kept = uses(&mut w).await;
    assert_eq!(kept.uses[0].1.times, 2, "what was not let out is none");
    drop(w);
    host.kill_and_start();
    let mut w = Window::open(at);
    assert_eq!(uses(&mut w).await, kept);
    w.ok(Act::Server(DoServer::Drop { id: stand })).await;
    assert_eq!(uses(&mut w).await.uses, []);
}

#[tokio::test]
async fn a_guest_does_not_hear_what_was_used() {
    use house::House;
    use nova_model::rooms::{May, See};
    let (house, mut owner) = House::new().await;
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    guest.up(&Up::Get { id: 47, get: Get::Server(AskServer::Uses) });
    guest.until("a no", |s| s.heard.iter().any(|it| matches!(it, Down::Got { id: 47, got: Err(_) }))).await;
}

/// Some hundred calls in a turn are one write, when it ends.
#[tokio::test]
async fn the_calls_of_a_turn_are_written_down_together() {
    let (folder, shop) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    added(&mut w, at, &shop.config("stand")).await;
    let thread = w.thread().await;
    let tool = call(&find(&mut w, thread, "stand find").await[0], "tea");
    let written = || {
        let db = rusqlite::Connection::open(at.join("nova.db")).unwrap();
        db.busy_timeout(Duration::from_secs(5)).unwrap();
        db.query_row("SELECT count(*) FROM kept WHERE kind = 'service used'", [], |row| row.get::<_, u32>(0)).unwrap()
    };
    w.say(thread, &format!("{}hold", format!("{tool}\n").repeat(20))).await;
    let end = Instant::now() + LONG_ENOUGH;
    while shop.times("call find") < 20 {
        assert!(Instant::now() < end, "the calls");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(written(), 0, "not one for each call");
    // Who looks in between sees them all the same.
    assert_eq!(uses(&mut w).await.uses[0].1.times, 20);
    fs::write(at.join("go"), "").unwrap();
    w.ended(thread, 2).await;
    assert_eq!((written(), uses(&mut w).await.uses[0].1.times), (1, 20));
}
