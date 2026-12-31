//! What must hold in the memory whatever happens, and in which order:
//!
//! 1. What the person said is remembered until they, or a session to which they said so, take it away or say otherwise. No
//!    night, no other computer and no start of Nova does that.
//! 2. Taking a step back leaves what was before it, and doing it again what was after it.
//! 3. What changed since then stays: a step that does not fit any more is refused, and nothing is written.
//! 4. Nothing is remembered twice.
//! 5. Of what the person forgets no line and no other sentence says anything.
//! 6. Whatever changes has a line, but what the person forgets and what another computer says.
//! 7. A night changes at most a fifth, and nothing that the person took back from one.
//! 8. What waits for the person is told to nobody until they keep it.
//! 9. What the person said gives way to a session only in a turn that they began there with words of their own. In a room, a
//!    routine, or a turn that another agent began it waits for them.
//! 10. The talk in which it happened tells it, and whether it was taken back.
//! 11. A step that fails halfway has done nothing, and a new start changes nothing that is remembered.
//!
//! `NOVA_STORM_SEED` does one again, `NOVA_STORM_ROUNDS` and `NOVA_STORM_STEPS` say how many and how long.

use super::{clash, night};
use crate::{acts, foreign, memory, tools::Me};
use nova_model::{
    Act, Body, Came, Did, ItemId, Kind, Memory, MemoryId, MomentId, Ms, RunId, Said, Sent, Thing, ThingId, Who,
    Workspace, WorkspaceId, tools::Kept,
};
use nova_store::{AHEAD, Error, Keep, Result, Store, Turn, Write, no};
use serde_json::json;
use std::{collections::BTreeSet, sync::atomic::Ordering::SeqCst};

struct Luck(u64);

impl Luck {
    fn to(&mut self, below: usize) -> usize {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as usize
    }

    fn one<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        if of.is_empty() { None } else { of.get(self.to(of.len())) }
    }
}

const HOUR: Ms = 3_600_000;
/// Few enough that they often meet: the same words, in other letters, in another order, and what is against them.
const TEXTS: [&str; 10] = [
    "Tea is sold in tins",
    "tea is sold in tins",
    "In tins tea is sold",
    "Tea is sold in bags",
    "Never sell tea in tins",
    "Ship on Mondays",
    "Ship on Sundays",
    "Please ship on Mondays",
    "Lamps cost 20",
    "Lamps cost 30",
];

/// What one sentence is for the person and for the agents. Without its id, for that is another one when it comes back.
type Is = (String, Option<String>, Option<Ms>, Option<Ms>, bool, bool, bool);

fn is(it: &Memory) -> Is {
    (it.text.clone(), it.folder.clone(), it.until, it.asleep, it.counts(), it.outright(), it.leaves.is_some())
}

fn all(w: &Write) -> Result<Vec<Is>> {
    let mut all: Vec<_> = w.all_memories()?.iter().map(is).collect();
    all.sort();
    Ok(all)
}

/// The lines, by their moment and number, and whether each is taken back.
fn lines(w: &mut Write) -> Result<Vec<(MomentId, i64, bool)>> {
    let mut all = vec![];
    for folder in [None, Some("/shop")] {
        let moments = w.moments(folder, None, 100)?;
        all.extend(moments.iter().flat_map(|it| it.did.iter().map(|line| (it.id, line.n, line.back))));
    }
    Ok(all)
}

/// Whether it is still there, as strong and for as long, perhaps in another order of its letters.
fn stays(it: &Is, all: &[Is]) -> bool {
    let words = |it: &Is| {
        let mut all: Vec<_> = it.0.to_lowercase().split(' ').map(str::to_owned).collect();
        all.retain(|it| it != "please");
        all
    };
    let of = |it: &Is| (words(it), it.1.clone(), it.2, it.3, it.4, it.5);
    all.iter().any(|one| of(one) == of(it))
}

/// Who began the turn in which a session does something.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Began {
    Person,
    Agent,
    /// In the name of the person, with the words of somebody else.
    InTheirName,
    /// An agent began it, and the person said something into it.
    TheyCameLater,
    Room,
    Routine,
}

