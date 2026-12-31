//! A single thread can carry sixty recent stretches with every change of state.
//! Keep them independent of previous frames, even across a reconnect.
use crate::Out;
use nova_model::{Down, Gone, Ms, Rev, Row, Thing, ThingId, times::Stretch};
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
        /// On a page it leaves out for a run of a routine what goes further than reading. One from before that would press.
        #[serde(default)]
        leaves_out: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Times {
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
        Some(Self::words(&Times { short_times: (*rev, thread, times, waits) }))
    }
}

/// The rows that were told last, as the other side of a line has them. While a session works its row changes with every step,
/// and most of it is the same each time. So from the second time on only what changed goes over the line.
///
/// Both sides keep the same by the same rule. The engine has one of these for all lines, so it forgets everything when another
/// one begins to watch: the next row of each session goes whole, to all of them.
#[derive(Default)]
pub struct Told {
    /// As words, which take a tenth of the room, and when each was told.
    rows: HashMap<ThingId, (u64, Vec<u8>)>,
    count: u64,
}

impl Told {
    /// How many rows it keeps, and how many bytes those have.
    pub fn holds(&self) -> (usize, usize) {
        (self.rows.len(), self.rows.values().map(|(_, row)| row.capacity()).sum())
    }
}

/// So many of them stay, those that were told last.
const KEEPS: usize = 64;

#[derive(Serialize, Deserialize)]
struct Changed {
    changed: (Rev, Vec<Piece>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Piece {
    /// Something else than a session.
    Row(Row),
    /// All of a session, as `shape` has it.
    All(Value),
    /// What is another one than in the row of this session with this `rev`. `null`: it is not there any more.
    Of(ThingId, Rev, Value),
}

/// Of a list: so many are gone from its beginning, so many of the next stay, and these come behind them.
#[derive(Serialize, Deserialize)]
struct Moved {
    gone: usize,
    stay: usize,
    then: Vec<Value>,
}

type Short = (Ms, Option<Ms>, bool);

/// The row without what says that there is nothing, and its stretches short.
fn shape(thing: &Thing) -> serde_json::Result<Value> {
    let mut thing = thing.clone();
    let short = |it: Stretch| (it.from, it.until.map(|end| end.wrapping_sub(it.from)), it.waits);
    let last: Vec<Short> = std::mem::take(&mut thing.times.last).into_iter().map(short).collect();
    let mut value = bare(serde_json::to_value(thing)?);
    value["last"] = serde_json::to_value(last)?;
    Ok(value)
}

fn thing_of(mut value: Value) -> serde_json::Result<Thing> {
    // What came over the line can be anything, and `value["last"]` panics at what is no object.
    let last = value.get_mut("last").map(Value::take).unwrap_or_default();
    let last: Vec<Short> = serde_json::from_value(last)?;
    let mut thing: Thing = serde_json::from_value(value)?;
    let long = |(from, long, waits): Short| Stretch { from, until: long.map(|it| from.wrapping_add(it)), waits };
    thing.times.last = last.into_iter().map(long).collect();
    Ok(thing)
}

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
        let change = match (was.get(key), now) {
            (Some(old), _) if old == now => continue,
            (Some(Value::Object(old)), Value::Object(now)) => difference(old, now).into(),
            (Some(Value::Array(old)), Value::Array(now)) => moved(old, now),
            _ => now.clone(),
        };
        all.insert(key.clone(), change);
    }
    all
}

/// Old ones go at the beginning of such a list, and new ones come at its end.
fn moved(was: &[Value], is: &[Value]) -> Value {
    let gone = was.iter().position(|it| Some(it) == is.first()).unwrap_or(was.len());
    let stay = was[gone..].iter().zip(is).take_while(|(a, b)| a == b).count();
    if stay == 0 {
        return is.into();
    }
    serde_json::json!(Moved { gone, stay, then: is[stay..].into() })
}

/// False when it does not fit.
fn put(on: &mut Map<String, Value>, change: Map<String, Value>) -> bool {
    change.into_iter().all(|(key, value)| match (on.get_mut(&key), value) {
        (_, Value::Null) => on.remove(&key).is_some(),
        (Some(Value::Object(old)), Value::Object(new)) => put(old, new),
        (Some(Value::Array(old)), value @ Value::Object(_)) => {
            let Ok(Moved { gone, stay, then }) = serde_json::from_value(value) else { return false };
            if gone.checked_add(stay).is_none_or(|end| end > old.len()) {
                return false;
            }
            old.drain(..gone);
            old.truncate(stay);
            old.extend(then);
            true
        }
        (_, value) => {
            on.insert(key, value);
            true
        }
    })
}

