//! What a phone asks for and what goes over its line: the desk as its worker drives it, a real engine, and a line on which
//! nothing is free.
use super::list::{Shape, fill, fill_with};
use super::*;
use crate::net::{Count, Day, Router};
use nova_desk::View;
use nova_model::{Down, Mark, Up};
use nova_store::{Keep, Store};
use std::collections::BTreeMap;
use tokio::time::Instant;

pub struct Phone {
    pub desk: Desk,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
    pub kept: BTreeMap<String, Vec<u8>>,
    /// What it asked for, and what came, by its kind: how often, and how many bytes.
    pub asked: BTreeMap<String, usize>,
    pub came: BTreeMap<String, (usize, usize)>,
}

/// The kind of a message, and of a question which one.
fn kind(it: &impl serde::Serialize) -> (String, usize) {
    let bytes = serde_json::to_vec(it).expect("json");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    let (name, inner) = value.as_object().and_then(|it| it.iter().next()).map_or_else(
        || (value.as_str().unwrap_or("?").to_owned(), None),
        |(name, inner)| (name.clone(), inner.get("get").or(inner.get("got").and_then(|it| it.get("Ok")))),
    );
    let inner = inner.and_then(|it| it.as_object().and_then(|it| it.keys().next().cloned()));
    (inner.map_or(name.clone(), |inner| format!("{name} {inner}")), bytes.len())
}

impl Phone {
    pub fn new(road: impl nova_link::Road, kept: BTreeMap<String, Vec<u8>>) -> Self {
        let (up, down) = connect(road, "phone");
        let mut desk = Desk::open(kept.clone(), 1_750_000_000_000, 25_u128.to_le_bytes());
        desk.called("phone");
        desk.finishes_no_words();
        desk.asks_for_less();
        desk.link("web");
        desk.focus(true);
        up.send(Up::Prints(false)).expect("line");
        let mut it = Self { desk, up, down, kept, asked: BTreeMap::new(), came: BTreeMap::new() };
        it.flush();
        it
    }

    pub fn flush(&mut self) {
        for out in self.desk.take() {
            match out {
                Out::Keep { name, bytes: Some(bytes), .. } => _ = self.kept.insert(name, bytes),
                Out::Keep { name, bytes: None, .. } => _ = self.kept.remove(&name),
                Out::Say { up, .. } => {
                    *self.asked.entry(kind(&up).0).or_default() += 1;
                    self.up.send(up).expect("line");
                }
                Out::Show(_) => {}
            }
        }
    }

    pub async fn until(&mut self, ready: impl Fn(&Desk) -> bool) -> Duration {
        let begun = Instant::now();
        self.flush();
        timeout(Duration::from_secs(600), async {
            while !ready(&self.desk) {
                let down = self.down.recv().await.expect("line");
                let (name, bytes) = kind(&down);
                let sum = self.came.entry(name).or_default();
                *sum = (sum.0 + 1, sum.1 + bytes);
                self.desk.hear("web", down);
                self.flush();
            }
        })
        .await
        .expect("it comes");
        begun.elapsed()
    }

    /// Hears for so long what still comes.
    pub async fn rests(&mut self, long: Duration) {
        let end = Instant::now() + long;
        while let Ok(down) = tokio::time::timeout_at(end, self.down.recv()).await {
            let down = down.expect("line");
            let (name, bytes) = kind(&down);
            let sum = self.came.entry(name).or_default();
            *sum = (sum.0 + 1, sum.1 + bytes);
            self.desk.hear("web", down);
            self.flush();
        }
    }
}

fn line(delay: u64, rate: u64) -> Net {
    let net = Net::new(91, Day { delay, rate, router: [Router::Open; 2], ..clear() });
    net.fixed(delay);
    net
}

struct Since(Count, Instant);

impl Since {
    fn now(net: &Net) -> Self {
        Self(net.count(), Instant::now())
    }

    fn says(&self, net: &Net, what: &str, sees: Duration, phone: &mut Phone) {
        let bytes = net.count().bytes - self.0.bytes;
        let (asked, came) = (std::mem::take(&mut phone.asked), std::mem::take(&mut phone.came));
        println!(
            "| {what} | seen {:.2} s | {} KB on the line | asked {asked:?} | came {came:?}",
            sees.as_secs_f64(),
            bytes / 1000
        );
    }
}