const BEGAN: [Began; 8] = [
    Began::Person,
    Began::Person,
    Began::Person,
    Began::Agent,
    Began::InTheirName,
    Began::TheyCameLater,
    Began::Room,
    Began::Routine,
];

/// A turn of this session begins so.
fn begins(w: &mut Write, thing: ThingId, began: Began, words: &str) -> Result<Me> {
    let run = RunId::new();
    w.set_turn(thing, Some(&Turn { run, agent: "pretend".into(), at: w.now }))?;
    let says = |w: &mut Write, by: Who, into: bool| -> Result<ItemId> {
        let (text, sent) = (words.to_owned(), Sent::Taken);
        let said = Said { by, text, files: vec![], pick: None, sent, answers: vec![], left_out: false };
        let mut item = w.add(thing, ItemId::new(), Some(run), Body::Said(said))?;
        item.stands = into.then_some(item.n);
        w.put_item(item.clone())?;
        Ok(item.id)
    };
    match began {
        Began::Person | Began::Room | Began::Routine => _ = says(w, Who::Me, false)?,
        Began::Agent => _ = says(w, Who::Agent(ThingId::new()), false)?,
        Began::InTheirName => {
            let item = says(w, Who::Me, false)?;
            foreign::wrote(w, thing, item)?;
        }
        Began::TheyCameLater => {
            says(w, Who::Agent(ThingId::new()), false)?;
            says(w, Who::Me, true)?;
        }
    }
    let it = w.thing(thing)?.expect("it is there");
    Ok(Me::sits(it, "/shop", began == Began::Room, began == Began::Routine))
}

/// What the talks tell of it.
fn told(w: &Write, sessions: &[ThingId]) -> Result<Vec<Kept>> {
    let mut all = vec![];
    for thing in sessions {
        for it in w.newest(*thing, 0, 1_000)? {
            if let Body::Did(Did { kept: Some(kept), .. }) = it.body {
                all.push(kept);
            }
        }
    }
    Ok(all)
}

/// Does it, and leaves nothing of it.
fn tries<T>(store: &mut Store, does: impl FnOnce(&mut Write) -> Result<T>) -> Result<T> {
    let mut got = None;
    let left = store.write(Keep::Soon, |w| {
        got = Some(does(w));
        Err::<(), _>(no(nova_model::NoCode::Failed, "Only a try.").into())
    });
    assert!(left.is_err());
    got.expect("it was done")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Writes,
    Rewords,
    Notes,
    NotesAgain,
    Waits,
    Keeps,
    Drops,
    Forgets,
    Lasts,
    Wakes,
    Clashes,
    Night,
    Back,
    BackAll,
    Again,
    Recalls,
    Hears,
    HearsGone,
    Later,
    Starts,
}
use Step::*;

const STEPS: [Step; 28] = [
    Writes, Writes, Writes, Rewords, Rewords, Notes, Notes, Notes, NotesAgain, NotesAgain, Waits, Keeps, Keeps, Drops,
    Forgets, Lasts, Wakes, Clashes, Clashes, Night, Night, Back, Back, BackAll, Again, Recalls, Hears, HearsGone,
];

struct Storm {
    luck: Luck,
    store: Option<Store>,
    folder: tempfile::TempDir,
    sessions: [ThingId; 2],
    /// Those that the person forgot.
    forgot: Vec<Memory>,
    /// Who began the last turn.
    began: Began,
}

