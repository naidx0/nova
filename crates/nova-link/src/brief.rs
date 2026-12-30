//! A single thread can carry sixty recent stretches with every change of state.
//! Keep them independent of previous frames, even across a reconnect.
use crate::Out;
use nova_model::{Down, Gone, Mark, Ms, Rev, Row, Thing, ThingId, times::Stretch};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::HashMap, io};

#[derive(Serialize, Deserialize)]
pub enum Greeting {
    #[serde(rename = "hello")]
    Hello {
        protocol: u32,
        window: String,
        #[serde(default)]
        short_times: bool,
        /// It can put a row together from what changed in it: see `Told`.
        #[serde(default)]
        changes: bool,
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

/// The rows of the sessions that work, as the other side of a line has them. While one works its row changes with every step,
/// and most of it is the same each time. So from the second time on only what changed goes over the line.
///
/// Both sides keep the same by the same rule. The engine has one of these for all lines, so it forgets everything when another
/// one begins to watch: the next row of each session goes whole, to all of them.
#[derive(Default)]
pub struct Told(HashMap<ThingId, Value>);

#[derive(Serialize, Deserialize)]
struct Changed {
    changed: (Rev, Vec<Piece>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Piece {
    Row(Value),
    /// What is another one than in the row of this session with this `rev`. `null`: it is not there any more.
    Of(ThingId, Rev, Value),
}

/// Without what says that there is nothing.
fn bare(mut value: Value) -> Value {
    if let Value::Object(all) = &mut value {
        all.retain(|_, it| !it.is_null());
        all.values_mut().for_each(|it| *it = bare(it.take()));
    }
    value
}

fn difference(was: &Map<String, Value>, is: &Map<String, Value>) -> Map<String, Value> {
    let mut all: Map<_, _> =
        was.keys().filter(|key| !is.contains_key(*key)).map(|key| (key.clone(), Value::Null)).collect();
    for (key, now) in is {
        match (was.get(key), now) {
            (Some(old), _) if old == now => {}
            (Some(Value::Object(old)), Value::Object(now)) => {
                all.insert(key.clone(), difference(old, now).into());
            }
            _ => _ = all.insert(key.clone(), now.clone()),
        }
    }
    all
}

fn put(on: &mut Map<String, Value>, change: Map<String, Value>) {
    for (key, value) in change {
        match (on.get_mut(&key), value) {
            (_, Value::Null) => _ = on.remove(&key),
            (Some(Value::Object(old)), Value::Object(new)) => put(old, new),
            (_, value) => _ = on.insert(key, value),
        }
    }
}

fn rev_of(row: &Value) -> Option<Rev> {
    row.get("rev")?.as_u64()
}

impl Told {
    /// Another line begins to watch, and it has none of these.
    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// These rows for who has all that was told since `forget`. Nothing: they go as ever.
    pub fn tell(&mut self, down: &Down) -> Option<io::Result<Out>> {
        let Down::Rows { rev, rows, anew: false } = down else { return None };
        let pieces: Result<Vec<_>, _> = rows.iter().map(|row| self.piece(row)).collect();
        Some(pieces.map_err(io::Error::from).and_then(|all| Out::words(&Changed { changed: (*rev, all) })))
    }

    fn piece(&mut self, row: &Row) -> serde_json::Result<Piece> {
        let Row::Thing(thing) = row else {
            self.leaves(row);
            return Ok(Piece::Row(serde_json::to_value(row)?));
        };
        let is = bare(serde_json::to_value(thing)?);
        let was = self.0.remove(&thing.id);
        let part = was.and_then(|was| {
            let (old, new) = (was.as_object()?, is.as_object()?);
            let change = difference(old, new);
            // Whoever puts it together gets this very row, or it goes whole.
            let mut there = old.clone();
            put(&mut there, change.clone());
            (there == *new).then_some(Piece::Of(thing.id, rev_of(&was)?, change.into()))
        });
        // What it does not say has to be the same as nothing.
        let same = serde_json::from_value::<Thing>(is.clone()).is_ok_and(|it| it == *thing);
        if same {
            self.keeps(thing, is);
        }
        match part.filter(|_| same) {
            Some(part) => Ok(part),
            None => Ok(Piece::Row(serde_json::to_value(row)?)),
        }
    }

    /// Only of those that are at it: the others change once in a while.
    fn keeps(&mut self, thing: &Thing, value: Value) {
        if matches!(thing.mark, Mark::Working { .. } | Mark::Asks) {
            self.0.insert(thing.id, value);
        }
    }

    fn leaves(&mut self, row: &Row) {
        if let Row::Gone(Gone::Thing(thing)) = row {
            self.0.remove(thing);
        }
    }

    /// What came over the line. Nothing: this version has no words for it. An error: a piece does not fit to what is here, and
    /// the line has to begin again.
    pub fn hear(&mut self, bytes: &[u8]) -> io::Result<Option<Down>> {
        if !bytes.starts_with(br#"{"changed":"#) {
            return Ok(down(bytes));
        }
        let Changed { changed: (rev, pieces) } = serde_json::from_slice(bytes)?;
        let rows = pieces.into_iter().map(|it| self.row(it)).collect::<io::Result<_>>()?;
        Ok(Some(Down::Rows { rev, rows, anew: false }))
    }

    fn row(&mut self, piece: Piece) -> io::Result<Row> {
        let value = match piece {
            Piece::Row(mut value) => {
                let row: Row = serde_json::from_value(value.clone())?;
                self.leaves(&row);
                let Row::Thing(thing) = &row else { return Ok(row) };
                self.0.remove(&thing.id);
                if let Some(value) = value.get_mut("thing") {
                    self.keeps(thing, bare(value.take()));
                }
                return Ok(row);
            }
            Piece::Of(id, rev, change) => {
                let was = self.0.remove(&id).filter(|it| rev_of(it) == Some(rev));
                let (Some(Value::Object(mut row)), Value::Object(change)) = (was, change) else {
                    return Err(io::ErrorKind::Interrupted.into());
                };
                put(&mut row, change);
                Value::Object(row)
            }
        };
        let thing: Thing = serde_json::from_value(value.clone())?;
        self.keeps(&thing, value);
        Ok(Row::Thing(thing))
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
        let hello = Greeting::Hello { protocol: PROTOCOL, window: "test".into(), short_times: true, changes: true };
        let bytes = serde_json::to_vec(&hello).unwrap();
        assert_eq!(serde_json::from_slice::<Up>(&bytes).unwrap(), old);
        let bytes = serde_json::to_vec(&old).unwrap();
        assert!(matches!(
            serde_json::from_slice::<Greeting>(&bytes),
            Ok(Greeting::Hello { short_times: false, changes: false, .. })
        ));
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

    fn at_work(n: u64) -> Thing {
        let kind = Kind::Thread { pick: None };
        let mut it = Thing::new(ThingId::new(), WorkspaceId::new(), kind, format!("Session {n} \"of\" ten"), 100);
        it.times.hours = (0..40).map(|h| (490_000 + h, 1_000_000 + h)).collect();
        (it.mark, it.rev) = (Mark::Working { work: nova_model::Work::Think }, 1);
        it
    }

    /// The same rows come out, whatever changes, whoever comes and goes, and also when it was lost what was told.
    #[tokio::test]
    async fn rows_are_put_together_again_from_what_changed() {
        let mut luck = 7_u64;
        let mut to = |most: u64| {
            luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (luck >> 33) % most
        };
        let (mut told, mut here) = (Told::default(), vec![Told::default()]);
        let mut all: Vec<_> = (0..4).map(at_work).collect();
        let (mut sent, mut whole, mut rev) = (0, 0, 1);
        for _ in 0..4_000 {
            let mut rows = vec![];
            for _ in 0..=to(3) {
                rev += 1;
                let it = &mut all[to(4) as usize];
                it.rev = rev;
                match to(14) {
                    0..5 => (it.line, it.touched) = (format!("Runs part {rev}"), rev as Ms),
                    5 => it.mark = Mark::Asks,
                    6 => it.mark = Mark::Seen,
                    7 | 8 => it.mark = Mark::Working { work: nova_model::Work::Run },
                    9 => it.times.note(&it.mark.clone(), rev as Ms * 1_000),
                    10 => it.did = (to(2) == 0).then_some(rev as Ms),
                    11 => it.group = [None, Some(String::new()), Some("null".into())][to(3) as usize].clone(),
                    12 => it.from = (to(2) == 0).then(ThingId::new),
                    _ => it.kind = Kind::Page { url: format!("http://a/{rev}"), profile: nova_model::Profile::Mine },
                }
                rows.push(if to(60) == 0 { Row::Gone(Gone::Thing(it.id)) } else { Row::Thing(it.clone()) });
            }
            if to(90) == 0 {
                told.forget();
                here.push(Told::default());
            }
            let down = Down::Rows { rev, rows, anew: false };
            let out = told.tell(&down).unwrap().unwrap();
            let (a, b) = tokio::io::duplex(1 << 20);
            let (_, line, send) = crate::open(Box::new(a));
            let (mut ear, _, _) = crate::open(Box::new(b));
            line.news(out);
            let task = tokio::spawn(send);
            let frame = ear.frame().await.unwrap();
            task.abort();
            (sent, whole) = (sent + frame.len(), whole + serde_json::to_vec(&down).unwrap().len());
            for it in &mut here {
                assert_eq!(it.hear(&frame).unwrap().as_ref(), Some(&down));
            }
        }
        assert!(sent * 2 < whole, "{sent} bytes in place of {whole}");
    }

    #[test]
    fn a_piece_that_does_not_fit_begins_the_line_again() {
        let mut thing = at_work(1);
        let (mut told, mut here) = (Told::default(), Told::default());
        let mut next = |rev| {
            thing.rev = rev;
            told.piece(&Row::Thing(thing.clone())).unwrap()
        };
        here.row(next(1)).unwrap();
        next(2);
        let error = here.row(next(3)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(matches!(Told::default().row(next(4)), Err(it) if it.kind() == io::ErrorKind::Interrupted));
    }
}
