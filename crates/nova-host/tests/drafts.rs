//! What was typed and not sent is there on the other devices, and nowhere else. The windows here say what a real one
//! would say; what a real one makes of it is in `nova-desk/tests/drafts.rs`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use uuid::Uuid;

const LAPTOP: Uuid = Uuid::from_u128(1);
const PHONE: Uuid = Uuid::from_u128(2);

fn typed(thing: ThingId, device: Uuid, text: &str) -> DoDraft {
    let on = if device == LAPTOP { "Laptop" } else { "Phone" };
    let draft = DraftId::of(thing, device);
    DoDraft { thing, draft, on: on.into(), text: text.into(), again: false, over: vec![], last: None }
}

fn texts(w: &Window) -> Vec<(&str, &str)> {
    let mut all: Vec<_> = w.drafts.values().map(|it| (it.on.as_str(), it.text.as_str())).collect();
    all.sort_unstable();
    all
}

fn seen(w: &Window) -> Vec<(DraftId, Rev)> {
    w.drafts.values().map(|it| (it.id, it.rev)).collect()
}

#[tokio::test]
async fn typed_on_one_device_it_is_there_on_the_other_also_after_a_kill() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let (mut w, mut phone) = (Window::open(folder.path()), Window::open(folder.path()));
    let thing = w.thread().await;
    w.ok(Act::Draft(typed(thing, LAPTOP, "Half a"))).await;
    phone.until("the words", |w| texts(w) == [("Laptop", "Half a")]).await;
    host.kill_and_start();
    let mut later = Window::open(folder.path());
    later.until("the words", |w| texts(w) == [("Laptop", "Half a")]).await;
    // Gone on with there. The laptop has nothing of its own any more, and can have again.
    let over = seen(&phone);
    phone.ok(Act::Draft(DoDraft { over, ..typed(thing, PHONE, "Half a sentence") })).await;
    w.until("one", |w| texts(w) == [("Phone", "Half a sentence")]).await;
    let over = seen(&w);
    w.ok(Act::Draft(DoDraft { over, ..typed(thing, LAPTOP, "Half a sentence, whole") })).await;
    phone.until("one again", |w| texts(w) == [("Laptop", "Half a sentence, whole")]).await;
    // A thread that somebody only types in is not one where something happened.
    assert_eq!((w.thing(thing).mark, w.thing(thing).line.as_str()), (Mark::Idle, ""));
}

#[tokio::test]
async fn go_on_keeps_a_saved_draft_until_the_same_words_are_sent_from_the_box() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.ok(Act::Draft(typed(thing, LAPTOP, "say Go"))).await;
    w.until("saved", |w| texts(w) == [("Laptop", "say Go")]).await;
    let saved = seen(&w);
    let text = "say Go ahead";
    for mode in [How::KeepDraftNext, How::KeepDraftNow] {
        let (_, mut act) = say(thing, text);
        let Act::Say { how, .. } = &mut act else { unreachable!() };
        *how = mode;
        let turns = w.ends(thing).len();
        w.ok(act).await;
        w.ended(thing, turns + 1).await;
        assert_eq!(seen(&w), saved);
    }
    let mut phone = Window::open(folder.path());
    phone.until("the original draft", |w| seen(w) == saved).await;
    assert_eq!(texts(&phone), [("Laptop", "say Go")]);
    phone.say(thing, text).await;
    w.until("sent", |w| w.drafts.is_empty()).await;
}

pub(crate) async fn check_generated_go_on(w: &mut Window, thing: ThingId) {
    check_generated(w, thing, "Go on where").await;
}