impl Told {
    /// Another line begins to watch, and it has none of these.
    pub fn forget(&mut self) {
        self.rows.clear();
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
            return Ok(Piece::Row(row.clone()));
        };
        let is = shape(thing)?;
        let was = self.rows.remove(&thing.id);
        // What it does not say has to be the same as nothing.
        if thing_of(is.clone()).ok().as_ref() != Some(thing) {
            return Ok(Piece::Row(row.clone()));
        }
        let part = was.and_then(|(_, was)| {
            let was: Value = serde_json::from_slice(&was).ok()?;
            let (old, new) = (was.as_object()?, is.as_object()?);
            let change = difference(old, new);
            // Whoever puts it together gets this very row, or it goes whole.
            let mut there = old.clone();
            let rev = old.get("rev")?.as_u64()?;
            (put(&mut there, change.clone()) && there == *new).then_some(Piece::Of(thing.id, rev, change.into()))
        });
        self.keeps(thing.id, &is)?;
        Ok(part.unwrap_or(Piece::All(is)))
    }

    fn keeps(&mut self, thing: ThingId, value: &Value) -> serde_json::Result<()> {
        self.count += 1;
        self.rows.insert(thing, (self.count, serde_json::to_vec(value)?));
        if self.rows.len() > KEEPS
            && let Some(oldest) = self.rows.iter().min_by_key(|it| it.1.0).map(|it| *it.0)
        {
            self.rows.remove(&oldest);
        }
        Ok(())
    }

    fn leaves(&mut self, row: &Row) {
        if let Row::Gone(Gone::Thing(thing)) | Row::Thing(Thing { id: thing, .. }) = row {
            self.rows.remove(thing);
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
        let other = || io::Error::from(io::ErrorKind::Interrupted);
        let value = match piece {
            Piece::Row(row) => {
                self.leaves(&row);
                return Ok(row);
            }
            Piece::All(value) if value.is_object() => value,
            Piece::All(_) => return Err(other()),
            Piece::Of(id, rev, change) => {
                let (_, was) = self.rows.remove(&id).ok_or_else(other)?;
                let (Value::Object(mut row), Value::Object(change)) = (serde_json::from_slice(&was)?, change) else {
                    return Err(other());
                };
                if row.get("rev").and_then(Value::as_u64) != Some(rev) || !put(&mut row, change) {
                    return Err(other());
                }
                Value::Object(row)
            }
        };
        let thing = thing_of(value.clone())?;
        self.keeps(thing.id, &value)?;
        Ok(Row::Thing(thing))
    }
}

