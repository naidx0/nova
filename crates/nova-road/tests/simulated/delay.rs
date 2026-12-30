//! cargo test -p nova-road --test simulated -- --ignored --exact company::delay::measure --nocapture
//! NOVA_VIRTUAL=1 runs the same walk on Tokio's clock, excluding CPU and disk time.
use super::*;
use crate::net::{Day, Router};
use nova_host::{WRITTEN, Written};
use nova_model::ItemId;
use std::{cell::RefCell, collections::BTreeMap};
use tokio::time::Instant;

#[derive(Default)]
struct Writes {
    states: Vec<(ThingId, Mark, Instant)>,
    words: BTreeMap<(ItemId, u64), Instant>,
}

thread_local! {
    static WRITES: RefCell<Writes> = RefCell::default();
}

fn record(write: Written) {
    WRITES.with_borrow_mut(|writes| match write {
        Written::State(id, mark) => writes.states.push((id, mark, Instant::now())),
        Written::Word(id, at) => {
            assert!(writes.words.insert((id, at), Instant::now()).is_none());
        }
    });
}

fn ms(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.
}

fn stats(mut times: Vec<f64>) -> String {
    times.sort_by(f64::total_cmp);
    let n = times.len();
    format!("{:.2}/{:.2}({n})", times[n / 2], times[(n * 95).div_ceil(100) - 1])
}

async fn state(w: &mut Window, thread: ThingId, is: fn(Mark) -> bool) -> Instant {
    w.until(|w| w.desk.thing(thread).is_some_and(|t| is(t.mark))).await.expect("state reached the desk");
    WRITES.with_borrow(|writes| {
        writes.states.iter().find(|&&(id, mark, _)| id == thread && is(mark)).expect("written on host").2
    })
}

async fn bind(net: &Net, keys: Arc<Memory>) -> Device {
    let who = Identity::open(keys).expect("device");
    let builder = net.builder(0, who.id());
    who.bind(builder, RelayMode::Disabled).await.expect("private line")
}

fn engine(device: Device, name: &str, dir: tempfile::TempDir) -> Host {
    let door = device.managed(dir.path());
    Host::in_folder(device, name, dir, door)
}

struct Pair {
    net: Net,
    keys: Arc<Memory>,
    a: Host,
    b: Host,
    here: Window,
    far: Window,
    id: ThingId,
}

async fn pair(delay: u64, loss: u64) -> Pair {
    let net = Net::new(71, Day { delay, loss, router: [Router::Open; 2], ..clear() });
    net.fixed(delay);
    let keys = Memory::new();
    let dir = || tempfile::tempdir().expect("engine folder");
    let a = engine(bind(&net, keys.clone()).await, "a", dir());
    let b = engine(device(&net, 1).await, "b", dir());
    assert!(a.device.sockets().is_empty() && b.device.sockets().is_empty());
    let mut here = Window::new(nova_link::Local::of(a.dir.path()).expect("local"), Saved::new(), 1);
    here.until(|w| w.listed && w.agents).await.expect("host started");
    let id = here.desk.new_tab(Strip::Agent);
    here.say(id, "say hello").expect("first turn");
    here.until(|w| w.has(id, "hello")).await.expect("first word");
    let control = nova_road::Control::of(b.dir.path()).expect("local control");
    let offer = a.device.invite().await.expect("offer");
    let paired = control.pair(offer.link(), offer.digits()).await.expect("pair");
    let mut far = Window::new(control.road(paired), Saved::new(), 2);
    far.until(|w| w.listed && w.agents).await.expect("list");
    far.open(id).await.expect("thread");
    Pair { net, keys, a, b, here, far, id }
}

async fn restart(net: &Net, a: Host, keys: Arc<Memory>, far: &mut Window) -> (Host, f64) {
    // Lose the close packets too, as on a power loss. Keep only the folder and the private test store.
    net.cut();
    a.engine.abort();
    let _ = a.engine.await;
    a.device.close().await;
    net.restore();
    let before = far.welcomes;
    let restart = Instant::now();
    let a = engine(bind(net, keys).await, "a", a.dir);
    far.until(|w| w.welcomes > before && w.listed && w.here()).await.expect("restarted");
    (a, ms(restart.elapsed()))
}

async fn helper_start(far: &mut Window, id: ThingId) -> f64 {
    WRITES.with_borrow_mut(|w| w.states.clear());
    far.say(id, "help t asks Explore | Check | Look.\nsleep 350\nhelp t done Fine.\nsay helped").expect("helper");
    far.until(|w| w.desk.things().any(|t| t.from == Some(id) && matches!(t.mark, Mark::Working { .. })))
        .await
        .expect("helper on the list");
    let helper = WRITES.with_borrow(|w| {
        let (_, _, wrote) = w
            .states
            .iter()
            .find(|&&(who, mark, _)| who != id && matches!(mark, Mark::Working { .. }))
            .expect("helper started");
        ms(wrote.elapsed())
    });
    far.until(|w| w.has(id, "helped")).await.expect("helper finished");
    helper
}

