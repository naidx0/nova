//! A call can reach the paired engine even if its reply never reaches the caller.
#![allow(clippy::unwrap_used)]

use crate::house::{self, House, LONG_ENOUGH};
use nova_link::{Accepted, Out};
use nova_model::ThingId;
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

async fn request(house: &House, from: &str, guest: bool, active: bool, it: &Value) -> Option<Value> {
    let (here, there) = tokio::io::duplex(16 * 1024);
    let entry = Accepted {
        stream: Box::new(there),
        who: Some(from.into()),
        thread: guest.then(ThingId::new),
        active: Box::new(move || active),
    };
    assert!(house.door.send(entry).await.is_ok());
    let (mut ear, line, send) = nova_link::open(Box::new(here));
    line.send(Out::words(it).unwrap());
    timeout(LONG_ENOUGH, async {
        tokio::select! {
            _ = send => None,
            reply = ear.next() => reply.ok(),
        }
    })
    .await
    .unwrap()
}

fn stop(id: Uuid, start: Uuid) -> Value {
    json!({"stop":{"id":id,"start":start}})
}

fn start(id: Uuid, thread: ThingId, words: &str) -> Value {
    json!({"start":{"by":{"id":id,"thread":thread,"rights":"asks","depth":0,"hops":0},
        "job":{"words":words,"agent":"pretend"}}})
}

#[tokio::test]
async fn a_paired_stop_before_start_survives_losing_the_reply_and_restarting() {
    let (mut house, owner) = House::new().await;
    let (id, job) = (Uuid::now_v7(), Uuid::now_v7());
    let ask = stop(id, job);
    // The line is cut after the write. The sender has no answer to keep.
    let lost = request(&house, "home", false, true, &ask).await;
    assert!(lost.is_some(), "the receiver never answered the stop");
    drop((lost, owner));
    house.host.end();
    (house.door, house.host) = house::start(house.folder.path());
    let _owner = house::here(house.folder.path()).await;
    let first = request(&house, "home", false, true, &ask).await.unwrap();
    assert_eq!(first, json!({"id":id,"result":{"Ok":"stopped"}}));
    let clash = request(&house, "home", false, true, &stop(id, Uuid::now_v7())).await.unwrap();
    assert_eq!(clash["result"]["Err"]["code"], "clash");
    let call = start(job, ThingId::new(), "Run the checks");
    let answer = request(&house, "home", false, true, &call).await.unwrap();
    assert_eq!(answer["id"], json!(job));
    assert_eq!(answer["result"]["Err"]["words"], "This helper was stopped before it started.");
    assert_eq!(request(&house, "home", false, true, &call).await.as_ref(), Some(&answer));
    let other = start(job, ThingId::new(), "Something else");
    let clash = request(&house, "home", false, true, &other).await.unwrap();
    assert_eq!(clash["result"]["Err"]["code"], "clash");
}

#[tokio::test]
async fn only_an_admitted_paired_computer_can_leave_a_stop() {
    let (house, _owner) = House::new().await;
    let ask = stop(Uuid::now_v7(), Uuid::now_v7());
    assert!(request(&house, "guest", true, true, &ask).await.is_none());
    assert!(request(&house, "removed", false, false, &ask).await.is_none());
    let mut call = start(Uuid::now_v7(), ThingId::new(), "Read the report");
    call["start"]["by"]["rights"] = "a_newer_setting".into();
    assert!(request(&house, "home", false, true, &call).await.is_none());
    assert!(request(&house, "home", false, true, &ask).await.is_some());
}

#[tokio::test]
async fn when_the_other_computer_cannot_take_work_it_says_which_version_it_needs() {
    let (house, _owner) = House::new().await;
    let list = json!({"service_list":{"workspace":house.space,"reads":true}});
    let about = request(&house, "home", false, true, &list).await.unwrap();
    assert_eq!(about["Ok"]["list"]["computer"], "The computer");
    assert!(about["Ok"]["list"].get("takes_work").is_none());
    let call = start(Uuid::now_v7(), ThingId::new(), "Check");
    let answer = request(&house, "home", false, true, &call).await.unwrap();
    assert_eq!(answer["result"]["Err"]["words"], "The computer needs Nova 0.0.10 for this");
    assert_eq!(request(&house, "home", false, true, &call).await, Some(answer));
    assert!(house.log().is_empty());
}