pub(crate) async fn check_generated(w: &mut Window, thing: ThingId, prefix: &str) {
    let text = w.all(thing).find_map(|item| match &item.body {
        Body::Said(s) if s.by == Who::Me && s.text.starts_with(prefix) => Some(s.text.clone()),
        _ => None,
    });
    let text = text.expect("the generated message");
    let late = Act::Draft(DoDraft { again: true, ..typed(thing, LAPTOP, prefix) });
    w.ok(late.clone()).await;
    // A second save lets us see whether recovery silently discarded the first.
    w.ok(Act::Draft(typed(thing, PHONE, "Other words"))).await;
    let other = DraftId::of(thing, PHONE);
    w.until("the next save", |w| w.drafts.contains_key(&other)).await;
    assert_eq!(texts(w), [("Laptop", prefix), ("Phone", "Other words")]);

    w.say(thing, &text).await;
    w.until("sent by hand", |w| texts(w) == [("Phone", "Other words")]).await;
    w.ok(late).await;
    w.ok(Act::Draft(typed(thing, PHONE, ""))).await;
    w.until("the phone cleared its box", |w| !w.drafts.contains_key(&other)).await;
    assert!(w.drafts.is_empty());
}

#[tokio::test]
async fn a_late_draft_survives_go_on_but_not_the_same_words_sent_by_hand() {
    for mode in [How::KeepDraftNext, How::KeepDraftNow] {
        let folder = tempfile::tempdir().unwrap();
        let mut host = Engine::start(folder.path());
        let mut phone = Window::open(folder.path());
        let thing = phone.thread().await;
        let text = "say Go ahead";
        let (_, mut act) = say(thing, text);
        let Act::Say { how, .. } = &mut act else { unreachable!() };
        *how = mode;
        phone.ok(act).await;
        phone.ended(thing, 1).await;
        host.kill_and_start();

        let mut laptop = Window::open(folder.path());
        let late = Act::Draft(DoDraft { again: true, ..typed(thing, LAPTOP, "say Go") });
        laptop.ok(late.clone()).await;
        phone.ok(Act::Draft(typed(thing, PHONE, "Other words"))).await;
        let other = DraftId::of(thing, PHONE);
        laptop.until("the next save", |w| w.drafts.contains_key(&other)).await;
        assert_eq!(texts(&laptop), [("Laptop", "say Go"), ("Phone", "Other words")], "{mode:?}");
        phone.say(thing, text).await;
        phone.ended(thing, 2).await;
        laptop.until("sent by hand", |w| w.drafts.len() == 1).await;
        laptop.ok(late).await;
        phone.ok(Act::Draft(typed(thing, PHONE, ""))).await;
        laptop.until("the phone cleared its box", |w| !w.drafts.contains_key(&other)).await;
        assert!(laptop.drafts.is_empty());
    }
}

#[tokio::test]
async fn a_late_draft_stays_sent_after_a_hundred_newer_messages() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.make(Kind::Room).await;
    w.say(thing, "Half a sentence").await;
    for _ in 0..99 {
        w.say(thing, "More").await;
    }
    for newer in [99, 100] {
        if newer == 100 {
            w.say(thing, "One more").await;
        }
        w.ok(Act::Draft(DoDraft { again: true, ..typed(thing, LAPTOP, "Half a") })).await;
        let other = format!("Unsent {newer}");
        w.ok(Act::Draft(typed(thing, PHONE, &other))).await;
        w.until("the next save", |w| w.drafts.values().any(|it| it.text == other)).await;
        assert_eq!(texts(&w), [("Phone", other.as_str())], "{newer} newer messages");
    }
}

#[tokio::test]
async fn sent_on_one_it_is_gone_on_all_and_does_not_come_back_a_day_later() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let (mut w, mut phone) = (Window::open(folder.path()), Window::open(folder.path()));
    let thing = w.thread().await;
    w.ok(Act::Draft(typed(thing, LAPTOP, "say Half"))).await;
    phone.until("the words", |w| w.drafts.len() == 1).await;
    phone.look_at(thing).await;
    // The phone sends the whole of it, and its line breaks before it can say anything of the draft.
    phone.say(thing, "say Half a sentence").await;
    w.until("gone", |w| w.drafts.is_empty()).await;
    phone.ended(thing, 1).await;
    // More was typed at the laptop before it slept.
    w.ok(Act::Draft(DoDraft { again: true, ..typed(thing, LAPTOP, "say Half a sen") })).await;
    w.ok(Act::Draft(DoDraft { again: true, ..typed(thing, LAPTOP, "say Something else") })).await;
    phone.until("only what nobody sent", |w| texts(w) == [("Laptop", "say Something else")]).await;
    // What came from an agent was not said by the person.
    w.say(thing, "say Never").await;
    w.ended(thing, 2).await;
    w.ok(Act::Draft(DoDraft { again: true, ..typed(thing, PHONE, "Never") })).await;
    phone.until("both", |w| texts(w) == [("Laptop", "say Something else"), ("Phone", "Never")]).await;
}