#[tokio::test(start_paused = true)]
#[ignore = "a measurement"]
async fn what_a_phone_costs() {
    for (delay, rate) in [(30, 1_000_000), (100, 1_000_000), (30, 20_000_000), (100, 20_000_000)] {
        println!("\n## {} ms there and back, {} Mbit", delay * 2, rate / 1_000_000);
        for (name, shape) in [
            ("short turns", Shape { sessions: 300, turns: 100, steps: 8 }),
            ("one turn of 1,400 steps", Shape { sessions: 300, turns: 1, steps: 1_400 }),
        ] {
            println!("### {name}");
            let net = line(delay, rate);
            let own = device(&net, 0).await;
            let dir = tempfile::tempdir().expect("folder");
            let all = fill_with(dir.path(), shape);
            let door = Box::new(own.door());
            let host = Host::in_folder(own, "host", dir, door);
            let client = device(&net, 1).await;
            let road = host.pair(&client).await;
            let long = *all.last().expect("one");
            let idle = Duration::from_secs(60);

            let since = Since::now(&net);
            let mut p = Phone::new(road.clone(), BTreeMap::new());
            let sees = p.until(|d| d.thing(long).is_some()).await;
            p.rests(idle).await;
            since.says(&net, "a new phone", sees, &mut p);

            let since = Since::now(&net);
            p.desk.go(View::Thing(long));
            let sees = p.until(|d| d.rows(long) > 0 && d.around(long).loaded).await;
            let mut asks = p.asked.values().sum::<usize>();
            let begun = Instant::now();
            let mut last = begun;
            for _ in 0..600 {
                p.rests(Duration::from_millis(100)).await;
                let now = p.asked.values().sum::<usize>();
                if now != asks {
                    (asks, last) = (now, Instant::now());
                }
            }
            since.says(&net, "a talk opens", sees, &mut p);
            println!("  the last question {:.2} s after that", (last - begun).as_secs_f64());

            let since = Since::now(&net);
            p.desk.typed(long, "type 64");
            p.desk.send(long, None);
            let sees = p.until(|d| d.thing(long).is_some_and(|t| matches!(t.mark, Mark::Working { .. }))).await;
            p.rests(idle).await;
            since.says(&net, "an answer of 64 pieces", sees, &mut p);

            let since = Since::now(&net);
            net.cut();
            p.rests(Duration::from_secs(5)).await;
            net.restore();
            p.rests(idle).await;
            since.says(&net, "5 s without a line", Duration::ZERO, &mut p);

            let kept = p.kept.clone();
            println!(
                "  kept on the phone: {:?}",
                kept.iter().map(|(n, b)| (&**n, b.len())).filter(|it| it.1 > 2_000).collect::<Vec<_>>()
            );
            drop(p);
            sleep(Duration::from_secs(20)).await;
            let since = Since::now(&net);
            let mut p = Phone::new(road, kept);
            let sees = p.until(|d| d.around(long).loaded).await;
            p.rests(idle).await;
            since.says(&net, "the phone opens Nova again", sees, &mut p);
            drop(p);
            host.end().await;
            client.close().await;
        }
    }
}

/// One turn of 1,400 steps was 14 more questions, each after the answer before it, and a megabyte: most of it what commands
/// said, which only a press shows.
#[tokio::test(start_paused = true)]
async fn a_long_turn_opens_with_few_questions_and_without_what_nobody_opened() {
    let net = line(30, 1_000_000);
    let own = device(&net, 0).await;
    let dir = tempfile::tempdir().expect("folder");
    let all = fill_with(dir.path(), Shape { sessions: 1, turns: 1, steps: 1_400 });
    let door = Box::new(own.door());
    let host = Host::in_folder(own, "host", dir, door);
    let client = device(&net, 1).await;
    let mut p = Phone::new(host.pair(&client).await, BTreeMap::new());
    let long = *all.last().expect("one");
    p.until(|d| d.thing(long).is_some()).await;
    p.desk.go(View::Thing(long));
    p.rests(Duration::from_secs(60)).await;
    let (asked, (_, bytes)) = (p.asked["get older"], p.came["got older"]);
    // Two of them ask whether the list and the talk are there.
    assert!(asked <= 9 && bytes < 450_000, "{asked} questions, and {bytes} bytes in answer");
    drop(p);
    host.end().await;
    client.close().await;
}