// Two engines, separate files and a one-way pairing. The receiver has no route to the sender.
use nova_link::{Computer, Later, Outside, Road, Stream, Way};
use nova_model::{
    Body, ItemId, Kind, Pick, Rights, RunId, Said, Sent, Thing, Who,
    paired::{Answer, By, End, Job, Reply, Status},
    servers::Across,
    tools::When,
};
use nova_store::{Keep, Store};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cut {
    Request,
    Result,
    Acknowledgment,
    None,
}

#[derive(Clone)]
struct OneWay {
    door: mpsc::Sender<Accepted>,
    cut: Cut,
    down: Arc<AtomicBool>,
    seen: mpsc::UnboundedSender<(Uuid, Answer)>,
}

impl Outside for OneWay {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }

    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async { Ok(vec![Computer { id: "desktop".into(), road: Box::new(self.clone()) }]) })
    }
}

impl Road for OneWay {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async move {
            if self.down.load(Ordering::SeqCst) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let (home, incoming) = tokio::io::duplex(16384);
            let (outgoing, far) = tokio::io::duplex(16384);
            self.door
                .send(Accepted {
                    stream: Box::new(far),
                    thread: None,
                    who: Some("home".into()),
                    active: Box::new(|| true),
                })
                .await
                .map_err(|_| io::ErrorKind::NotConnected)?;
            let link = self.clone();
            tokio::spawn(async move {
                let (mut request, back, flush) = nova_link::open(Box::new(incoming));
                let (mut reply, forward, send) = nova_link::open(Box::new(outgoing));
                tokio::select! {
                    _=flush=>{}
                    _=send=>{}
                    _=async {
                        let Ok(what)=request.next::<Across>().await else{return};
                        forward.send(Out::words(&what).unwrap());
                        let Ok(answer)=reply.next::<Answer>().await else{return};
                        let at=match what {
                            Across::Watch{received:Some(_),..}=>Cut::Acknowledgment,
                            Across::Watch{..}=>Cut::Result,
                            _=>Cut::Request,
                        };
                        if at==link.cut {
                            link.down.store(true,Ordering::SeqCst);
                        } else {
                            back.send(Out::words(&answer).unwrap());
                            // The engine keeps the line until it has committed the reply.
                            let _=request.frame().await;
                            if link.cut!=Cut::None || at!=Cut::Acknowledgment {return}
                        }
                        let _=link.seen.send((what.id().unwrap(),answer));
                    }=>{}
                }
            });
            Ok(Box::new(home) as Box<dyn Stream>)
        })
    }
}

async fn stopped() -> House {
    let (mut house, seat) = House::new().await;
    drop(seat);
    house.host.end();
    house
}

fn book(house: &House) -> Store {
    Store::open(&house.folder.path().join("nova.db")).unwrap()
}

async fn reconnect(home: &mut House, desktop: &mut House, cut: Cut) -> Answer {
    (desktop.door, desktop.host) = house::start(desktop.folder.path());
    let _there = house::here(desktop.folder.path()).await;
    let (seen, mut reports) = mpsc::unbounded_channel();
    let way = OneWay { door: desktop.door.clone(), cut, down: Arc::default(), seen };
    (home.door, home.host) = house::start_on(home.folder.path(), Some(Arc::new(way)));
    let _here = house::here(home.folder.path()).await;
    let (sent, answer) =
        timeout(LONG_ENOUGH, reports.recv()).await.unwrap_or_else(|_| panic!("nothing at {cut:?}")).unwrap();
    assert_eq!(sent, answer.id);
    home.host.end();
    desktop.host.end();
    answer
}