#[tokio::test]
async fn a_sent_first_save_stays_sent_across_receipt_expiry() {
    for (days, marked) in [(89_i64, false), (89, true), (91, true)] {
        let folder = tempfile::tempdir().unwrap();
        let host = Engine::start(folder.path());
        let mut phone = Window::open(folder.path());
        let thing = phone.thread().await;
        let mut laptop = Window::open(folder.path());
        laptop.until("the thread", |w| w.things.contains_key(&thing)).await;
        let first = |rev| {
            let mut save = typed(thing, LAPTOP, "say Check");
            if marked {
                save.over.push((save.draft, rev));
            }
            Act::Draft(save)
        };
        let save = first(laptop.thing(thing).rev);
        let id = ActId::new();
        laptop.send(Up::Do(Do { id, act: save.clone() }));
        phone.until("the first save", |w| texts(w) == [("Laptop", "say Check")]).await;
        // Leave both the row and the receipt unread.
        drop(laptop);
        let (item, send) = say(thing, "say Check the hours");
        let sent = ActId::new();
        assert_eq!(phone.act_as(sent, send).await, Outcome::Ok);
        phone.ended(thing, 1).await;
        assert!(phone.drafts.is_empty());
        drop(phone);
        drop(host);

        // Age both receipts. Opening the file runs the host's own expiry rule.
        let file = folder.path().join("nova.db");
        let db = rusqlite::Connection::open(&file).unwrap();
        let age = days * 24 * 3600 * 1000;
        let sql = "UPDATE acts SET at = at - ? WHERE id IN (?, ?)";
        assert_eq!(db.execute(sql, rusqlite::params![age, id.0, sent.0]).unwrap(), 2);
        drop(db);
        let _host = Engine::start(folder.path());
        let mut desk = Window::open(folder.path());
        desk.look_at(thing).await;
        let after = desk.all(thing).find(|i| i.id == item).unwrap().rev;
        let db = rusqlite::Connection::open(&file).unwrap();
        let sql = "SELECT EXISTS(SELECT 1 FROM acts WHERE id = ?)";
        let cached: bool = db.query_row(sql, [sent.0], |r| r.get(0)).unwrap();
        assert_eq!(cached, days < 90);
        assert_eq!(desk.act_as(id, save).await, Outcome::Ok);
        desk.ok(Act::Draft(typed(thing, PHONE, "Unrelated"))).await;
        desk.until("the next save", |w| w.drafts.contains_key(&DraftId::of(thing, PHONE))).await;
        assert_eq!(texts(&desk), [("Phone", "Unrelated")], "{days} days, marked={marked}");

        // The same prefix typed anew in the same slot must still save.
        desk.ok(first(after)).await;
        desk.until("typed anew", |w| texts(w) == [("Laptop", "say Check"), ("Phone", "Unrelated")]).await;
    }
}

