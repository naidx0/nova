//! The first list of a new device, which can hold thousands of sessions, and what is asked for while it comes.
use super::*;
use crate::company::{Host, Memory};
use crate::net::{Day, Router};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{collections::HashSet, path::Path};

/// What a window asks behind something to know that all of it is there.
const NOTHING: Get = Get::Older { thing: ThingId(uuid::Uuid::nil()), before: 0, count: 0, light: false };

/// A phone on a weak line: 60 ms there and back, 1 Mbit.
fn weak(seed: u64) -> Net {
    let net = Net::new(seed, Day { delay: 30, rate: 1_000_000, router: [Router::Open; 2], ..clear() });
    net.fixed(30);
    net
}

/// So many sessions as they are after weeks, each with a `rev` of its own. The last one holds a talk.
pub fn fill(folder: &Path, sessions: usize) -> Vec<ThingId> {
    let mut store = Store::open(&folder.join("nova.db")).expect("store");
    let space = WorkspaceId::new();
    store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(space, "Work".into(), None, 1))).expect("a project");
    let all: Vec<_> = (0..sessions).map(|_| ThingId::new()).collect();
    for (n, id) in all.iter().enumerate() {
        let pick = Pick { agent: "pretend".into(), model: None, effort: None };
        let mut it = Thing::new(*id, space, Kind::Thread { pick: Some(pick) }, format!("Session {n}"), 1 + n as Ms);
        (it.line, it.mark) = (format!("What session {n} said last. ").repeat(12), Mark::Seen);
        store.write(Keep::Soon, |w| w.put_thing(it)).expect("a session");
    }
    let last = *all.last().expect("one");
    let words = |n| Body::Words { text: format!("Answer {n}"), done: true };
    store
        .write(Keep::Soon, |w| (0..40).try_for_each(|n| w.add(last, ItemId::new(), None, words(n)).map(|_| ())))
        .expect("a talk");
    all
}

async fn filled(net: &Net, sessions: usize) -> (Host, Vec<ThingId>) {
    let dir = tempfile::tempdir().expect("host folder");
    let all = fill(dir.path(), sessions);
    let device = device(net, 0).await;
    let door = Box::new(device.door());
    (Host::in_folder(device, "host", dir, door), all)
}

