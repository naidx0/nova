//! What one step of a helper costs a window that knows many sessions, and how many rows are gone through for it:
//! `cargo run --release -p nova-desk --example many`. Nine of ten sessions are settled, forty helpers are at work, thirty lines
//! stand at the left and ten tabs are open. Rows are the same everywhere; the time is the usual one, because a busy computer
//! makes some steps ten times as long.
#![allow(clippy::unwrap_used)]

use std::{hint::black_box, time::Instant};

use nova_desk::{Desk, View};
use nova_model::*;
use uuid::Uuid;

const ROAD: &str = "here";
const T: Ms = 1_790_000_000_000;
const HELPERS: usize = 40;
const STEPS: u64 = 200;

fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}

fn thing(at: usize, rev: Rev, step: u64) -> Row {
    let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: Some("opus".into()), effort: None }) };
    let (space, own) = (WorkspaceId(id(2_000_000 + at as u128 % 50)), ThingId(id(1_000_000 + at as u128)));
    let it = Thing::new(own, space, kind, format!("Make the upload page work on phone {at}"), T - at as i64 * 60_000);
    // The first one has all the helpers.
    let helps = (1..=HELPERS).contains(&at);
    Row::Thing(Thing {
        rev,
        line: format!("Changed the upload page, step {step}"),
        mark: if at <= HELPERS { Mark::Working { work: Work::Write } } else { Mark::Seen },
        from: helps.then(|| ThingId(id(1_000_000))),
        settled: at > HELPERS && at % 10 != 0,
        touched: T - at as i64 * 60_000 + step as i64 * 1_000,
        ..it
    })
}

fn main() {
    println!("sessions  rows gone through     time of it");
    for sessions in [10, 1_000, 10_000] {
        let mut desk = Desk::open([], T, [7; 16]);
        let host = Host {
            id: HostId(id(1)),
            name: "PC".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        desk.link(ROAD);
        desk.hear(ROAD, Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) });
        let spaces = (0..50).map(|at| {
            let (name, folder) = (format!("Project {at}"), Some(format!("/work/project-{at}")));
            let id = WorkspaceId(id(2_000_000 + at));
            Row::Workspace(Workspace { id, rev: 1, name, folder, closed: false, made: T, skills_off: vec![] })
        });
        let all = spaces.chain((0..=HELPERS + sessions).map(|at| thing(at, 1, 0))).collect();
        desk.hear(ROAD, Down::Rows { rev: 1, rows: all, anew: true });
        desk.take();
        let first: Vec<ThingId> =
            (0..10).map(|at| ThingId(id(1_000_000 + if at == 0 { 0 } else { (at + 4) * 10 }))).collect();
        for it in &first {
            desk.go(View::Thing(*it));
        }
        desk.take();
        assert_eq!(desk.tabs().len(), 10);
        let lines: Vec<ThingId> =
            (0..=HELPERS + sessions).step_by(10).take(30).map(|at| ThingId(id(1_000_000 + at as u128))).collect();
        let (mut times, from) = (vec![], desk.rows_seen());
        for step in 1..=STEPS {
            let row = thing(1 + step as usize % HELPERS, 1 + step, step);
            let began = Instant::now();
            desk.time(T + step as i64 * 250);
            desk.hear(ROAD, Down::Rows { rev: 1 + step, rows: vec![row], anew: false });
            black_box(desk.take());
            lines.iter().for_each(|it| _ = black_box(desk.entry(*it)));
            first.iter().for_each(|it| _ = black_box((desk.look(View::Thing(*it)), desk.project_at(*it))));
            black_box((desk.who_asks(first[0]), desk.pages_at_work().count()));
            times.push(began.elapsed().as_secs_f64() * 1e6);
        }
        times.sort_by(f64::total_cmp);
        println!("{sessions:8}  {:17}     {:.0} µs", (desk.rows_seen() - from) / STEPS, times[times.len() / 2]);
    }
}