#[tokio::test]
async fn a_new_first_save_survives_an_unseen_phone_send_after_receipt_expiry() {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut phone = Window::open(folder.path());
    let thing = phone.thread().await;
    let mut laptop = Window::open(folder.path());
    laptop.until("the thread", |w| w.things.contains_key(&thing)).await;
    let before = laptop.thing(thing).rev;
    assert!(before > 0);
    let mut draft = typed(thing, LAPTOP, "say Check");
    draft.over.push((draft.draft, before));
    let save = Act::Draft(draft);
    let old = ActId::new();
    laptop.send(Up::Do(Do { id: old, act: save.clone() }));
    phone.until("the first save", |w| texts(w) == [("Laptop", "say Check")]).await;
    drop(laptop);

    let text = "say Check the hours";
    let (item, send) = say(thing, text);
    let sent = ActId::new();
    assert_eq!(phone.act_as(sent, send).await, Outcome::Ok);
    phone.ended(thing, 1).await;
    assert!(phone.drafts.is_empty());
    drop(phone);
    drop(host);

    let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let age = 91_i64 * 24 * 3600 * 1000;
    let sql = "UPDATE acts SET at = at - ? WHERE id IN (?, ?)";
    assert_eq!(db.execute(sql, rusqlite::params![age, old.0, sent.0]).unwrap(), 2);
    drop(db);
    let _host = Engine::start(folder.path());
    let mut desk = Window::open(folder.path());

    // A later workspace row tells us the window has seen any draft changes.
    assert_eq!(desk.act_as(old, save.clone()).await, Outcome::Ok);
    let marker = desk.workspace().await;
    desk.until("after replay", |w| w.spaces.contains_key(&marker)).await;
    assert!(desk.drafts.is_empty(), "the old save was already sent");

    // The same words typed anew before hearing of the send differ only by act id.
    let fresh = ActId::new();
    assert_ne!(fresh, old);
    assert_eq!(desk.act_as(fresh, save).await, Outcome::Ok);
    let marker = desk.workspace().await;
    desk.until("after the new save", |w| w.spaces.contains_key(&marker)).await;
    assert_eq!(texts(&desk), [("Laptop", "say Check")]);
    assert_eq!(desk.drafts[&DraftId::of(thing, LAPTOP)].thing, thing);

    desk.look_at(thing).await;
    let messages: Vec<_> = desk
        .all(thing)
        .filter_map(|it| match &it.body {
            Body::Said(s) if s.by == Who::Me => Some((it.id, s.text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(messages, [(item, text)]);
}

#[tokio::test]
async fn a_send_before_the_copied_draft_does_not_cancel_its_recovery() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let text = "say Check the hours";
    w.say(thing, text).await;
    w.ended(thing, 1).await;
    w.ok(Act::Draft(typed(thing, PHONE, text))).await;
    w.until("the second copy", |w| texts(w) == [("Phone", text)]).await;
    let over = seen(&w);
    w.ok(Act::Draft(DoDraft { again: true, over, ..typed(thing, LAPTOP, text) })).await;
    w.until("the copy was taken", |w| !w.drafts.contains_key(&DraftId::of(thing, PHONE))).await;
    assert_eq!(texts(&w), [("Laptop", text)]);
}

#[tokio::test]
async fn it_goes_with_its_thread_and_a_late_one_does_not_bring_it_back() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let (mut w, mut phone) = (Window::open(folder.path()), Window::open(folder.path()));
    let (thing, other) = (w.thread().await, w.thread().await);
    for thing in [thing, other] {
        w.ok(Act::Draft(typed(thing, LAPTOP, "Here"))).await;
    }
    w.ok(Act::Delete { id: thing }).await;
    phone.ok(Act::Draft(typed(thing, PHONE, "There"))).await;
    phone.until("one", |w| w.drafts.len() == 1).await;
    assert_eq!(phone.drafts.values().next().unwrap().thing, other);
    let mut later = Window::open(folder.path());
    later.until("the other one", |w| w.drafts.len() == 1).await;
}

#[tokio::test]
async fn no_agent_hears_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let (thing, looks) = (w.thread().await, ThingId::new());
    let kind = Kind::Thread { pick: Some(pick("fine")) };
    w.ok(Act::Make { id: looks, workspace: w.things[&thing].workspace, kind, name: None }).await;
    w.look_at(looks).await;
    w.ok(Act::Draft(typed(thing, LAPTOP, "The heron nests"))).await;
    w.say(thing, "say The stork nests").await;
    w.ended(thing, 1).await;
    // Another one of the same project looks for both.
    for words in ["stork", "heron"] {
        let ends = w.ends(looks).len();
        w.say(looks, &format!("tool find {{\"words\": \"{words}\"}}")).await;
        w.ended(looks, ends + 1).await;
        let answer = w.words(looks).last().unwrap().to_string();
        assert_eq!(answer.contains(&format!("{words} nests")), words == "stork", "{answer}");
    }
    assert!(told(folder.path()).iter().all(|line| !line.contains("heron nests")), "an agent was told");
}

#[tokio::test]
async fn an_id_of_something_else_is_refused_and_so_is_a_book() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    let it = DoDraft { draft: DraftId(thing.0), ..typed(thing, LAPTOP, "x") };
    assert_eq!(w.no(Act::Draft(it)).await, NoCode::Clash);
    let long = "x".repeat(drafts::LONG + 1);
    assert_eq!(w.no(Act::Draft(typed(thing, LAPTOP, &long))).await, NoCode::Invalid);
    let page = w.make(Kind::Terminal { shell: None }).await;
    assert_eq!(w.no(Act::Draft(typed(page, LAPTOP, "ls"))).await, NoCode::Invalid);
    assert!(w.drafts.is_empty());
}