async fn turns(here: &mut Window, far: &mut Window, id: ThingId, line: f64) -> [Vec<f64>; 4] {
    let (mut working, mut asks, mut done, mut press) = (vec![], vec![], vec![], vec![]);
    for n in 0..24 {
        far.trace = (n == 0 || n == 23) && std::env::var_os("NOVA_MESSAGES").is_some();
        WRITES.with_borrow_mut(|w| w.states.clear());
        let sent = Instant::now();
        far.say(id, &format!("choose a, b\nsay reply {n}")).expect("press");
        let wrote = state(far, id, |m| matches!(m, Mark::Working { .. })).await;
        working.push(ms(wrote.elapsed()) - line);
        press.push(ms(wrote - sent) - line);
        asks.push(ms(state(far, id, |m| m == Mark::Asks).await.elapsed()) - line);
        far.until(|w| question(w, id).is_some()).await.expect("question");
        WRITES.with_borrow_mut(|w| w.states.clear());
        far.desk.answer(id, question(far, id).expect("choice"), Answer::Picked(vec![0]));
        done.push(ms(state(far, id, |m| matches!(m, Mark::Fresh | Mark::Seen)).await.elapsed()) - line);
        let reply = format!("reply {n}");
        assert!(far.has(id, &reply));
        here.until(|w| w.has(id, &reply)).await.expect("local reply");
    }
    far.trace = false;
    [working, asks, done, press]
}

#[tokio::test(start_paused = true)]
async fn a_long_talk_does_not_make_its_next_question_wait() {
    let Pair { net, a, b, mut here, mut far, id, .. } = pair(30, 0).await;
    WRITTEN.set(Some(record));
    let begin = net.count();
    let [working, asks, done, _] = turns(&mut here, &mut far, id, 30.).await;
    WRITTEN.set(None);
    let bytes = net.count().bytes - begin.bytes;
    eprintln!("24 turns {bytes} bytes, working {} asks {} done {}", stats(working), stats(asks.clone()), stats(done));
    assert!(asks.iter().filter(|&&t| t <= 25.).count() >= 23, "questions took {asks:?}");
    a.end().await;
    b.end().await;
}

async fn walk(rtt: u64) {
    let delay = rtt / 2;
    let line = delay as f64;
    let Pair { net, keys, a, b, mut here, mut far, id } = pair(delay, 1).await;
    WRITTEN.set(Some(record));
    let begin = net.count();
    let [working, asks, done, press] = turns(&mut here, &mut far, id, line).await;
    let turns = net.count().bytes - begin.bytes;
    let helper = helper_start(&mut far, id).await - line;
    here.until(|w| w.has(id, "helped")).await.expect("local helper");

    // Add a known wait below encryption without changing the propagation we subtract.
    net.fixed(delay + 50);
    here.say(id, "type 1").expect("control");
    far.until(|w| !w.offsets.is_empty()).await.expect("control word");
    let control = WRITES.with_borrow(|w| ms(w.words[&far.offsets[0]].elapsed())) - line;
    assert!(control >= 50., "{control}");
    far.until(|w| w.has(id, "Typing: 1")).await.expect("whole control");
    here.until(|w| w.has(id, "Typing: 1")).await.expect("local control");
    net.fixed(delay);
    sleep(Duration::from_secs(1)).await;
    let start = net.count();
    let _ = net.take_lateness();
    let (mut words, mut desk, mut frames) = (vec![], vec![], 0);
    here.say(id, "stream 60\nsay finished").expect("stream");
    let receive = async {
        while !far.has(id, "finished") {
            let at = far.offsets.len();
            far.step().await.expect("next message");
            frames += 1;
            if let Some(key) = far.offsets.get(at) {
                desk.push(ms(far.pieces[key].elapsed()));
                let elapsed = WRITES.with_borrow(|w| ms(w.words[key].elapsed())) - line;
                assert!(
                    far.desk.talk(id).rev().any(|row| {
                        row.id.item == key.0 && matches!(row.is, Is::Words { text, .. } if text.len() as u64 > key.1)
                    }),
                    "fragment missing from the desk"
                );
                words.push(elapsed);
            }
        }
    };
    let (local, ()) = tokio::join!(here.until(|w| w.has(id, "finished")), receive);
    local.expect("local stream");
    assert_eq!(words.len() + 1, WRITES.with_borrow(|w| w.words.len()));
    assert_eq!(here.view(id), far.view(id));
    let end = net.count();
    let lateness = net.take_lateness().into_iter().map(ms).collect();
    WRITTEN.set(None);
    println!(
        "{rtt} ms median/p95(count) working {} asks {} done {} press {} word {} desk {} timer {} turns {turns} helper {helper:.2} control {control:.2} frames {frames} bytes {} packets {} lost {}",
        stats(working),
        stats(asks),
        stats(done),
        stats(press),
        stats(words),
        stats(desk),
        stats(lateness),
        end.bytes - start.bytes,
        end.packets - start.packets,
        end.dropped - start.dropped
    );

    net.cut();
    let cut = Instant::now();
    here.say(id, "say while away").expect("missed turn");
    here.until(|w| w.has(id, "while away")).await.expect("saved while away");
    tokio::time::sleep_until(cut + Duration::from_secs(5)).await;
    net.restore();
    let restored = Instant::now();
    far.until(|w| w.listed && w.here() && w.has(id, "while away")).await.expect("caught up");
    let back = ms(restored.elapsed());
    assert_eq!(here.view(id), far.view(id));

    let (a, restarted) = restart(&net, a, keys, &mut far).await;
    assert_eq!(here.view(id), far.view(id));
    println!("{rtt} ms cut {back:.2} restart {restarted:.2}");
    assert!(!net.count().readable);
    a.end().await;
    b.end().await;
}