pub fn down(bytes: &[u8]) -> Option<Down> {
    if !bytes.starts_with(br#"{"short_times":"#) {
        return serde_json::from_slice(bytes).ok();
    }
    let Times { short_times: (rev, mut thread, times, waits) } = serde_json::from_slice(bytes).ok()?;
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
    use nova_model::{Kind, Mark, PROTOCOL, Up, WorkspaceId};

    #[test]
    fn an_old_window_gets_the_original_shape_and_an_old_host_reads_the_greeting() {
        let old = Up::Hello { protocol: PROTOCOL, window: "test".into() };
        let hello = Greeting::Hello {
            protocol: PROTOCOL,
            window: "test".into(),
            short_times: true,
            changes: true,
            leaves_out: true,
        };
        let bytes = serde_json::to_vec(&hello).unwrap();
        assert_eq!(serde_json::from_slice::<Up>(&bytes).unwrap(), old);
        let bytes = serde_json::to_vec(&old).unwrap();
        assert!(matches!(
            serde_json::from_slice::<Greeting>(&bytes),
            Ok(Greeting::Hello { short_times: false, changes: false, leaves_out: false, .. })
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
        // More than are kept.
        let mut all: Vec<_> = (0..90).map(at_work).collect();
        let (mut sent, mut whole, mut rev) = (0, 0, 1);
        for _ in 0..4_000 {
            let mut rows = vec![];
            for _ in 0..=to(3) {
                rev += 1;
                // Mostly the same few.
                let few = if to(4) == 0 { 90 } else { 6 };
                let it = &mut all[to(few) as usize];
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

    /// Another computer can send anything. Nothing of it ends Nova.
    #[test]
    fn broken_pieces_are_an_error_and_never_a_panic() {
        let mut thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "one".into(), 100);
        thing.times.last = vec![Stretch { from: 1, until: Some(2), waits: false }];
        let whole = serde_json::json!({ "all": shape(&thing).unwrap() });
        let of = |change: Value| serde_json::json!({ "of": [thing.id, thing.rev, change] });
        let moved =
            |gone: Value, stay: Value| of(serde_json::json!({ "last": { "gone": gone, "stay": stay, "then": [] } }));
        let hear = |told: &mut Told, piece: &Value| {
            told.hear(&serde_json::to_vec(&serde_json::json!({ "changed": [1, [piece]] })).unwrap())
        };
        let odd =
            || ["[1]", "7", "\"words\"", "null", "true", "{}"].map(|it| serde_json::from_str::<Value>(it).unwrap());
        let mut broken: Vec<Value> = odd().into_iter().map(|it| serde_json::json!({ "all": it })).collect();
        // No change at all fits, and is none.
        broken.extend(odd().into_iter().filter(|it| *it != serde_json::json!({})).map(of));
        broken.extend(odd().into_iter().map(|it| of(serde_json::json!({ "last": it }))));
        broken.extend(odd().into_iter().map(|it| of(serde_json::json!({ "times": it, "last": [[it]] }))));
        broken.extend([
            moved(u64::MAX.into(), 1.into()),
            moved(1.into(), u64::MAX.into()),
            moved(u64::MAX.into(), u64::MAX.into()),
            moved(2.into(), 0.into()),
            moved((-1).into(), 0.into()),
            moved(1e300.into(), 0.into()),
            of(serde_json::json!({ "not_there": null })),
            of(serde_json::json!({ "last": null })),
        ]);
        for piece in broken {
            let mut told = Told::default();
            assert!(hear(&mut told, &whole).is_ok_and(|it| it.is_some()));
            assert!(hear(&mut told, &piece).is_err(), "{piece}");
        }
    }

    /// Where it ran goes as what changed too: with a model that is known later, and with one gone from the middle. An older
    /// Nova sends none of it, and one that has no word for it keeps the line and the rest of the row.
    #[test]
    fn where_it_ran_comes_whole_and_an_older_nova_loses_nothing_else() {
        let host = nova_model::Host {
            id: nova_model::HostId::new(),
            name: "DESKTOP".into(),
            system: "windows".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let mut thing = at_work(1);
        let (mut told, mut here) = (Told::default(), Told::default());
        let (mut old_told, mut from_old) = (Told::default(), Told::default());
        let mut pieces = 0;
        for n in 0..30 {
            thing.rev += 1;
            if n % 3 == 0 {
                let pick = nova_model::Pick { agent: "claude".into(), model: Some(format!("m{n}")), effort: None };
                let folder = format!(r"C:\work\{n}");
                thing.runs(nova_model::Ran {
                    at: n,
                    host: host.clone(),
                    pick,
                    model: None,
                    folder,
                    lies: None,
                    rights: None,
                    account: None,
                });
            } else {
                thing.runs_with(&format!("m{n}"), n);
            }
            // As the words that go over the line.
            let over = |from: &mut Told, to: &mut Told, thing: &Thing| {
                let words = serde_json::to_string(&from.piece(&Row::Thing(thing.clone())).unwrap()).unwrap();
                assert_eq!(to.row(serde_json::from_str(&words).unwrap()).unwrap(), Row::Thing(thing.clone()), "{n}");
                words
            };
            pieces += usize::from(over(&mut told, &mut here, &thing).starts_with(r#"{"of":"#));
            over(&mut old_told, &mut from_old, &Thing { ran: vec![], ..thing.clone() });
        }
        assert_eq!((pieces, thing.ran.len()), (29, nova_model::RAN));

        // Something that this version has no word for, first in a whole row and then as what changed in it.
        let all = shape(&thing).unwrap();
        let mut here = Told::default();
        let mut later = all.clone();
        later["tomorrow"] = serde_json::json!([{"a": 1}, {"a": 2}]);
        assert_eq!(here.row(Piece::All(later)).unwrap(), Row::Thing(thing.clone()));
        let change = serde_json::json!({"tomorrow": {"gone": 1, "stay": 1, "then": [{"a": 3}]}, "line": "Goes on"});
        let next = here.row(Piece::Of(thing.id, thing.rev, change)).unwrap();
        assert_eq!(next, Row::Thing(Thing { line: "Goes on".into(), ..thing }));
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
        let none = Told::default().hear(br#"{"changed":[5,[{"all":"no row"}]]}"#);
        assert!(matches!(none, Err(it) if it.kind() == io::ErrorKind::Interrupted));
    }
}