#[tokio::test(start_paused = true)]
async fn what_a_person_asks_for_does_not_wait_behind_the_first_list() {
    let net = weak(91);
    let (host, all) = filled(&net, 2_000).await;
    let client = device(&net, 1).await;
    let (up, mut down) = connect(host.pair(&client).await, "score");
    let say = |it| up.send(it).expect("line");
    say(Up::Watch { since: None });
    say(Up::Get { id: 1, get: NOTHING });
    let newest = *all.last().expect("one");
    // How many rows were there when it came: the reply, all of the talk, and the words behind the talk.
    let (mut reply, mut talk, mut behind, mut refused) = (None, None, None, None);
    let mut rows = HashSet::new();
    let mut asked = false;
    timeout(Duration::from_secs(120), async {
        loop {
            match down.recv().await.expect("line") {
                Down::Rows { rows: some, .. } => {
                    rows.extend(some.iter().filter_map(Row::id));
                    if !std::mem::replace(&mut asked, true) {
                        say(Up::Get { id: 2, get: Get::Older { thing: newest, before: 30, count: 5, light: false } });
                        say(Up::Open { thing: newest, since: None, last: 100 });
                        say(Up::Get { id: 3, get: NOTHING });
                        let act = Act::Rename { id: ThingId::new(), name: "Not there".into() };
                        say(Up::Do(Do { id: ActId::new(), act }));
                    }
                }
                Down::Got { id: 1, .. } => break,
                Down::Got { id: 2, got } => {
                    assert!(matches!(got, Ok(Got::Older { items, .. }) if items.len() == 5));
                    reply = Some(rows.len());
                }
                Down::Got { id: 3, .. } => behind = Some(rows.len()),
                Down::Items { rev, items, .. } => {
                    assert!(rev > 0 && items.len() == 40);
                    assert!(behind.is_none(), "said to be there before it was");
                    talk = Some(rows.len());
                }
                Down::Done { outcome, .. } => {
                    assert!(matches!(outcome, Outcome::No(_)));
                    refused = Some(rows.len());
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the list comes");
    assert!(all.iter().all(|it| rows.contains(&it.0)), "the list was said to be there before it was");
    for (what, had) in [("a reply", reply), ("the talk", talk), ("what is behind the talk", behind), ("a no", refused)]
    {
        let had = had.unwrap_or(rows.len());
        assert!(had <= 600, "{what} came behind {had} of {} rows", rows.len());
    }
    drop((up, down));
    host.end().await;
    client.close().await;
}

/// Whoever changes sessions meanwhile, at the computer itself.
struct Other {
    up: mpsc::UnboundedSender<Up>,
    left: Arc<std::sync::atomic::AtomicUsize>,
    reads: JoinHandle<()>,
}

impl Other {
    fn new(folder: &Path) -> Self {
        let (up, mut down) = connect(nova_link::Local::of(folder).expect("local"), "other");
        let left = Arc::<std::sync::atomic::AtomicUsize>::default();
        let open = left.clone();
        let reads = tokio::spawn(async move {
            while let Some(it) = down.recv().await {
                if matches!(it, Down::Done { .. }) {
                    open.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
        Self { up, left, reads }
    }

    fn act(&self, act: Act) {
        self.left.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.up.send(Up::Do(Do { id: ActId::new(), act })).expect("local");
    }

    async fn done(&self) {
        let done = async {
            while self.left.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(60), done).await.expect("every act has its answer");
    }
}

/// All that a list says of its sessions.
fn listed(w: &Window) -> std::collections::BTreeMap<ThingId, Thing> {
    w.desk.things().map(|it| (it.id, it.clone())).collect()
}

/// Lets the window go on for this long.
async fn runs(w: &mut Window, millis: u64) {
    let steps = async {
        loop {
            w.flush().expect("words go out");
            w.step().await.expect("a message");
        }
    };
    let _ = timeout(Duration::from_millis(millis), steps).await;
}

async fn storm(seed: u64) {
    let mut dice = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut roll = move |below: u64| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice >> 20) % below
    };
    let net = weak(seed);
    let keys = Memory::new();
    let bind = || async {
        let who = Identity::open(keys.clone()).expect("device");
        let builder = net.builder(0, who.id());
        who.bind(builder, RelayMode::Disabled).await.expect("private line")
    };
    let dir = tempfile::tempdir().expect("host folder");
    let mut all = fill(dir.path(), 900);
    let device = bind().await;
    let (host_id, door) = (device.id(), Box::new(device.door()));
    let mut host = Host::in_folder(device, "host", dir, door);
    let client = super::device(&net, 1).await;
    let mut far = Window::new(host.pair(&client).await, Saved::new(), 7);
    let other = Other::new(host.dir.path());
    let space = Store::open(&host.dir.path().join("nova.db"))
        .and_then(|it| it.rows(0))
        .expect("rows")
        .iter()
        .find_map(|it| if let Row::Workspace(it) = it { Some(it.id) } else { None })
        .expect("a project");
    // All of the first list takes five seconds here without a break.
    runs(&mut far, 200 + roll(3_000)).await;
    let mut opened = HashSet::new();
    let mut story = vec![];
    for n in 0..14 {
        for _ in 0..1 + roll(4) {
            let at = roll(all.len() as u64) as usize;
            let id = all[at];
            match roll(6) {
                0 => {
                    other.act(Act::Delete { id });
                    all.swap_remove(at);
                }
                1 => other.act(Act::Pin { id, pinned: roll(2) == 0 }),
                2 => other.act(Act::Settle { id, settled: roll(2) == 0, at: None }),
                3 => {
                    let id = ThingId::new();
                    let pick = Pick { agent: "pretend".into(), model: None, effort: None };
                    let kind = Kind::Thread { pick: Some(pick) };
                    other.act(Act::Make { id, workspace: space, kind, name: Some(format!("New {n}")) });
                    all.push(id);
                }
                _ => other.act(Act::Rename { id, name: format!("Named {n}") }),
            }
        }
        let what = roll(6);
        story.push(what);
        match what {
            0 | 1 => {
                net.cut();
                // Also one that is over before anybody noticed.
                runs(&mut far, 200 + roll(20_000)).await;
                net.restore();
            }
            2 => {
                other.done().await;
                host.engine.abort();
                let _ = (&mut host.engine).await;
                host.device.close().await;
                let device = bind().await;
                let door = Box::new(device.door());
                host = Host::in_folder(device, "host", host.dir, door);
            }
            3 => {
                // The window closes in the middle, and goes on from what it kept.
                far.desk.leave();
                far.flush().expect("saved");
                let saved = std::mem::take(&mut far.saved);
                drop(far);
                far = Window::new(client.road(host_id).expect("paired"), saved, 8 + n);
                opened.clear();
            }
            _ => {
                let id = all[roll(all.len() as u64) as usize];
                far.desk.go(nova_desk::View::Thing(id));
                opened.insert(id);
            }
        }
        runs(&mut far, roll(1_500)).await;
    }
    other.done().await;
    let mut fresh = Window::new(nova_link::Local::of(host.dir.path()).expect("local"), Saved::new(), 99);
    fresh.until(|w| w.listed && w.here() && w.agents).await.expect("a fresh list");
    let whole = listed(&fresh);
    assert_eq!(whole.keys().filter(|it| all.contains(it)).count(), all.len(), "seed {seed}: the engine lost one");
    // Nothing changes any more, so whatever it does not have now it would never get.
    let _ = far.until(|w| w.listed && w.here() && listed(w) == whole).await;
    let mine = listed(&far);
    let names = |a: &std::collections::BTreeMap<ThingId, Thing>, b: &std::collections::BTreeMap<ThingId, Thing>| {
        a.iter().filter(|(id, it)| b.get(id) != Some(it)).map(|(_, it)| it.name.clone()).take(5).collect::<Vec<_>>()
    };
    assert!(
        mine == whole,
        "seed {seed}, story {story:?}: {} here and {} there; other or not there {:?}, other or not here {:?}",
        mine.len(),
        whole.len(),
        names(&mine, &whole),
        names(&whole, &mine)
    );
    for id in opened.into_iter().filter(|it| whole.contains_key(it)) {
        far.open(id).await.expect("the talk here");
        fresh.open(id).await.expect("the talk there");
        assert_eq!(far.view(id), fresh.view(id), "seed {seed}");
    }
    drop((far, fresh));
    other.reads.abort();
    host.end().await;
    client.close().await;
}

/// `NOVA_STORMS=200` runs more of them, from the seed `NOVA_STORM`.
#[test]
fn after_any_storm_in_the_first_list_a_window_has_what_a_fresh_one_has() {
    let of = |name: &str, usual| std::env::var(name).ok().and_then(|it| it.parse().ok()).unwrap_or(usual);
    let from: u64 = of("NOVA_STORM", 1);
    for seed in from..from + of("NOVA_STORMS", 4) {
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        runtime.enable_all().start_paused(true).build().expect("runtime").block_on(storm(seed));
    }
}

/// Whoever opens Nova on a new device looks for what they worked on last, and that stands at the end of the list.
#[tokio::test(start_paused = true)]
async fn the_newest_sessions_and_their_project_come_before_the_long_list() {
    // Of 500 the last came after 2.7 seconds on such a line.
    for sessions in [500, 2_000] {
        come_first(sessions).await;
    }
}

async fn come_first(sessions: usize) {
    let net = weak(92);
    let (host, all) = filled(&net, sessions).await;
    let client = device(&net, 1).await;
    let (up, mut down) = connect(host.pair(&client).await, "score");
    up.send(Up::Watch { since: None }).expect("line");
    up.send(Up::Get { id: 1, get: NOTHING }).expect("line");
    let mut parts = vec![];
    timeout(Duration::from_secs(120), async {
        loop {
            match down.recv().await.expect("line") {
                Down::Rows { rows, anew, .. } => {
                    assert_eq!(anew, parts.is_empty(), "only the first begins anew");
                    parts.push(rows);
                }
                Down::Got { id: 1, .. } => break,
                _ => {}
            }
        }
    })
    .await
    .expect("the list comes");
    let first: HashSet<_> = parts[0].iter().filter_map(Row::id).collect();
    assert!(all[sessions - 30..].iter().all(|it| first.contains(&it.0)), "the last thirty are not in the first part");
    assert!(parts[0].len() <= 60, "{} rows are no quick start", parts[0].len());
    assert!(parts[0].iter().any(|it| matches!(it, Row::Workspace(it) if it.name == "Work")));
    // A window keeps from each part the last `rev` in it. These are ahead of their place, so they may not count.
    assert_eq!(Half::of_rows(&parts[0]).map(|it| it.rev), Some(0));
    let rest: Vec<_> = parts[1..].iter().flatten().collect();
    assert!(rest.is_sorted_by_key(|it| it.rev()) && all.iter().all(|it| rest.iter().any(|row| row.id() == Some(it.0))));
    drop((up, down));
    host.end().await;
    client.close().await;
}

/// It has only the newest when the line breaks, and one of them is deleted before it is back.
#[tokio::test(start_paused = true)]
async fn a_newest_session_that_goes_while_the_line_is_down_does_not_stay() {
    let net = weak(93);
    let (host, all) = filled(&net, 2_000).await;
    let client = device(&net, 1).await;
    let mut far = Window::new(host.pair(&client).await, Saved::new(), 7);
    far.until(|w| w.desk.things().next().is_some()).await.expect("the first part");
    net.cut();
    let had = listed(&far);
    let id = *all[1_900..].iter().rev().find(|it| had.contains_key(it)).expect("one of the newest");
    assert!(had.len() < 300 && !far.listed);
    let other = Other::new(host.dir.path());
    other.act(Act::Delete { id });
    other.done().await;
    runs(&mut far, 40_000).await;
    net.restore();
    far.until(|w| w.listed && w.here() && w.agents).await.expect("the list");
    let now = listed(&far);
    assert!(!now.contains_key(&id), "a deleted session stays");
    assert!(all.iter().filter(|it| **it != id).all(|it| now.contains_key(it)));
    drop(far);
    other.reads.abort();
    host.end().await;
    client.close().await;
}

/// How much there is: so many sessions, and in the last one so many turns of so many steps.
pub struct Shape {
    pub sessions: usize,
    pub turns: usize,
    pub steps: usize,
}

/// As `fill`, with a talk of steps as an agent does them: commands with what they said, files that were read and changed.
pub fn fill_with(folder: &Path, Shape { sessions, turns, steps }: Shape) -> Vec<ThingId> {
    let all = fill(folder, sessions);
    let last = *all.last().expect("one");
    let mut store = Store::open(&folder.join("nova.db")).expect("store");
    for turn in 0..turns {
        store
            .write(Keep::Soon, |w| {
                let by = Who::Me;
                let text = format!("Look at part {turn}");
                let said = Said {
                    by,
                    text,
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                    chosen: vec![],
                };
                w.add(last, ItemId::new(), None, Body::Said(said))?;
                for n in 0..steps {
                    let body = if n % 10 == 9 {
                        Body::Words { text: format!("Part {n} stands, now the next one. ").repeat(4), done: true }
                    } else {
                        let line = format!("test part_{turn}_{n} ... ok, it took {} ms\n", n * 37 % 911);
                        let (tool, out) = match n % 3 {
                            0 => (Tool::Run, line.repeat(30)),
                            1 => (Tool::Read, String::new()),
                            _ => (Tool::Write, format!("-let a = {n};\n+let a = {};\n", n + 1).repeat(12)),
                        };
                        Body::Call(Call {
                            tool,
                            target: format!("src/part_{n}.rs"),
                            result: "ok".into(),
                            out,
                            state: CallState::Done,
                            took: Some(900),
                            ..Call::default()
                        })
                    };
                    w.add(last, ItemId::new(), None, body)?;
                }
                if turns > 1 {
                    w.add(
                        last,
                        ItemId::new(),
                        None,
                        Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() }),
                    )?;
                }
                Ok(())
            })
            .expect("a turn");
    }
    all
}