impl Storm {
    fn new(seed: u64) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let sessions = [ThingId::new(), ThingId::new()];
        let there = store.write(Keep::Soon, |w| {
            let space = WorkspaceId::new();
            w.put_workspace(Workspace::new(space, "shop".into(), Some("/shop".into()), w.now))?;
            for id in sessions {
                w.put_thing(Thing::new(id, space, Kind::Thread { pick: None }, "Tins".into(), w.now))?;
            }
            Ok(())
        });
        there.unwrap();
        Self { luck: Luck(seed), store: Some(store), folder, sessions, forgot: vec![], began: Began::Person }
    }

    fn act(w: &mut Write, act: &Act) -> Result<()> {
        acts::perform(w, act, Who::Me, ThingId::new(), true, |_| true).map(drop)
    }

    fn step(&mut self) -> Step {
        match self.luck.to(40) {
            0 => Later,
            1 => Starts,
            _ => STEPS[self.luck.to(STEPS.len())],
        }
    }

    /// One step, as the person, a session, a night or another computer does it.
    fn does(&mut self, step: Step) -> Result<()> {
        let luck = &mut self.luck;
        let text = TEXTS[luck.to(TEXTS.len())].to_owned();
        let folder = [None, Some("/shop".to_owned())][luck.to(2)].clone();
        let session = self.sessions[luck.to(2)];
        let dice = [luck.to(1 << 20), luck.to(1 << 20), luck.to(1 << 20)];
        let until = [None, Some(4_000_000_000_000), Some(1)][luck.to(3)];
        let began = BEGAN[luck.to(BEGAN.len())];
        self.began = began;
        // Now and then the very sentence, so that it is theirs.
        let words = if luck.to(3) == 0 { text.clone() } else { "Go on with it".to_owned() };
        let store = self.store.as_mut().unwrap();
        let pick = |of: &[Memory], n: usize| (!of.is_empty()).then(|| of[dice[n] % of.len()].clone());
        let none = || Error::from(no(nova_model::NoCode::Missing, "Nothing to do it with."));
        let forgot = pick(&self.forgot, 0);
        let fails = dice[2] % 9 == 0;
        let mut forgets = None;
        let done = store.write(Keep::Soon, |w| {
            let there = w.all_memories()?;
            let new = |from| Memory::new(MemoryId::new(), text.clone(), folder.clone(), from, w.now);
            match step {
                Writes => Self::act(w, &Act::Remember { id: MemoryId::new(), text, folder, at: None })?,
                Rewords => {
                    let it = pick(&there, 0).ok_or_else(none)?;
                    Self::act(w, &Act::Remember { id: it.id, text, folder: it.folder, at: None })?;
                }
                Notes | NotesAgain => {
                    let near: Vec<_> =
                        there.into_iter().filter(|it| it.folder.is_none() || it.folder == folder).collect();
                    let old = if step == NotesAgain {
                        Some(pick(&near, 0).ok_or_else(none)?)
                    } else {
                        near.iter()
                            .find(|it| it.folder == folder && it.text.to_lowercase() == text.to_lowercase())
                            .cloned()
                    };
                    let me = begins(w, session, began, &words)?;
                    let (id, corrected) = (MemoryId::new(), dice[1] % 2 == 0);
                    let it = memory::New { id, text, folder, until, shows: None, corrected };
                    memory::remembers(w, &me, ThingId::new(), it, old.as_ref(), &near)?;
                }
                Waits => {
                    let instead = pick(&there, 0).filter(|it| it.counts()).map(|it| it.id);
                    let it = Memory { came: Came::Outside { what: "a page".into(), instead }, ..new(Some(session)) };
                    clash::keeps(w, it)?;
                }
                Keeps => {
                    let waits: Vec<_> = there.into_iter().filter(|it| !it.counts()).collect();
                    let it = pick(&waits, 0).ok_or_else(none)?;
                    let text = if dice[1] % 2 == 0 { it.text } else { text };
                    Self::act(w, &Act::Remember { id: it.id, text, folder: it.folder, at: None })?;
                }
                Drops => {
                    let it = pick(&there, 0).ok_or_else(none)?;
                    let me = begins(w, session, began, &words)?;
                    memory::forgets(w, &me, it)?;
                }
                Forgets => {
                    let it = pick(&there, 0).ok_or_else(none)?;
                    Self::act(w, &Act::Forget { id: it.id, at: None })?;
                    forgets = Some(it);
                }
                Lasts => Self::act(w, &Act::Lasts { id: pick(&there, 0).ok_or_else(none)?.id, until })?,
                Wakes => {
                    let sleeps: Vec<_> = there.into_iter().filter(|it| it.asleep.is_some()).collect();
                    Self::act(w, &Act::Wake { id: pick(&sleeps, 0).ok_or_else(none)?.id })?;
                }
                Clashes => {
                    let told = w.memories()?;
                    let (one, other) = pick(&told, 0).zip(pick(&told, 1)).ok_or_else(none)?;
                    let meet = one.folder == other.folder || one.folder.is_none() || other.folder.is_none();
                    let said_otherwise = one.id == other.id || !meet || clash::certain(w, &one, &other)?;
                    if said_otherwise || one.text.to_lowercase() == other.text.to_lowercase() {
                        return Err(none());
                    }
                    clash::wins(w, &one, &other)?;
                }
                Night => {
                    let mut asked = vec![];
                    for it in w.memories()? {
                        if !w.stays(&it)? {
                            asked.push(it);
                        }
                    }
                    asked.sort_by(|a, b| a.folder.cmp(&b.folder));
                    // Now and then it names one that may sleep: by luck alone that hardly ever comes.
                    let old = |it: &Memory| !it.outright() && w.now - it.changed > 8 * 24 * HOUR;
                    let sleeps = asked.iter().position(old).filter(|_| dice[1] % 2 == 0);
                    let sleeps = sleeps.map(|at| json!({"do": "sleep", "n": at + 1}));
                    // Whatever an agent may say.
                    let mut dice = Luck(dice[0] as u64);
                    let mut n = || dice.to(asked.len() + 2);
                    let steps: Vec<_> = (0..6)
                        .map(|_| match n() % 4 {
                            0 => json!({"do": "merge", "of": [n(), n(), n()], "says": text}),
                            1 => json!({"do": "merge", "of": [n(), n()], "says": text}),
                            2 => json!({"do": "replace", "n": n(), "by": n()}),
                            _ => json!({"do": if n() % 2 == 0 { "sleep" } else { "shorten" }, "n": n(), "says": text}),
                        })
                        .collect();
                    let steps: Vec<_> = sleeps.into_iter().chain(steps).collect();
                    night::cleans(w)?;
                    night::steps(w, &steps, &asked, &mut vec![])?;
                }
                Back | Again | BackAll => {
                    let of: Vec<_> = lines(w)?.into_iter().filter(|it| it.2 == (step == Again)).collect();
                    let (moment, n, _) = *of.get(dice[0] % of.len().max(1)).ok_or_else(none)?;
                    let line = (step != BackAll).then_some(n);
                    Self::act(w, &Act::TakeBackMoment { moment, line, again: step == Again })?;
                }
                Recalls => {
                    let it = forgot.clone().ok_or_else(none)?;
                    Self::act(w, &Act::Recall(Box::new(Memory { id: MemoryId::new(), ..it })))?;
                }
                Hears => {
                    let it = Memory { changed: w.now, ..Memory::new(MemoryId::new(), text, None, None, w.now) };
                    Self::act(w, &Act::Know(Box::new(it)))?;
                }
                HearsGone => {
                    let known: Vec<_> = there.into_iter().filter(|it| it.folder.is_none() && it.counts()).collect();
                    let it = pick(&known, 0).ok_or_else(none)?;
                    Self::act(w, &Act::Know(Box::new(it.forgotten(w.now + 1))))?;
                    forgets = Some(it);
                }
                Later | Starts => {}
            }
            // The computer is switched off before it is written.
            if fails { Err(no(nova_model::NoCode::Failed, "It fails.").into()) } else { Ok(()) }
        });
        done.map(|_| ())?;
        if let Some(it) = forgets {
            self.forgot.push(it);
        }
        if step == Later {
            AHEAD.fetch_add([HOUR, 2 * HOUR, 24 * HOUR, 8 * 24 * HOUR, 40 * 24 * HOUR][dice[0] % 5], SeqCst);
        }
        if step == Later || step == Starts {
            self.store = None;
            self.store = Some(Store::open(&self.folder.path().join("nova.db")).unwrap());
        }
        Ok(())
    }

    /// Everything that is written anywhere in the file, with what it stands in.
    fn file(&self) -> Vec<String> {
        let db = rusqlite::Connection::open(self.folder.path().join("nova.db")).unwrap();
        let sql = "SELECT json || ids || coalesce(was, '') || coalesce(after, '') FROM moment_lines
                   UNION ALL SELECT json FROM rows WHERE json LIKE '{\"memory\"%'";
        let mut all = db.prepare(sql).unwrap();
        all.query_map([], |r| r.get(0)).unwrap().map(|it| it.unwrap()).collect()
    }

    /// One step, and all that must hold after it. What is wrong, if anything.
    fn round(&mut self, step: Step) -> std::result::Result<bool, String> {
        let sessions = self.sessions;
        let read = |s: &mut Self| {
            tries(s.store.as_mut().unwrap(), |w| Ok((all(w)?, lines(w)?, w.all_memories()?, told(w, &sessions)?)))
                .unwrap()
        };
        let (before, had, stood, tells) = read(self);
        let did = self.does(step);
        let (after, has, stands, tell) = read(self);
        let (began, wrong) = (self.began, |what: &str| Err(format!("{what}\nbefore {before:#?}\nafter {after:#?}")));
        match did {
            Ok(()) => {}
            Err(Error::No(_)) => {
                return if before == after && had == has { Ok(false) } else { wrong("11: refused, and yet") };
            }
            Err(e) => return Err(format!("{e}")),
        }
        // 1. The words of the person.
        if matches!(step, Night | Hears | Later | Starts) {
            for it in before.iter().filter(|it| it.5 && it.4) {
                if !stays(it, &after) {
                    return wrong(&format!("1: the person said it: {it:?}"));
                }
            }
        }
        if matches!(step, Later | Starts) && before != after {
            return wrong("11: a start changed something");
        }
        // 9 and 10. What a session does with it.
        let gone: Vec<_> = before.iter().filter(|it| it.5 && it.4 && !stays(it, &after)).collect();
        let session = matches!(step, Notes | NotesAgain | Drops);
        if session && began != Began::Person && !gone.is_empty() {
            return wrong(&format!("9: {began:?}, and yet gone: {gone:?}"));
        }
        let new = &tell[..];
        let more = |tells: &[Kept], waits: bool| tells.iter().filter(|it| it.line.is_none() == waits).count();
        let by_session = |it: &&Is| {
            let over = |one: &Memory| one.over.as_ref().map(|over| over.text.clone());
            let took = |one: &Memory| {
                let was = stood.iter().find(|old| old.id == one.id).and_then(over);
                one.from.is_some() && over(one).as_ref() == Some(&it.0) && was != over(one)
            };
            step == Drops || stands.iter().any(took)
        };
        if (session || step == Clashes) && gone.iter().any(by_session) && more(new, false) == more(&tells, false) {
            return wrong(&format!("10: nobody told it: {gone:?}"));
        }
        let asks = |all: &[Is]| all.iter().filter(|it| it.6 || !it.4).count();
        if session && asks(&after) > asks(&before) && more(new, true) == more(&tells, true) {
            return wrong("10: it waits, and nobody told it");
        }
        for (moment, n, back) in &has {
            if new.iter().any(|it| it.line == Some((*moment, *n)) && it.back != *back) {
                return wrong(&format!("10: taken back is {back}, and its talk says otherwise"));
            }
        }
        // 4. Nothing twice.
        let mut once = BTreeSet::new();
        for it in &after {
            if !once.insert((it.0.to_lowercase(), &it.1, it.2, it.3, it.4)) {
                return wrong(&format!("4: twice: {it:?}"));
            }
        }
        // 5. No word of what is forgotten.
        if let Some(it) = self.forgot.last().filter(|_| matches!(step, Forgets | HearsGone)) {
            let id = it.id.0.to_string();
            let tells = |line: &String| line.contains(&id) && line.contains(&format!("\"{}\"", it.text));
            if let Some(line) = self.file().iter().find(|line| tells(line)) {
                return wrong(&format!("5: forgotten and yet there: {line}"));
            }
        }
        // 6. A line for each change, and 2: that one back and again.
        let new: Vec<_> = has.iter().filter(|it| !had.iter().any(|old| (old.0, old.1) == (it.0, it.1))).collect();
        let by_hand = matches!(
            step,
            Writes | Rewords | Notes | NotesAgain | Waits | Drops | Lasts | Wakes | Clashes | Night | Recalls | Keeps
        );
        let words = |all: &[Is]| all.iter().map(|it| (it.0.clone(), it.1.clone(), it.2, it.3)).collect::<Vec<_>>();
        if by_hand && words(&before) != words(&after) && new.is_empty() {
            return wrong("6: it changed without a line");
        }
        if by_hand && !new.is_empty() {
            let (back, again) = tries(self.store.as_mut().unwrap(), |w| {
                for (moment, n, _) in new.iter().rev() {
                    Self::act(w, &Act::TakeBackMoment { moment: *moment, line: Some(*n), again: false })?;
                }
                let back = all(w)?;
                for (moment, n, _) in &new {
                    Self::act(w, &Act::TakeBackMoment { moment: *moment, line: Some(*n), again: true })?;
                }
                Ok((back, all(w)?))
            })
            .map_err(|e| format!("2: it cannot be taken back: {e}\nbefore {before:#?}\nafter {after:#?}"))?;
            if back != before {
                return wrong(&format!("2: taken back it is {back:#?}"));
            }
            if again != after {
                return wrong(&format!("2: done again it is {again:#?}"));
            }
        }
        // 7. A night.
        if step == Night {
            // What ended long ago goes as well, and no agent was told that.
            let hears = |it: &Memory| it.counts() && !it.rests(nova_store::now());
            let told = |all: &[Memory]| all.iter().filter(|it| hears(it)).count();
            let other = stood
                .iter()
                .filter(|old| hears(old) && !stands.iter().any(|it| it.id == old.id && is(it) == is(old)))
                .count();
            // One that takes in others keeps its id and may have other words.
            if other > 2 * (told(&stood) / 5).max(1) {
                return wrong(&format!("7: {other} are other ones"));
            }
        }
        // 8. What waits.
        let waits = |all: &[Memory]| all.iter().filter(|it| !it.counts()).map(|it| it.id).collect::<BTreeSet<_>>();
        if !matches!(step, Keeps | Rewords | Back | BackAll | Again) {
            let kept = waits(&stood).iter().any(|id| stands.iter().any(|it| it.id == *id && it.counts()));
            if kept {
                return wrong("8: nobody kept it");
            }
        }
        Ok(true)
    }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

