//! Last delivery to this desk after the line came back, in simulation time.
//! A receipt marks when the desk heard it, not the instant of the database write.
use nova_model::{Act, ActId, Down, Rev, Row, ThingId};
use std::collections::BTreeMap;
use tokio::time::Instant;

#[derive(Default)]
struct Last {
    row: Option<(u64, Rev)>,
    items: Option<u64>,
    done: Option<u64>,
}

#[derive(Default)]
pub struct Arrivals {
    since: Option<Instant>,
    last: BTreeMap<ThingId, Last>,
}

impl Arrivals {
    pub fn start(&mut self, at: Instant) {
        self.last.clear();
        self.since = Some(at);
    }

    pub fn hear(&mut self, down: &Down, sent: &BTreeMap<ActId, (usize, Act)>) {
        let Some(start) = self.since else { return };
        let at = start.elapsed().as_millis() as u64;
        match down {
            Down::Rows { rows, .. } => {
                for row in rows {
                    if let Row::Thing(t) = row {
                        self.last.entry(t.id).or_default().row = Some((at, t.rev));
                    }
                }
            }
            Down::Items { thing, .. } | Down::Grow { thing, .. } => {
                self.last.entry(*thing).or_default().items = Some(at);
            }
            Down::Done { id, .. } => {
                let thing = match sent.get(id).map(|(_, a)| a) {
                    Some(Act::Plan(act)) => act.thing(),
                    Some(Act::Say { thing, .. } | Act::Move { id: thing, .. }) => *thing,
                    _ => return,
                };
                self.last.entry(thing).or_default().done = Some(at);
            }
            _ => {}
        }
    }

    pub fn row(&self, thing: ThingId) -> Option<(u64, Rev)> {
        self.last.get(&thing)?.row
    }

    pub fn times(&self, thing: ThingId) -> String {
        let show = |it: Option<u64>| it.map_or_else(|| "-".into(), |n| n.to_string());
        let last = self.last.get(&thing);
        let row = last.and_then(|s| s.row);
        format!(
            "row_ms={} rev={} items_ms={} done_ms={}",
            show(row.map(|r| r.0)),
            show(row.map(|r| r.1)),
            show(last.and_then(|s| s.items)),
            show(last.and_then(|s| s.done))
        )
    }
}