#[tokio::test]
async fn two_engines_recover_each_answer_without_a_grant_for_the_way_back() {
    let (mut home, mut desktop) = (stopped().await, stopped().await);
    let thread = desktop.thread;
    for more in [false, true] {
        let by = By { id: Uuid::now_v7(), thread: home.thread, rights: Rights::Asks, depth: 0, hops: 0 };
        let request = if more {
            Across::Say { by, to: thread, words: "Check again".into(), when: When::Now, wake: false, wait: true }
        } else {
            Across::Start {
                by,
                job: Box::new(Job { agent: "pretend".into(), words: "Check".into(), ..Job::default() }),
            }
        };
        let end = End { hops: 1, run: RunId::new(), thread, words: format!("Result {}", by.id), status: Status::Done };
        book(&home)
            .write(Keep::Disk, |w| {
                w.queue_for("desktop", &request)?;
                w.sending_to("desktop", &request)
            })
            .unwrap();
        // The remote tool has written but the first answer is missing. Start with exactly that state on both disks.
        let ((answer, ()), _) = book(&desktop)
            .receive("home", &request, |w| {
                let body = Said {
                    by: Who::Agent(home.thread),
                    text: "Run checks".into(),
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                };
                w.add(thread, ItemId(by.id), Some(end.run), Body::Said(body))?;
                let reply = if more {
                    Reply::Told { thread }
                } else {
                    Reply::Started { thread, name: "Tests".into(), branch: None, commit: None, waiting: false }
                };
                Ok((reply, ()))
            })
            .unwrap();
        book(&desktop).write(Keep::Disk, |w| w.finish_to("home", by.id, &end)).unwrap();
        let lost = reconnect(&mut home, &mut desktop, Cut::Request).await;
        assert_eq!(lost, answer);
        let pending = |home: &House| book(home).write(Keep::Soon, |w| w.outgoing()).unwrap().0;
        assert_eq!(pending(&home)[0].id, by.id);
        let result = reconnect(&mut home, &mut desktop, Cut::Result).await;
        assert_eq!(result.result, Ok(Reply::End(end.clone())));
        assert_eq!(pending(&home)[0].id, result.id);
        let ack = reconnect(&mut home, &mut desktop, Cut::Acknowledgment).await;
        // Only the final turn closes the watch. Waiting keeps it alive across a restart.
        assert_eq!(ack.result, Ok(Reply::Closed));
        assert_eq!(pending(&home)[0].id, ack.id);
        let delivered = reconnect(&mut home, &mut desktop, Cut::None).await;
        assert_eq!(delivered, ack);
        assert!(pending(&home).is_empty());
        let (items, _) = book(&home).write(Keep::Soon, |w| w.newest(home.thread, 0, 100)).unwrap();
        // A result is data for the caller, never a new task from the remote session.
        let wakes = items.iter().filter(|it| {
            matches!(&it.body, Body::Said(s) if s.by == Who::Agent(home.thread)
                && s.answers.iter().any(|it| it.from == thread && it.to == ItemId(by.id))
                && s.text.contains(&end.words))
        });
        assert_eq!(wakes.count(), 1);
        let (items, _) = book(&desktop).write(Keep::Soon, |w| w.newest(thread, 0, 100)).unwrap();
        assert_eq!(items.iter().filter(|it| it.id == ItemId(by.id)).count(), 1);
    }
}

type Opening = (tokio::io::DuplexStream, tokio::sync::oneshot::Sender<()>);

#[derive(Clone)]
struct OnTheWay(mpsc::UnboundedSender<Opening>);

#[derive(Default)]
struct Links {
    paths: Vec<(&'static str, OnTheWay)>,
    events: Option<tokio::sync::broadcast::Sender<nova_link::Pairing>>,
    opening: AtomicBool,
}

impl Outside for Links {
    fn look(&self) -> Later<'_, io::Result<Option<Way>>> {
        Box::pin(async { Ok(None) })
    }
    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async {
            Ok(self
                .paths
                .iter()
                .map(|(id, path)| Computer { id: (*id).into(), road: Box::new(path.clone()) })
                .collect())
        })
    }
    fn work_links(&self) -> io::Result<Option<nova_link::WorkLinks>> {
        if self.opening.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(self
            .events
            .as_ref()
            .map(|events| nova_link::WorkLinks { incoming: vec!["home".into()], changes: events.subscribe() }))
    }
}

impl Road for OnTheWay {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async move {
            let (local, remote) = tokio::io::duplex(16384);
            let (let_in, open) = tokio::sync::oneshot::channel();
            self.0.send((remote, let_in)).map_err(|_| io::ErrorKind::NotConnected)?;
            open.await.map_err(|_| io::ErrorKind::NotConnected)?;
            Ok(Box::new(local) as Box<dyn Stream>)
        })
    }
}

async fn restore(requests: &[Across]) -> (House, Store, mpsc::UnboundedReceiver<Opening>) {
    let mut house = stopped().await;
    // Store::open itself records a start. Do that before the engine is running.
    let mut local = book(&house);
    local
        .write(Keep::Disk, |w| {
            for request in requests {
                if let Across::Start { by, .. } | Across::Read { by, .. } = request {
                    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
                    w.put_thing(Thing::new(by.thread, house.space, Kind::Thread { pick }, "Caller".into(), w.now))?;
                }
                w.queue_for("desktop", request)?;
            }
            Ok(())
        })
        .unwrap();
    let (send, receive) = mpsc::unbounded_channel();
    let routes = Links { paths: vec![("desktop", OnTheWay(send))], ..Links::default() };
    (house.door, house.host) = house::start_on(house.folder.path(), Some(Arc::new(routes)));
    (house, local, receive)
}