#[test]
fn whatever_happens_in_whichever_order_the_memory_keeps_its_rules() {
    let (rounds, steps) = (number("NOVA_STORM_ROUNDS").unwrap_or(40), number("NOVA_STORM_STEPS").unwrap_or(50));
    let seeds = number("NOVA_STORM_SEED").map_or(0..rounds, |seed| seed..seed + 1);
    let (mut all, mut did, mut wrongs) = (0, std::collections::BTreeMap::<String, [u32; 2]>::new(), vec![]);
    for seed in seeds {
        let mut storm = Storm::new(seed);
        let mut course = vec![];
        for n in 0..steps {
            let step = storm.step();
            course.push(step);
            all += 1;
            match storm.round(step) {
                Ok(done) => did.entry(format!("{step:?}")).or_default()[usize::from(!done)] += 1,
                Err(what) => {
                    let began = storm.began;
                    println!(
                        "NOVA_STORM_SEED={seed} {n} {step:?} {began:?} {}",
                        what.chars().take(900).collect::<String>()
                    );
                    wrongs.push(format!("NOVA_STORM_SEED={seed}, step {n} of {course:?}, {began:?}\n{what}"));
                    break;
                }
            }
        }
    }
    println!("{all} steps, done and refused: {did:?}");
    let first = wrongs.iter().min_by_key(|it| it.len());
    let kinds: Vec<_> =
        wrongs.iter().filter_map(|it| it.lines().nth(1)).map(|it| it.chars().take(60).collect::<String>()).collect();
    assert!(wrongs.is_empty(), "{} of them went wrong: {kinds:#?}\n{}", wrongs.len(), first.unwrap());
    // Each kind was done, and not only refused.
    assert!(rounds < 40 || steps < 50 || did.len() == 20 && did.values().all(|it| it[0] > 0), "{did:?}");
}
