//! The computer does not go to sleep while an agent works, as long as it is on power. A battery is left alone, and so is a lid
//! that somebody closes. One that waits for the person does not work.

use crate::Host;
use nova_first::Turn;
use nova_model::{Gone, Kind, Mark, Row, ThingId};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::{sync::Notify, time::timeout};

/// How often it looks for the plug while somebody works. Nobody works: it looks at nothing.
const EVERY: Duration = Duration::from_secs(10);
/// So long after the last one, as the next message often follows at once.
const REST: Duration = Duration::from_secs(5);

pub trait Power: Send + Sync {
    /// It runs on the wall and not on a battery.
    fn on(&self) -> bool;
    /// It stays awake until this is dropped.
    fn hold(&self) -> Box<dyn Send>;
    /// Hears when it goes to sleep or ends, while it still has its net, and when it is awake again.
    fn turns(&self, _hears: Box<dyn Fn(Turn) + Send + Sync>) {}
}

/// This computer.
pub struct Here;

impl Power for Here {
    fn on(&self) -> bool {
        nova_first::on_power()
    }

    fn hold(&self) -> Box<dyn Send> {
        Box::new(nova_first::awake())
    }

    fn turns(&self, hears: Box<dyn Fn(Turn) + Send + Sync>) {
        nova_first::turns(hears);
    }
}

/// Who works on this computer now.
#[derive(Default)]
pub(crate) struct Works {
    pub all: HashSet<ThingId>,
    changed: Arc<Notify>,
    /// Now somebody does, and before nobody did.
    pub began: Arc<Notify>,
    /// The other way round, or something else is over that took room: see `holds`.
    pub over: Arc<Notify>,
    /// The same for `there::keep`.
    pub begins: Arc<Notify>,
}

impl Works {
    pub fn hear(&mut self, rows: &[Row]) {
        let none = self.all.is_empty();
        for row in rows {
            match row {
                // What runs in a terminal can be a server that never ends.
                Row::Thing(it)
                    if it.on.is_none()
                        // It waits for its plan, which can take days.
                        && !it.waits_for_plan()
                        && matches!(it.mark, Mark::Working { .. })
                        && !matches!(it.kind, Kind::Terminal { .. }) =>
                {
                    self.all.insert(it.id);
                }
                Row::Thing(it) => drop(self.all.remove(&it.id)),
                Row::Gone(Gone::Thing(id)) => drop(self.all.remove(id)),
                _ => {}
            }
        }
        if self.all.is_empty() != none {
            self.changed.notify_one();
            if none {
                self.began.notify_one();
                self.begins.notify_one();
            } else {
                self.over.notify_one();
            }
        }
    }
}

/// The other computers of the person hear when this one goes and when it is back.
pub(crate) fn tells(host: &Host) {
    let (Some(power), Some(outside)) = (host.limits.awake, &host.outside) else { return };
    let (outside, run) = (Arc::downgrade(outside), tokio::runtime::Handle::current());
    power.turns(Box::new(move |turn| {
        let Some(outside) = outside.upgrade() else { return };
        let _in = run.enter();
        match turn {
            Turn::Goes => outside.leaves(),
            Turn::Back => drop(run.spawn(async move { outside.back().await })),
        }
    }));
}

pub(crate) async fn keep(host: Arc<Host>) {
    let Some(power) = host.limits.awake else { return };
    let changed = host.core().works.changed.clone();
    let mut held = None;
    loop {
        if host.core().works.all.is_empty() {
            if held.is_none() || timeout(REST, changed.notified()).await.is_err() {
                held = None;
                changed.notified().await;
            }
            continue;
        }
        if power.on() {
            held.get_or_insert_with(|| power.hold());
        } else {
            held = None;
        }
        _ = timeout(EVERY, changed.notified()).await;
    }
}