async fn until_empty(local: &mut Store, limit: Duration) {
    timeout(limit, async {
        while !local.write(Keep::Soon, |w| w.outgoing()).unwrap().0.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn first(opening: Opening) -> (Across, nova_link::Line) {
    let (far, open) = opening;
    let (mut ear, line, send) = nova_link::open(Box::new(far));
    tokio::spawn(send);
    open.send(()).unwrap();
    (timeout(LONG_ENOUGH, ear.next()).await.unwrap().unwrap(), line)
}

fn stop_during_dial(local: &mut Store, stop: &Across) {
    // Only this fixture has two writers. Record the stop before reading the queue, in the same transaction.
    let Across::Stop { id, .. } = stop else { panic!() };
    let (earlier, _) = local
        .write(Keep::Disk, |w| {
            w.keep("test-stop", *id, Some(&true))?;
            w.queue_for("desktop", stop)
        })
        .unwrap();
    assert!(earlier.is_none());
}

#[tokio::test]
async fn a_stop_that_arrives_during_reconnection_goes_before_the_start() {
    let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, depth: 0, hops: 0 };
    let job = Job { agent: "pretend".into(), words: "Check".into(), ..Job::default() };
    let (_home, mut local, mut opening) = restore(&[Across::Start { by, job: Box::new(job) }]).await;
    let waiting = timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap();
    let stop = Across::Stop { id: Uuid::now_v7(), start: by.id };
    stop_during_dial(&mut local, &stop);
    let (sent, line) = first(waiting).await;
    assert_eq!(sent.id(), stop.id());
    line.end(Some(Out::words(&Answer { id: stop.id().unwrap(), result: Ok(Reply::Stopped) }).unwrap()));
    let (check, line) = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    assert!(matches!(check, Across::ServiceList { reads: true, .. }));
    line.end(Some(Out::words(&json!({"Ok":{"list":{"computer":"Desktop","services":[],"takes_work":true}}})).unwrap()));
    let (later, _) = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    assert_eq!(later.id(), Some(by.id));
}

#[tokio::test]
async fn a_slow_reply_to_already_started_work_can_arrive_after_two_seconds() {
    let a = Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    let b = Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    let (_home, _local, mut opening) = restore(&[a.clone(), b.clone()]).await;
    let (sent, line) = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    assert_eq!(sent.id(), a.id());
    tokio::time::sleep(Duration::from_millis(2150)).await;
    line.end(Some(Out::words(&Answer { id: a.id().unwrap(), result: Ok(Reply::Stopped) }).unwrap()));
    let (later, _) = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    assert_eq!(later.id(), b.id(), "the same long answer was abandoned again");
}

#[tokio::test]
async fn a_big_reply_survives_a_reader_pausing_after_its_first_bytes() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut house = stopped().await;
    let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, depth: 0, hops: 0 };
    let read = Across::Read { by, thread: house.thread, from: None };
    let reply = Reply::Words("x".repeat(1 << 20));
    let ((answer, ()), _) = book(&house).receive("home", &read, |_| Ok((reply, ()))).unwrap();
    (house.door, house.host) = house::start(house.folder.path());
    let _owner = house::here(house.folder.path()).await;
    let (mut here, there) = tokio::io::duplex(16 * 1024);
    let entry = Accepted { stream: Box::new(there), who: Some("home".into()), thread: None, active: Box::new(|| true) };
    assert!(house.door.send(entry).await.is_ok());
    let ask = serde_json::to_vec(&read).unwrap();
    here.write_u32_le(ask.len() as u32).await.unwrap();
    here.write_all(&ask).await.unwrap();
    let count = timeout(LONG_ENOUGH, here.read_u32_le()).await.unwrap().unwrap();
    assert!(count > 1 << 20);
    tokio::time::sleep(Duration::from_millis(2200)).await;
    let mut words = vec![0; count as usize];
    timeout(LONG_ENOUGH, here.read_exact(&mut words)).await.unwrap().unwrap();
    assert_eq!(serde_json::from_slice::<Answer>(&words).unwrap(), answer);
}

