//! MEASURE ONLY. The first list of a window: read from its own disk, whole from the engine at once, and in parts.
//! `cargo run --release -p nova-desk --example startup`
#![allow(clippy::unwrap_used, clippy::pedantic)]
use nova_desk::{Desk, Out};
use nova_model::*;
use std::time::Instant;
use uuid::Uuid;

const T: Ms = 1_790_000_000_000;
fn id(n: u128) -> Uuid {
    Uuid::from_u128((T as u128) << 80 | 7 << 76 | 2 << 62 | n.wrapping_mul(0x9e37_79b9_7f4a_7c15) & ((1 << 62) - 1))
}
fn rows(threads: usize) -> Vec<Row> {
    let many = (threads / 50).clamp(3, 200);
    let space = |at: usize| WorkspaceId(id(2_000_000 + at as u128));
    let spaces = (0..many).map(|at| {
        let (name, folder) = (format!("Workspace {at}"), Some(format!("/work/workspace-{at}")));
        Row::Workspace(Workspace { id: space(at), rev: 1, name, folder, closed: false, made: T, skills_off: vec![] })
    });
    let pick = Pick { agent: "claude".into(), model: Some("opus".into()), effort: Some("high".into()) };
    let things = (0..threads).map(|at| {
        Row::Thing(Thing {
            rev: at as u64 + 1,
            line: "Changed the upload page and ran its tests".into(),
            mark: Mark::Seen,
            settled: at % 10 != 0,
            ..Thing::new(
                ThingId(id(1_000_000 + at as u128)),
                space(at % many),
                Kind::Thread { pick: Some(pick.clone()) },
                format!("Make the upload page work on phone number {at}"),
                T - at as i64 * 60_000,
            )
        })
    });
    spaces.chain(things).collect()
}
fn welcome() -> Down {
    let host = Host { id: HostId(id(1)), name: "PC".into(), system: "macos".into(), laptop: false, made: None, version: "1".into() };
    Down::Welcome { protocol: PROTOCOL, host, start: StartId(id(2)), nova: ThingId(id(3)) }
}
fn ms(all: &mut Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:.2} ms ({:.2} to {:.2})", all[all.len() / 2], all[0], all[all.len() - 1])
}
fn main() {
    for n in [100usize, 2_000, 20_000] {
        let times = 7;
        let (mut whole, mut parts, mut open, mut again) = (vec![], vec![], vec![], vec![]);
        let mut size = 0;
        for _ in 0..times {
            let all = rows(n);
            let mut desk = Desk::open([], T, [7; 16]);
            desk.link("here");
            let t = Instant::now();
            desk.hear("here", welcome());
            desk.hear("here", Down::Rows { rev: 99_999, rows: all, anew: true });
            let mut outs = desk.take();
            whole.push(t.elapsed().as_secs_f64() * 1e3);
            desk.leave();
            outs.extend(desk.take());
            let kept: std::collections::BTreeMap<_, _> = outs
                .into_iter()
                .filter_map(|it| if let Out::Keep { name, bytes: Some(bytes), .. } = it { Some((name, bytes)) } else { None })
                .collect();
            size = kept.values().map(Vec::len).sum();
            drop(desk);
            let t = Instant::now();
            let mut desk = Desk::open(kept, T + 1, [9; 16]);
            desk.take();
            open.push(t.elapsed().as_secs_f64() * 1e3);
            // The engine is there with ten that changed.
            desk.link("here");
            let ten = rows(n).split_off(n - 5);
            let t = Instant::now();
            desk.hear("here", welcome());
            desk.hear("here", Down::Rows { rev: 100_001, rows: ten, anew: false });
            desk.take();
            again.push(t.elapsed().as_secs_f64() * 1e3);

            let mut left = rows(n);
            let mut desk = Desk::open([], T, [7; 16]);
            desk.link("here");
            let t = Instant::now();
            desk.hear("here", welcome());
            let mut anew = true;
            while !left.is_empty() {
                let rest = left.split_off(left.len().min(200));
                let rev = if rest.is_empty() { 99_999 } else { 0 };
                desk.hear("here", Down::Rows { rev, rows: left, anew });
                desk.take();
                (left, anew) = (rest, false);
            }
            parts.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!(
            "DESK {n} sessions: from its own disk ({} KB) {}; whole list at once {}; in parts of 200, each shown {}; engine back with ten news {}",
            size >> 10, ms(&mut open), ms(&mut whole), ms(&mut parts), ms(&mut again)
        );
    }
}
