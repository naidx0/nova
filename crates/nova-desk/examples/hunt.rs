//! What the list, Find and the other places cost a window that knows many sessions, by size and by how the sessions stand:
//! `cargo run --release -p nova-desk --example hunt -- [kept|settled|helpers] ...`. Pretend data only.
//! `kept`: nobody settled anything. `settled`: nine of ten are. `helpers`: nine of ten are helpers that Nova's agents started, whose
//! own session is settled (a helper's row is not settled with it).
#![allow(clippy::unwrap_used)]

use std::{hint::black_box, time::Instant};

use nova_desk::{Desk, View};
use nova_model::{health::Spending, *};
use uuid::Uuid;

const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;
const HELPERS: usize = 40;

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}

fn tid(at: usize) -> ThingId {
    ThingId(id(1_000_000 + at as u128))
}

fn thing(how: &str, at: usize, rev: Rev, step: u64) -> Thing {
    let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: Some("opus".into()), effort: None }) };
    let space = WorkspaceId(id(2_000_000 + at as u128 % 50));
    let it = Thing::new(tid(at), space, kind, format!("Make the upload page work on phone {at}"), T - at as i64 * 60_000);
    let helps = (1..=HELPERS).contains(&at);
    let old = at > HELPERS;
    let (from, settled) = match how {
        _ if !old => (helps.then(|| tid(0)), false),
        "settled" => (None, at % 10 != 0),
        "helpers" => (if at % 10 != 0 { Some(tid(at / 10 * 10)).filter(|_| at / 10 * 10 > HELPERS) } else { None }, at % 10 == 0),
        _ => (None, false),
    };
    Thing {
        rev,
        line: format!("Changed the upload page, step {step}"),
        mark: if at <= HELPERS { Mark::Working { work: Work::Write } } else { Mark::Seen },
        from,
        settled,
        touched: T - at as i64 * 60_000 + step as i64 * 1_000,
        ..it
    }
}

fn mid(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:9.1} ({:.1} to {:.1})", all[all.len() / 2], all[0], all[all.len() - 1])
}

fn took<T>(does: impl FnOnce() -> T) -> f64 {
    let began = Instant::now();
    black_box(does());
    began.elapsed().as_secs_f64() * 1e6
}

fn many(n: usize, mut does: impl FnMut(usize) -> f64) -> String {
    mid((0..n).map(&mut does).collect())
}

fn fill(how: &str, sessions: usize, decisions: usize) -> Desk {
    let mut desk = Desk::open([], T, [7; 16]);
    let host = Host { id: HostId(id(1)), name: "PC".into(), system: "macos".into(), laptop: false, made: None, version: "1".into() };
    desk.link(ROAD);
    desk.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
    let spaces = (0..50).map(|at| {
        let (name, folder) = (format!("Project {at}"), Some(format!("/work/project-{at}")));
        Row::Workspace(Workspace { id: WorkspaceId(id(2_000_000 + at)), rev: 1, name, folder, closed: false, made: T, skills_off: vec![] })
    });
    let done = (0..decisions).map(|n| {
        let mut it = Decision::new(DecisionId(id(9_000_000 + n as u128)), "github", "May it merge this?", "It is green", T - n as i64 * 60_000);
        it.state = Decided::Chosen { choice: 0, at: T - n as i64 * 60_000 };
        Row::Decision(it)
    });
    let rows = spaces.chain((0..=HELPERS + sessions).map(|at| Row::Thing(thing(how, at, 1, 0)))).chain(done).collect();
    desk.hear(ROAD, Down::Rows { rev: 1, rows, anew: true });
    desk.take();
    for at in 0..10 {
        desk.go(View::Thing(tid(if at == 0 { 0 } else { (at + 4) * 10 })));
    }
    desk.take();
    desk
}

fn row(it: Thing, rev: u64) -> Down {
    Down::Rows { rev, rows: vec![Row::Thing(it)], anew: false }
}