#[tokio::test]
async fn an_old_computer_gets_no_new_job_even_after_a_restart() {
    let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, depth: 0, hops: 0 };
    let job = Job { agent: "pretend".into(), words: "Check".into(), ..Job::default() };
    let call = Across::Start { by, job: Box::new(job) };
    let (_home, mut local, mut opening) = restore(std::slice::from_ref(&call)).await;
    let (sent, line) = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    assert!(matches!(sent, Across::ServiceList { reads: true, .. }), "asked for work before learning the version");
    line.end(Some(Out::words(&json!({"Ok":{"list":{"computer":"Desktop","services":[]}}})).unwrap()));
    let answer = timeout(LONG_ENOUGH, async {
        loop {
            if let Some(answer) = local.write(Keep::Disk, |w| w.queue_for("desktop", &call)).unwrap().0 {
                break answer;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(answer.id, by.id);
    assert_eq!(answer.result.unwrap_err().words, "Desktop needs Nova 0.0.10 for this");
    assert!(local.write(Keep::Soon, |w| w.outgoing()).unwrap().0.is_empty());
    assert!(opening.try_recv().is_err());
}

#[tokio::test]
async fn another_computer_dialing_does_not_hold_up_a_stop() {
    let mut home = stopped().await;
    let stop = || Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    let (a, b) = (stop(), stop());
    let mut local = book(&home);
    local
        .write(Keep::Disk, |w| {
            w.queue_for("desktop", &a)?;
            w.queue_for("slow", &stop())?;
            Ok(())
        })
        .unwrap();
    let (here, mut fast) = mpsc::unbounded_channel();
    let (there, mut slow) = mpsc::unbounded_channel();
    let routes = Links { paths: vec![("desktop", OnTheWay(here)), ("slow", OnTheWay(there))], ..Links::default() };
    (home.door, home.host) = house::start_on(home.folder.path(), Some(Arc::new(routes)));
    let _stalled = timeout(LONG_ENOUGH, slow.recv()).await.unwrap().unwrap();
    let (sent, line) = first(timeout(LONG_ENOUGH, fast.recv()).await.unwrap().unwrap()).await;
    assert_eq!(sent.id(), a.id());
    stop_during_dial(&mut local, &b);
    line.end(Some(Out::words(&Answer { id: a.id().unwrap(), result: Ok(Reply::Stopped) }).unwrap()));
    let next = timeout(Duration::from_secs(3), fast.recv()).await.unwrap().unwrap();
    assert_eq!(first(next).await.0.id(), b.id());
}

fn read_from_desktop() -> Across {
    let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, depth: 0, hops: 0 };
    Across::Read { by, thread: ThingId::new(), from: None }
}

async fn next_call(opening: &mut mpsc::UnboundedReceiver<Opening>) -> (Across, nova_link::Line) {
    let pair = first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await;
    if !matches!(pair.0, Across::ServiceList { .. }) {
        return pair;
    }
    pair.1
        .end(Some(Out::words(&json!({"Ok":{"list":{"computer":"Desktop","services":[],"takes_work":true}}})).unwrap()));
    first(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap()).await
}

#[tokio::test]
async fn a_stop_gets_its_own_line_while_the_other_answer_is_still_on_the_way() {
    let call = read_from_desktop();
    let (_home, mut local, mut opening) = restore(std::slice::from_ref(&call)).await;
    let (sent, _slow) = next_call(&mut opening).await;
    assert_eq!(sent.id(), call.id());
    let stop = Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    stop_during_dial(&mut local, &stop);
    let quick = timeout(Duration::from_secs(3), opening.recv()).await.unwrap().unwrap();
    assert_eq!(first(quick).await.0.id(), stop.id());
}

#[tokio::test]
async fn a_reply_we_cannot_read_does_not_block_following_work_or_wait_forever() {
    let bad = read_from_desktop();
    let good = read_from_desktop();
    let (_home, mut local, mut opening) = restore(&[bad.clone(), good.clone()]).await;
    let mut attempts = 0;
    let (mut answered, mut collected) = (false, false);
    while attempts < 3 || !answered || !collected {
        let (call, line) = next_call(&mut opening).await;
        // The good answer now has its own receipt so that the other computer can release the text.
        if let Across::Collected { id, read } = call {
            assert!(answered && !collected);
            assert_eq!(Some(read), good.id());
            collected = true;
            line.end(Some(Out::words(&Answer { id, result: Ok(Reply::Closed) }).unwrap()));
        } else if call.id() == good.id() {
            assert!(!answered);
            answered = true;
            line.end(Some(
                Out::words(&Answer { id: call.id().unwrap(), result: Ok(Reply::Words("Good".into())) }).unwrap(),
            ));
        } else {
            assert_eq!(call.id(), bad.id());
            attempts += 1;
            assert!(attempts == 1 || answered, "later work had to wait for a retry");
            assert!(attempts <= 3);
            line.end(Some(Out::words(&json!({"id":call.id(),"result":{"Ok":"waiting"},"new":true})).unwrap()));
        }
    }
    until_empty(&mut local, LONG_ENOUGH).await;
    let answer = local.write(Keep::Disk, |w| w.queue_for("desktop", &bad)).unwrap().0.unwrap();
    assert!(answer.result.unwrap_err().words.contains("answer"));
    let saved = local.write(Keep::Disk, |w| w.queue_for("desktop", &good)).unwrap().0.unwrap();
    assert_eq!(saved.result, Ok(Reply::Words("Good".into())));
}

#[tokio::test]
async fn a_missing_line_gets_a_longer_pause_between_attempts() {
    let (_home, _local, mut opening) = restore(&[read_from_desktop()]).await;
    for _ in 0..2 {
        drop(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap());
    }
    assert!(timeout(Duration::from_millis(1450), opening.recv()).await.is_err());
    assert!(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().is_some());
}

#[tokio::test]
async fn work_queued_before_a_computer_was_removed_cannot_run_when_it_pairs_again() {
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = By { id: Uuid::now_v7(), thread: home.thread, rights: Rights::Reads, depth: 0, hops: 0 };
    let call = Across::Start { by, job: Box::new(Job::default()) };
    local.write(Keep::Disk, |w| w.queue_for("desktop", &call)).unwrap();
    (home.door, home.host) = house::start_on(home.folder.path(), Some(Arc::new(Links::default())));
    until_empty(&mut local, Duration::from_secs(3)).await;
    home.host.end();
    let answer = local.write(Keep::Disk, |w| w.queue_for("desktop", &call)).unwrap().0.unwrap();
    let reason = answer.result.unwrap_err().words;
    let items = local.write(Keep::Soon, |w| w.newest(home.thread, 0, 100)).unwrap().0;
    assert!(items.iter().any(|it| matches!(&it.body, Body::Said(s) if s.text.contains(&reason))));
}

fn connected(
    home: &mut House,
) -> (tokio::sync::broadcast::Sender<nova_link::Pairing>, mpsc::UnboundedReceiver<Opening>) {
    let (here, opening) = mpsc::unbounded_channel();
    let (events, _) = tokio::sync::broadcast::channel(8);
    let road = Links { paths: vec![("desktop", OnTheWay(here))], events: Some(events.clone()), ..Links::default() };
    (home.door, home.host) = house::start_on(home.folder.path(), Some(Arc::new(road)));
    (events, opening)
}

fn incoming(home: &House, local: &mut Store, running: bool) -> By {
    let thread = home.thread;
    let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, depth: 0, hops: 0 };
    let call = Across::Start { by, job: Box::new(Job::default()) };
    local
        .receive("home", &call, |w| {
            let said = Said {
                by: Who::Agent(by.thread),
                text: "say Running\nwait".into(),
                files: vec![],
                pick: running.then(|| Pick { agent: "pretend".into(), model: None, effort: None }),
                sent: Sent::Waiting,
                answers: vec![],
                left_out: false,
            };
            if running {
                w.change_thing(thread, |it| it.mark = nova_model::Mark::Working { work: nova_model::Work::Think })?;
            }
            w.add(thread, ItemId(by.id), None, Body::Said(said))?;
            Ok((Reply::Started { thread, name: "Helper".into(), branch: None, commit: None, waiting: !running }, ()))
        })
        .unwrap();
    by
}

#[tokio::test]
async fn removing_the_sender_stops_a_running_helper() {
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = incoming(&home, &mut local, true);
    let (events, _opening) = connected(&mut home);
    let mut owner = house::here(home.folder.path()).await;
    owner.open(home.thread);
    owner.until_said("Running").await;
    let item = local.write(Keep::Soon, |w| w.item(ItemId(by.id))).unwrap().0.unwrap();
    assert!(item.run.is_some());
    assert!(events.send(nova_link::Pairing::Removed("home".into())).is_ok());
    owner.until_over().await;
    assert!(
        owner
            .items()
            .iter()
            .any(|it| it.run == item.run && matches!(&it.body, Body::Ended(end) if end.why == nova_model::Why::Stopped))
    );
}

#[tokio::test]
async fn a_line_coming_back_breaks_the_pause_and_removal_stops_the_other_way_too() {
    use nova_link::Pairing;
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = incoming(&home, &mut local, false);
    let stop = Across::Stop { id: Uuid::now_v7(), start: Uuid::now_v7() };
    local.write(Keep::Disk, |w| w.queue_for("desktop", &stop)).unwrap();
    let (events, mut opening) = connected(&mut home);
    drop(timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _ = events.send(Pairing::Back("desktop".into()));
    let _open = timeout(Duration::from_millis(650), opening.recv()).await.unwrap().unwrap();
    let watch = || Across::Watch { id: Uuid::now_v7(), start: by.id, received: None };
    let poll = |s: &mut Store| {
        s.receive("home", &watch(), |_| -> nova_store::Result<(Reply, ())> { panic!() }).unwrap().0.0.result
    };
    assert_eq!(poll(&mut local), Ok(Reply::Waiting), "no outgoing grant is needed for incoming work");
    // Even if the same names are already paired again, they must not inherit earlier work.
    let _ = events.send(Pairing::Removed("home".into()));
    let _ = events.send(Pairing::Removed("desktop".into()));
    until_empty(&mut local, Duration::from_secs(3)).await;
    home.host.end();
    assert_eq!(poll(&mut local), Ok(Reply::Closed));
    let item = local.write(Keep::Soon, |w| w.item(ItemId(by.id))).unwrap().0.unwrap();
    assert!(matches!(item.body, Body::Said(s) if s.sent == Sent::TakenBack));
}

#[tokio::test]
async fn a_restarted_helper_waits_for_the_current_pairings() {
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = incoming(&home, &mut local, true);
    let road = Arc::new(Links { opening: AtomicBool::new(true), ..Links::default() });
    (home.door, home.host) = house::start_on(home.folder.path(), Some(road.clone()));
    let _owner = house::here(home.folder.path()).await;
    let item = |local: &mut Store| local.write(Keep::Soon, |w| w.item(ItemId(by.id))).unwrap().0.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(item(&mut local).run.is_none(), "the helper ran before we knew who was still paired");
    road.opening.store(false, Ordering::SeqCst);
    timeout(LONG_ENOUGH, async {
        loop {
            let it = item(&mut local);
            assert!(it.run.is_none());
            if matches!(it.body, Body::Said(s) if s.sent == Sent::TakenBack) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn reads_the_persons_own_words_run_while_the_road_cannot_be_opened() {
    let mut home = stopped().await;
    let mut local = book(&home);
    incoming(&home, &mut local, false);
    drop(local);
    let road = Arc::new(Links { opening: AtomicBool::new(true), ..Links::default() });
    (home.door, home.host) = house::start_on(home.folder.path(), Some(road));
    let mut owner = house::here(home.folder.path()).await;
    owner.open(home.thread);
    assert_eq!(owner.says(home.thread, "say Mine").await, nova_model::Outcome::Ok);
    timeout(Duration::from_secs(8), owner.until_said("Mine")).await.expect("the person's own session stands still");
}

#[tokio::test]
async fn stop_reaches_a_persons_turn_before_the_road_is_open() {
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = incoming(&home, &mut local, true);
    let road = Arc::new(Links { opening: AtomicBool::new(true), ..Links::default() });
    (home.door, home.host) = house::start_on(home.folder.path(), Some(road));
    let mut owner = house::here(home.folder.path()).await;
    owner.open(home.thread);
    assert_eq!(owner.says(home.thread, "say Local\nwait").await, nova_model::Outcome::Ok);
    timeout(LONG_ENOUGH, owner.until_said("Local")).await.unwrap();
    owner.does(nova_model::Act::Stop { thing: home.thread }).await;
    timeout(LONG_ENOUGH, owner.until_over()).await.unwrap();
    assert!(owner.items().iter().any(|i| matches!(&i.body, Body::Ended(end) if end.why == nova_model::Why::Stopped)));
    let item = local.write(Keep::Soon, |w| w.item(ItemId(by.id))).unwrap().0.unwrap();
    assert!(item.run.is_none(), "the unverified helper started");
    assert!(!owner.talk().iter().any(|(_, text)| text == "Running"));
}

#[tokio::test]
async fn a_verified_message_resumes_after_the_persons_own_turn() {
    let mut home = stopped().await;
    let mut local = book(&home);
    let by = incoming(&home, &mut local, true);
    let road = Arc::new(Links {
        opening: AtomicBool::new(true),
        events: Some(tokio::sync::broadcast::channel(8).0),
        ..Links::default()
    });
    (home.door, home.host) = house::start_on(home.folder.path(), Some(road.clone()));
    let mut owner = house::here(home.folder.path()).await;
    owner.open(home.thread);
    assert_eq!(owner.says(home.thread, "say Mine").await, nova_model::Outcome::Ok);
    owner.until_said("Mine").await;
    owner.until_over().await;
    let run = |db: &mut Store| db.write(Keep::Soon, |w| w.item(ItemId(by.id))).unwrap().0.unwrap().run;
    assert!(run(&mut local).is_none());
    road.opening.store(false, Ordering::SeqCst);
    timeout(LONG_ENOUGH, owner.until_said("Running")).await.unwrap();
    assert!(run(&mut local).is_some());
    owner.does(nova_model::Act::Stop { thing: home.thread }).await;
    owner.until_over().await;
}

async fn cancelling_words() -> (House, Store, mpsc::UnboundedReceiver<Opening>, Uuid, Uuid) {
    let mut home = stopped().await;
    let mut local = book(&home);
    let to = ThingId::new();
    let say = |words: &str| Across::Say {
        by: By { id: Uuid::now_v7(), thread: home.thread, rights: Rights::Reads, depth: 0, hops: 0 },
        to,
        words: words.into(),
        when: When::Instead,
        wake: false,
        wait: false,
    };
    let (words, blank) = (say("Check"), say(""));
    let id = words.id().unwrap();
    local
        .write(Keep::Disk, |w| {
            w.queue_for("desktop", &words)?;
            w.sending_to("desktop", &words)?;
            w.queue_for("desktop", &blank)?;
            // The original answer crossed the cancellation. Only the two stops are left.
            let answer = Answer { id, result: Ok(Reply::Told { thread: to }) };
            w.delivered("desktop", &answer, |_, _| Ok(()))?;
            assert_eq!(w.outgoing()?.len(), 2);
            Ok(())
        })
        .unwrap();
    let (_events, opening) = connected(&mut home);
    (home, local, opening, id, blank.id().unwrap())
}

async fn confirmed_stop(lost: bool) {
    let (_home, mut local, mut opening, earlier, blank) = cancelling_words().await;
    let (stop, mut reply) = next_call(&mut opening).await;
    assert!(matches!(stop, Across::Stop { start, .. } if start == earlier));
    let id = stop.id().unwrap();
    if lost {
        reply.end(None);
        let (far, open) = timeout(LONG_ENOUGH, opening.recv()).await.unwrap().unwrap();
        // A slow dial lasts beyond the first retry. It must not start another timer for the blank.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        let (mut ear, line, send) = nova_link::open(Box::new(far));
        tokio::spawn(send);
        open.send(()).unwrap();
        let (retry, line) = match timeout(LONG_ENOUGH, ear.next::<Across>()).await.unwrap() {
            Ok(request) => (request, line),
            Err(_) => next_call(&mut opening).await,
        };
        assert_eq!(retry.id(), Some(id));
        reply = line;
    }
    reply.end(Some(Out::words(&Answer { id, result: Ok(Reply::Stopped) }).unwrap()));
    let (sent, line) = timeout(Duration::from_millis(650), next_call(&mut opening))
        .await
        .expect("the blank waited for a retry of its own after the stop was confirmed");
    assert_eq!(sent.id(), Some(blank));
    line.end(Some(Out::words(&Answer { id: blank, result: Ok(Reply::Stopped) }).unwrap()));
    until_empty(&mut local, LONG_ENOUGH).await;
}

#[tokio::test]
async fn the_blank_goes_out_as_soon_as_the_stop_is_confirmed() {
    confirmed_stop(false).await;
}

#[tokio::test]
async fn a_lost_stop_reply_does_not_make_the_blank_wait_for_its_own_retry() {
    confirmed_stop(true).await;
}
