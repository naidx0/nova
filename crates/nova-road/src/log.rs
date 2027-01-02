//! What is written down of the lines to other computers, for the person who looks why one of them was away. Which computer it
//! is stands there only as a number, by the order in which they came since this engine began: no name, no address and no key.
use iroh::{
    EndpointId, TransportAddr,
    endpoint::{Connection, ConnectionError, PathEvent, Side},
};
use n0_future::StreamExt;
use nova_link::Says;
use std::{
    collections::HashMap,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

#[derive(Default)]
pub(crate) struct Log {
    to: OnceLock<Says>,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    computers: Vec<EndpointId>,
    /// The lines that stand, and why one of them is being closed here.
    lines: HashMap<usize, Option<&'static str>>,
}

impl Log {
    pub fn to(&self, to: Says) {
        let _ = self.to.set(to);
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Said right before a line is closed here. The other computer only hears that it is over.
    pub fn because(&self, line: &Connection, why: &'static str) {
        if let Some(it) = self.known().lines.get_mut(&line.stable_id()) {
            it.get_or_insert(why);
        }
    }

    pub fn ends(&self, line: &Connection, why: &'static str) {
        self.because(line, why);
        line.close(0u32.into(), b"");
    }

    /// Writes down that it is open, each other way that it takes, and why it is over. It does not hold the line.
    pub fn follows(self: &Arc<Self>, line: &Connection) {
        let Some(says) = self.to.get().cloned() else { return };
        let (id, key, log) = (line.remote_id(), line.stable_id(), self.clone());
        let n = {
            let mut known = self.known();
            known.lines.insert(key, None);
            if !known.computers.contains(&id) {
                known.computers.push(id);
            }
            known.computers.iter().take_while(|it| **it != id).count() + 1
        };
        let name = format!("Connection {} computer {n}", if line.side() == Side::Client { "to" } else { "from" });
        let (mut ways, ends) = (line.path_events(), line.weak_handle().closed());
        let mut way = line.paths().iter().find(|it| it.is_selected()).map(|it| it.remote_addr().clone());
        tokio::spawn(async move {
            let by = way.as_ref().map_or("", |it| if it.is_relay() { ", over the relay" } else { ", direct" });
            says(&format!("{name} is up{by}."));
            let mut ends = pin!(ends);
            let end = loop {
                tokio::select! {
                    end = &mut ends => break end,
                    Some(event) = ways.next() => if let PathEvent::Selected { remote_addr, .. } = event
                        && way.as_ref() != Some(&remote_addr)
                    {
                        says(&format!("{name} now goes {}.", goes(way.as_ref(), &remote_addr)));
                        way = Some(remote_addr);
                    }
                }
            };
            let here = log.known().lines.remove(&key).flatten();
            let why = end.as_ref().map_or(NOBODY, |it| over(&it.reason, here));
            says(&format!("{name} ended: {why}."));
        });
    }
}

fn goes(before: Option<&TransportAddr>, now: &TransportAddr) -> &'static str {
    match before {
        _ if now.is_relay() => "over the relay",
        Some(before) if !before.is_relay() => "another direct way",
        _ => "direct",
    }
}

const NOBODY: &str = "nothing was using it";

fn over(why: &ConnectionError, here: Option<&'static str>) -> &'static str {
    match why {
        ConnectionError::LocallyClosed => here.unwrap_or(NOBODY),
        ConnectionError::ApplicationClosed(it) => match u32::try_from(it.error_code.into_inner()) {
            Ok(0) => "it was closed there",
            Ok(crate::wire::NO_ENTRY) => "that computer no longer gives this one access",
            Ok(crate::wire::BYE) => "that computer is going to sleep or Nova is quitting there",
            _ => "it was refused there",
        },
        ConnectionError::TimedOut => "nothing came from there anymore",
        ConnectionError::Reset => "Nova restarted there",
        _ => "it broke",
    }
}