fn main() {
    let hows: Vec<String> = std::env::args().skip(1).collect();
    let hows = if hows.is_empty() { vec!["settled".into(), "kept".into(), "helpers".into()] } else { hows };
    for how in &hows {
        for sessions in [100, 2_000, 20_000] {
            let mut desk = fill(how, sessions, 0);
            let mut rev = 1;
            println!("\n{how} {sessions}, in µs: middle (least to most)");
            let step = |desk: &mut Desk, rev: &mut u64| {
                *rev += 1;
                let it = thing(how, 1 + *rev as usize % HELPERS, *rev, *rev);
                desk.time(T + *rev as i64 * 250);
                desk.hear(ROAD, row(it, *rev));
            };
            let from = desk.rows_seen();
            println!("  take, nothing new            {}", many(50, |_| took(|| desk.take())));
            println!("  one step of a helper + take  {}", many(50, |_| took(|| { step(&mut desk, &mut rev); desk.take() })));
            println!("    rows gone through for each {}", (desk.rows_seen() - from) / 50);
            println!("  40 steps in one batch + take {}", many(20, |_| took(|| { (0..40).for_each(|_| step(&mut desk, &mut rev)); desk.take() })));
            println!("  line only, no touched        {}", many(50, |n| took(|| {
                rev += 1;
                let mut it = desk.thing(tid(1)).unwrap().clone();
                (it.rev, it.line) = (rev, format!("Line {n}"));
                desk.hear(ROAD, row(it, rev));
                desk.take()
            })));
            println!("  a new helper inside begins   {}", many(20, |n| {
                rev += 1;
                let it = Thing { inside: true, touched: T + rev as i64, made: T + n as i64, id: tid(5_000_000 + n), from: Some(tid(0)), ..thing(how, 1, rev, 0) };
                took(|| { desk.hear(ROAD, row(it, rev)); desk.take() })
            }));
            println!("  a step of that helper inside {}", many(50, |n| {
                rev += 1;
                let work = if n % 2 == 0 { Work::Run } else { Work::Write };
                let it = Thing { inside: true, mark: Mark::Working { work }, touched: T + rev as i64, made: T, id: tid(5_000_000), from: Some(tid(0)), ..thing(how, 1, rev, n as u64) };
                took(|| { desk.hear(ROAD, row(it, rev)); desk.take() })
            }));
            println!("  it ends, and is settled      {}", many(20, |n| {
                rev += 1;
                let mut it = desk.thing(tid(5_000_000 + n)).unwrap().clone();
                (it.rev, it.mark, it.settled) = (rev, Mark::Seen, true);
                took(|| { desk.hear(ROAD, row(it, rev)); desk.take() })
            }));
            println!("  40 lines of the list drawn   {}", many(20, |_| took(|| desk.left().iter().take(40).filter_map(|it| match it {
                nova_desk::Left::One(id) | nova_desk::Left::In(id) => desk.entry(*id).map(|it| it.line.len()), _ => None }).sum::<usize>())));
            println!("  tabs()                       {}", many(20, |_| took(|| desk.tabs().len())));
            println!("  go to another tab + take     {}", many(20, |n| took(|| { desk.go(View::Thing(tid((n % 5 + 5) * 10))); desk.take() })));
            println!("  typed one letter + take      {}", many(20, |n| took(|| { desk.typed(tid(50), &"a word ".repeat(n + 1)); desk.take() })));
            println!("  put_by()                     {}", many(20, |_| took(|| desk.put_by().len())));
            println!("  many_put_by()                {}", many(20, |_| took(|| desk.many_put_by())));
            println!("  all_agents()                 {}", many(20, |_| took(|| desk.all_agents().len())));
            println!("  all_at_work()                {}", many(20, |_| took(|| desk.all_at_work().len())));
            println!("  done_lately()                {}", many(20, |_| took(|| desk.done_lately().len())));
            println!("  tells()                      {}", many(20, |_| took(|| desk.tells().len())));
            println!("  helpers page of 40           {}", many(20, |_| took(|| desk.helpers_of(tid(0)).len())));
            println!("  offers for @up               {}", many(10, |_| took(|| desk.offers(tid(50), "see @up"))));
            println!("  talks_named (new tab)        {}", many(10, |_| took(|| desk.talks_named("uplo").len())));
            println!("  file_called, one .rs file    {}", many(20, |_| took(|| desk.file_called("src/pages/upload.rs").len())));
            println!("  file_called, one drawing     {}", many(20, |_| took(|| desk.file_called("docs/plan.stx").len())));
            println!("  own_groups()                 {}", many(20, |_| took(|| desk.own_groups().len())));
            println!("  kept_bundles()               {}", many(20, |_| took(|| desk.kept_bundles().len())));
            println!("  settle one + take            {}", many(20, |n| took(|| { desk.settle(tid(150 + n * 10), true); desk.take() })));
            println!("  Find: a letter               {}", many(10, |n| took(|| { desk.find(&"upload page"[..n + 1]); desk.take() })));
            desk.find("page");
            desk.take();
            println!("  Find open, a helper's step   {}", many(20, |_| took(|| { step(&mut desk, &mut rev); desk.take() })));
            desk.find("");
            desk.take();
            println!("  the list as bytes (keep)     {}", many(5, |_| took(|| desk.lists().map(|it| it.1.len()).sum::<usize>())));
            let kept: Vec<_> = desk.lists().collect();
            println!("    {} KB", kept.iter().map(|it| it.1.len()).sum::<usize>() / 1024);
            println!("  open from that + take        {}", many(5, |_| { let kept = kept.clone(); took(|| { let mut d = Desk::open(kept, T + 1, [9; 16]); d.take().len() }) }));
        }
    }
    {
        let desk = fill("kept", 2_000, 0);
        let seen: Vec<_> = ["see @", "see @up", "see @phone 19", "see @7", "see @upload page 1"].iter().map(|it| desk.offers(tid(0), it).map(|it| it.1.into_iter().map(|it| (it.group, it.name, it.writes)).collect::<Vec<_>>())).collect();
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        format!("{seen:?} {:?}", desk.all_at_work()).hash(&mut h);
        println!("\nWhat is offered and who works, as one number: {:x}, {} offers", h.finish(), seen.iter().flatten().flatten().count());
    }
    println!("\nMany working at once, all_at_work() in µs");
    for n in [40, 200, 1_000] {
        let mut desk = fill("settled", 100, 0);
        let rows = (0..n).map(|at| Row::Thing(Thing { id: tid(8_000_000 + at), ..thing("kept", 1, 5, 5) })).collect();
        desk.hear(ROAD, Down::Rows { rev: 5, rows, anew: false });
        desk.take();
        println!("  {n:5} {}", many(5, |_| took(|| desk.all_at_work().len())));
        println!("  step  {}", many(20, |k| took(|| { let it = thing("kept", 1 + k, 100 + k as u64, 100 + k as u64); desk.hear(ROAD, row(it, 100 + k as u64)); desk.take() })));
        println!("  entry of who has them {}", many(20, |_| took(|| desk.entry(tid(0)).map(|it| it.line))));
    }
    println!("\nDecisions that were made long ago: a helper's step + take, in µs; done_lately()");
    for n in [0, 2_000, 20_000] {
        let mut desk = fill("settled", 100, n);
        println!("  {n:5} {}", many(20, |k| took(|| { let it = thing("kept", 1 + k, 100 + k as u64, 100 + k as u64); desk.hear(ROAD, row(it, 100 + k as u64)); desk.take() })));
        println!("        {}", many(20, |_| took(|| desk.done_lately().len())));
    }
    println!("\nUsage: usage_history() of 90 days in µs, with 400 models known");
    for n in [300, 5_000, 30_000] {
        let mut desk = fill("settled", 100, 0);
        let model = |n: usize| format!("vendor-{}/model-{}-{}", n % 20, n % 7, n / 7);
        let models = (0..400).map(|n| ModelInfo { id: model(n), label: format!("Router / Vendor {}: Model {} {}", n % 20, n % 7, n / 7), efforts: vec![], usual: None, is: None }).collect();
        let agent: AgentInfo = serde_json::from_value(serde_json::json!({
            "name": "opencode", "label": "OpenCode", "version": null, "signed_in": true, "models": Vec::<u8>::new(), "can": Can::default() })).unwrap();
        let agent = AgentInfo { models, ..agent };
        desk.ask_spent();
        let mut answered = 0;
        for out in desk.take() {
            let nova_desk::Out::Say { up: Up::Get { id, get }, .. } = out else { continue };
            let got = match get {
                Get::Agents => Got::Agents(vec![agent.clone()]),
                Get::Spent { .. } => Got::Spent((0..n).map(|k| Spending { agent: "opencode".into(), model: model(k % 30), at: T - k as i64 * 260_000, tokens: 1_000, ..Spending::default() }).collect()),
                _ => continue,
            };
            answered += 1;
            desk.hear(ROAD, Down::Got { id, got: Ok(got) });
        }
        desk.take();
        let starts: Vec<Ms> = (0..90).rev().map(|d| T - d * 24 * 3_600_000).collect();
        println!("  {n:5} {} ({answered} answers, {} makers)", many(10, |_| took(|| desk.usage_history(&starts).len())), desk.usage_history(&starts).len());
    }
}