/// So many bytes a line carries in an hour in which so many sessions work, each with a step every so many ms.
async fn busy(sessions: usize, every: u64, hours: i64) -> f64 {
    const LONG: u64 = 300;
    let net = line(30, 100_000_000);
    let own = device(&net, 0).await;
    let dir = tempfile::tempdir().expect("folder");
    let all = fill(dir.path(), sessions);
    let mut store = Store::open(&dir.path().join("nova.db")).expect("store");
    // The hours in which each of them worked before go along with its row.
    let old = store.write(Keep::Soon, |w| {
        for id in &all {
            let mut it = w.thing(*id)?.expect("there");
            it.times.hours = (1..=hours).rev().map(|h| (w.now / 3_600_000 - h, 1_234_567 + h)).collect();
            w.put_thing(it)?;
        }
        Ok(())
    });
    old.expect("history");
    drop(store);
    // What the engine writes down goes by the clock of the computer. Here that goes with Tokio's.
    let clock = tokio::spawn(async {
        let (from, real) = (Instant::now(), std::time::Instant::now());
        loop {
            let ahead = from.elapsed().as_millis() as i64 - real.elapsed().as_millis() as i64;
            nova_store::AHEAD.store(ahead, std::sync::atomic::Ordering::Relaxed);
            sleep(Duration::from_millis(250)).await;
        }
    });
    let door = Box::new(own.door());
    let host = Host::in_folder(own, "host", dir, door);
    let client = device(&net, 1).await;
    let mut near = Phone::new(nova_link::Local::of(host.dir.path()).expect("local"), BTreeMap::new());
    near.until(|d| d.thing(all[0]).is_some()).await;
    let mut far = Phone::new(host.pair(&client).await, BTreeMap::new());
    far.until(|d| all.iter().all(|id| d.thing(*id).is_some())).await;
    far.rests(Duration::from_secs(10)).await;
    for (n, id) in all.iter().enumerate() {
        let mut script = format!("sleep {}", 1_000 + n as u64 * every / sessions as u64);
        for k in 0..(LONG + 20) * 1_000 / every {
            let what = format!("cargo test -p crate-{k} -- part {n} and {}", n * 1_000 + k as usize);
            script += &format!("\nrun {what}\nsleep {}\nran {what} => ok\nsleep {}", every / 2, every / 2);
        }
        near.desk.typed(*id, &script);
        near.desk.send(*id, None);
    }
    let near = tokio::spawn(async move {
        near.rests(Duration::from_secs(LONG + 20)).await;
        near
    });
    far.rests(Duration::from_secs(10)).await;
    far.came.clear();
    let since = net.count();
    far.rests(Duration::from_secs(LONG)).await;
    let bytes = net.count().bytes - since.bytes;
    let sum = bytes as f64 * 3_600. / LONG as f64;
    // A break in the middle of the work, and one more window: all of them have the same rows.
    let mut late = Phone::new(client.road(host.device.id()).expect("paired"), BTreeMap::new());
    net.cut();
    far.rests(Duration::from_secs(3)).await;
    net.restore();
    let mut near = near.await.expect("a window");
    for it in [&mut far, &mut late, &mut near] {
        it.until(|d| all.iter().all(|id| d.thing(*id).is_some_and(|it| !it.busy()))).await;
        it.rests(Duration::from_secs(5)).await;
    }
    for id in &all {
        let of = |it: &Phone| it.desk.thing(*id).cloned().expect("there");
        assert_eq!((of(&far), of(&late)), (of(&near), of(&near)));
    }
    println!(
        "| {sessions} sessions, a step in {every} ms, {hours} hours before | {:.1} MB an hour | {:?}",
        sum / 1e6,
        far.came
    );
    clock.abort();
    nova_store::AHEAD.store(0, std::sync::atomic::Ordering::Relaxed);
    drop((far, late, near));
    host.end().await;
    client.close().await;
    sum
}

/// While a session works most of its row is the same with every step: it was 1,300 bytes each time.
#[tokio::test(start_paused = true)]
async fn of_a_row_that_changes_all_the_time_only_the_change_goes_to_another_computer() {
    let sum = busy(5, 5_000, 40).await / 1e6;
    assert!(sum < 5., "{sum:.1} MB an hour for five sessions");
}

#[tokio::test(start_paused = true)]
#[ignore = "a measurement"]
async fn what_busy_sessions_cost() {
    for (every, hours) in [(15_000, 3), (15_000, 40), (5_000, 3), (5_000, 40)] {
        busy(20, every, hours).await;
    }
}
