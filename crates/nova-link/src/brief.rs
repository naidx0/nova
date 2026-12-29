//! A single thread can carry sixty recent stretches with every change of state.
//! Keep them independent of previous frames, even across a reconnect.
use crate::Out;
use nova_model::{Down, Ms, Rev, Row, Thing, times::Stretch};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Serialize, Deserialize)]
pub enum Greeting {
    #[serde(rename = "hello")]
    Hello {
        protocol: u32,
        window: String,
        #[serde(default)]
        short_times: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Short {
    short_times: (Rev, Thing, Vec<(Ms, Option<Ms>)>, u64),
}

impl Out {
    pub fn short_times(down: &Down) -> Option<io::Result<Self>> {
        let Down::Rows { rev, rows, anew: false } = down else { return None };
        let [Row::Thing(thread)] = rows.as_slice() else { return None };
        if !(2..=64).contains(&thread.times.last.len()) {
            return None;
        }
        let mut thread = thread.clone();
        let mut waits = 0;
        let mut at = thread.touched;
        let times = thread
            .times
            .last
            .drain(..)
            .enumerate()
            .map(|(i, s)| {
                waits |= u64::from(s.waits) << i;
                let from = s.from.wrapping_sub(at);
                at = s.until.unwrap_or(s.from);
                (from, s.until.map(|end| end.wrapping_sub(s.from)))
            })
            .collect();
        Some(Self::words(&Short { short_times: (*rev, thread, times, waits) }))
    }
}

pub fn down(bytes: &[u8]) -> Option<Down> {
    if !bytes.starts_with(br#"{"short_times":"#) {
        return serde_json::from_slice(bytes).ok();
    }
    let Short { short_times: (rev, mut thread, times, waits) } = serde_json::from_slice(bytes).ok()?;
    if times.len() > 64 {
        return None;
    }
    let mut at = thread.touched;
    thread.times.last = times
        .into_iter()
        .enumerate()
        .map(|(i, (gap, duration))| {
            let from = at.wrapping_add(gap);
            let until = duration.map(|d| from.wrapping_add(d));
            at = until.unwrap_or(from);
            Stretch { from, until, waits: waits & (1 << i) != 0 }
        })
        .collect();
    Some(Down::Rows { rev, rows: vec![Row::Thing(thread)], anew: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Kind, PROTOCOL, ThingId, Up, WorkspaceId};

    #[test]
    fn an_old_window_gets_the_original_shape_and_an_old_host_reads_the_greeting() {
        let old = Up::Hello { protocol: PROTOCOL, window: "test".into() };
        let hello = Greeting::Hello { protocol: PROTOCOL, window: "test".into(), short_times: true };
        let bytes = serde_json::to_vec(&hello).unwrap();
        assert_eq!(serde_json::from_slice::<Up>(&bytes).unwrap(), old);
        let bytes = serde_json::to_vec(&old).unwrap();
        assert!(matches!(serde_json::from_slice::<Greeting>(&bytes), Ok(Greeting::Hello { short_times: false, .. })));
    }

    #[tokio::test]
    async fn all_times_survive_even_when_the_clock_moves_backwards() {
        let mut t = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "test".into(), 100);
        t.times.last = (0..64)
            .map(|i| Stretch { from: Ms::MAX - i, until: (i != 63).then_some(Ms::MIN + i), waits: i % 2 == 1 })
            .collect();
        let rows = Down::Rows { rev: 74, rows: vec![Row::Thing(t)], anew: false };
        let (a, b) = tokio::io::duplex(8192);
        let (_, line, send) = crate::open(Box::new(a));
        let (mut ear, _, _) = crate::open(Box::new(b));
        line.news(Out::short_times(&rows).unwrap().unwrap());
        let task = tokio::spawn(send);
        let frame = ear.frame().await.unwrap();
        assert!(frame.len() < serde_json::to_vec(&rows).unwrap().len() / 2);
        assert_eq!(down(&frame), Some(rows));
        task.abort();
    }
}