/// Two devices type into three threads and send, and the engine is killed all the time. In the end each device has one
/// draft where it typed last, and no words came back that were sent.
#[tokio::test]
async fn two_devices_type_and_send_while_the_engine_is_killed() {
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let mut luck = luck_of(number("NOVA_SEED").unwrap_or(1));
    let kills = number("NOVA_KILLS").unwrap_or(12);
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut all = [Window::open(folder.path()), Window::open(folder.path())];
    let mut things = vec![];
    for _ in 0..3 {
        things.push(all[0].thread().await);
    }
    // What each device has in the box of each thread, and its last act about it.
    let mut has = [[const { (String::new(), None) }; 3], [const { (String::new(), None) }; 3]];
    for kill in 0..kills {
        for step in 0..8 {
            let (who, at) = (luck(2) as usize, luck(3) as usize);
            let (w, (text, last)) = (&all[who], &mut has[who][at]);
            let device = [LAPTOP, PHONE][who];
            if luck(4) == 0 && !text.is_empty() {
                let (_, act) = say(things[at], &format!("say {text}"));
                w.send(Up::Do(Do { id: ActId::new(), act }));
                text.clear();
            } else {
                *text = format!("{who} {kill} {step}");
            }
            let id = ActId::new();
            // A window lets go of the one before only once it has its answer: until then it says that one again.
            let answered = last.replace(id).filter(|last: &ActId| w.done.iter().any(|(id, _)| id == last));
            let it = DoDraft { last: answered, ..typed(things[at], device, text) };
            w.send(Up::Do(Do { id, act: Act::Draft(it) }));
        }
        for w in &mut all {
            w.wait(luck(20)).await;
        }
        host.kill_and_start();
    }
    let mut must: Vec<(ThingId, Uuid, String)> = vec![];
    for (who, has) in has.iter().enumerate() {
        for (at, (text, _)) in has.iter().enumerate().filter(|(_, (text, _))| !text.is_empty()) {
            must.push((things[at], [LAPTOP, PHONE][who], text.clone()));
        }
    }
    must.sort();
    for w in &mut all {
        w.until("the last words of each", |w| {
            let has = w.drafts.values().map(|it| {
                let device = if it.on == "Laptop" { LAPTOP } else { PHONE };
                (it.thing, device, it.text.clone())
            });
            let mut has: Vec<_> = has.collect();
            has.sort();
            has == must
        })
        .await;
    }
}

/// splitmix64
fn luck_of(mut state: u64) -> impl FnMut(u64) -> u64 {
    move |below| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    }
}