#[test]
#[ignore = "a measurement"]
fn measure() {
    std::thread::scope(|threads| {
        for rtt in [20, 60, 150] {
            threads.spawn(move || {
                let mut builder = tokio::runtime::Builder::new_current_thread();
                builder.enable_all().start_paused(std::env::var_os("NOVA_VIRTUAL").is_some());
                builder.build().expect("runtime").block_on(walk(rtt));
            });
        }
    });
}

#[tokio::test(start_paused = true)]
async fn a_restart_wakes_a_reader_that_never_saw_the_close() {
    let Pair { net, a, b, keys, mut far, id, .. } = pair(30, 0).await;
    let (a, elapsed) = restart(&net, a, keys, &mut far).await;
    assert!(elapsed < 1000., "restart took {elapsed} ms");
    far.say(id, "say back").expect("press");
    far.until(|w| w.has(id, "back")).await.expect("back in the thread");
    a.end().await;
    b.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_helper_start_is_not_a_progress_update() {
    let Pair { a, b, mut far, id, .. } = pair(30, 0).await;
    WRITTEN.set(Some(record));
    let elapsed = helper_start(&mut far, id).await;
    WRITTEN.set(None);
    assert!(elapsed < 55., "helper took {elapsed} ms including a 30 ms crossing");
    a.end().await;
    b.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_known_host_can_send_the_list_in_three_round_trips() {
    let net = Net::new(71, Day { router: [Router::Open; 2], ..clear() });
    net.fixed(30);
    let a = Host::start(&net, 0, "a").await;
    let keys = Memory::new();
    let window = || async {
        let who = Identity::open(keys.clone()).expect("window");
        let builder = net.builder(1, who.id());
        who.bind(builder, RelayMode::Disabled).await.expect("line")
    };
    let b = window().await;
    drop(a.pair(&b).await);
    b.close().await;
    let b = window().await;
    let began = Instant::now();
    let mut far = Window::new(b.road(a.device.id()).expect("paired"), Saved::new(), 2);
    far.until(|w| w.here() && w.listed).await.expect("list");
    eprintln!("list after {:?}", began.elapsed());
    assert!(ms(began.elapsed()) < 220., "list after {:?}", began.elapsed());
    a.end().await;
    b.close().await;
}

#[tokio::test(start_paused = true)]
async fn a_five_second_cut_does_not_leave_the_reader_waiting_for_another_handshake() {
    for idle in [0, 250, 500, 750] {
        cut_after(idle).await;
    }
}

async fn cut_after(idle: u64) {
    let Pair { net, a, b, mut far, mut here, id, .. } = pair(30, 0).await;
    sleep(Duration::from_millis(idle)).await;
    net.cut();
    let cut = Instant::now();
    here.say(id, "say missed").expect("new work");
    here.until(|w| w.has(id, "missed")).await.expect("saved");
    tokio::time::sleep_until(cut + Duration::from_secs(5)).await;
    net.restore();
    let back = Instant::now();
    far.until(|w| w.here() && w.listed && w.has(id, "missed")).await.expect("caught up");
    eprintln!("cut after {idle} ms took {:?}", back.elapsed());
    assert!(back.elapsed() < Duration::from_secs(1), "catch up took {:?}", back.elapsed());
    a.end().await;
    b.end().await;
}

#[tokio::test(start_paused = true)]
async fn one_press_sends_only_the_committed_thread_row() {
    let Pair { a, b, mut here, id, .. } = pair(30, 0).await;
    let (up, mut down) = connect(b.device.road(a.device.id()).expect("paired"), "observer");
    up.send(Up::Watch { since: None }).expect("watch");
    while !matches!(down.recv().await.expect("snapshot"), Down::Rows { anew: true, .. }) {}
    here.say(id, "say another").expect("press");
    loop {
        let Down::Rows { rows, .. } = down.recv().await.expect("live changes") else { continue };
        let mut own = rows.iter().filter_map(|row| match row {
            nova_model::Row::Thing(t) if t.id == id => Some(t),
            _ => None,
        });
        let Some(row) = own.next() else { continue };
        assert_eq!(own.count(), 0, "an intermediate row crossed the line");
        assert!(matches!(row.mark, Mark::Working { .. }) && row.spoke.is_some());
        break;
    }
    a.end().await;
    b.end().await;
}
