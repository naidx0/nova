//! What Nova remembers of a folder, as it lies on the disk: all of it in `state.json`, and beside it what turns added since,
//! one line each. So a step of an agent writes itself and not everything.

use crate::{BACK, JOBS, Job, State, Step, git::no, repo::Moment};
use nova_model::{No, NoCode, RunId, ThingId};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{SeqAccess, Visitor},
};
use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File},
    io::{self, Write},
    ops::{Deref, DerefMut},
    path::Path,
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, No>;

const WHOLE: &str = "state.json";
const LINES: &str = "steps.jsonl";
/// The lines may take as much as the whole, and at least so many bytes.
const ROOM: u64 = 64 << 10;

/// What a turn adds. What somebody decides is none of these: that is written whole.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Note {
    /// The job without `raw`, and what lay there otherwise than before the job that is the last one until now.
    Begins(Job, BTreeMap<String, Option<String>>),
    Step(RunId, Step),
    Late(RunId),
    Ends(RunId, Moment),
}

/// The turns that are remembered, the oldest first. `Moment::raw` stands in `lays` for all of them, each name once: most
/// files lie there turn after turn as they did. In `state.json` each job has all of it, as every Nova wrote it.
#[derive(Default)]
pub(super) struct Jobs {
    all: Vec<Job>,
    lays: Lays,
}

impl Deref for Jobs {
    type Target = Vec<Job>;

    fn deref(&self) -> &Vec<Job> {
        &self.all
    }
}

impl DerefMut for Jobs {
    fn deref_mut(&mut self) -> &mut Vec<Job> {
        &mut self.all
    }
}

impl Jobs {
    pub fn begins(&mut self, mut job: Job) {
        job.lay = self.lays.note(&std::mem::take(&mut job.before.raw));
        self.all.push(job);
    }

    /// How all lay before a job.
    pub fn before(&self, job: &Job) -> Moment {
        Moment { raw: self.lays.of(job.lay), ..job.before.clone() }
    }

    /// Nobody asks any more how files lay before the oldest one.
    fn forgets(&mut self) {
        self.lays.forget(self.all.iter().map(|it| it.lay).min().unwrap_or(self.lays.last));
    }
}

impl Serialize for Jobs {
    fn serialize<S: Serializer>(&self, to: S) -> std::result::Result<S::Ok, S::Error> {
        to.collect_seq(self.all.iter().map(|job| Job { before: self.before(job), ..job.clone() }))
    }
}

impl<'de> Deserialize<'de> for Jobs {
    fn deserialize<D: Deserializer<'de>>(from: D) -> std::result::Result<Self, D::Error> {
        struct Each;
        impl<'de> Visitor<'de> for Each {
            type Value = Jobs;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("jobs")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> std::result::Result<Jobs, A::Error> {
                let mut jobs = Jobs::default();
                while let Some(mut job) = from.next_element::<Job>()? {
                    job.after.iter_mut().for_each(|it| it.raw.clear());
                    jobs.begins(job);
                }
                Ok(jobs)
            }
        }
        from.deserialize_seq(Each)
    }
}

#[derive(Default)]
struct Lays {
    /// The last one that was noted.
    last: u32,
    /// From which one on a file lay there so, the oldest first. Nothing: git keeps it as it lies there, or it is gone.
    files: BTreeMap<String, Vec<(u32, Option<String>)>>,
}

impl Lays {
    /// Gives the number under which `of` finds all of it again.
    fn note(&mut self, raw: &BTreeMap<String, String>) -> u32 {
        let next = self.last + 1;
        for (path, id) in other(&self.of(self.last), raw) {
            self.files.entry(path).or_default().push((next, id));
            self.last = next;
        }
        self.last
    }

    fn of(&self, lay: u32) -> BTreeMap<String, String> {
        let then = |all: &[(u32, Option<String>)]| all.iter().rfind(|it| it.0 <= lay)?.1.clone();
        self.files.iter().filter_map(|(path, all)| Some((path.clone(), then(all)?))).collect()
    }

    fn forget(&mut self, before: u32) {
        self.files.retain(|_, all| {
            let first = all.iter().rposition(|it| it.0 <= before).unwrap_or(0);
            all.drain(..first);
            all.len() > 1 || all[0].1.is_some()
        });
    }
}

/// What is another in `now` than in `was`, or is not there any more.
fn other(was: &BTreeMap<String, String>, now: &BTreeMap<String, String>) -> BTreeMap<String, Option<String>> {
    let gone = was.keys().filter(|it| !now.contains_key(*it)).map(|it| (it.clone(), None));
    let new = now.iter().filter(|it| was.get(it.0) != Some(it.1)).map(|it| (it.0.clone(), Some(it.1.clone())));
    gone.chain(new).collect()
}

#[derive(Serialize, Deserialize)]
struct Line<N> {
    /// `State::whole` of what it comes after.
    after: Uuid,
    note: N,
}

/// How far what is remembered lies on the disk.
#[derive(Default)]
pub struct Pen {
    /// The whole was written by this program, and lines may follow it.
    follows: bool,
    whole: u64,
    lines: u64,
}

impl State {
    /// What lies there. A whole that cannot be read is put aside: what was decided is lost, no work is.
    pub fn read(own: &Path) -> Self {
        let at = own.join(WHOLE);
        let mut state: Self = match fs::read(&at).map(|it| serde_json::from_slice(&it)) {
            Ok(Ok(state)) => state,
            Ok(Err(_)) => {
                let _ = fs::rename(&at, own.join(crate::BROKEN));
                return Self::default();
            }
            Err(_) => return Self::default(),
        };
        // Up to the first that is not whole, or that came after another state. What follows it may need it.
        for line in fs::read(own.join(LINES)).unwrap_or_default().split(|it| *it == b'\n') {
            match serde_json::from_slice::<Line<Note>>(line) {
                Ok(it) if it.after == state.whole => state.adds(it.note),
                _ => break,
            }
        }
        state
    }

    /// All as it lies there before a turn.
    pub fn begins(&self, thing: ThingId, run: RunId, mut before: Moment) -> Note {
        let raw = other(&self.last_lay(), &std::mem::take(&mut before.raw));
        Note::Begins(Job { run, thing, before, lay: 0, after: None, steps: vec![], late: false }, raw)
    }

    /// And after it. How files lay then nobody asks.
    pub fn ends(run: RunId, after: Moment) -> Note {
        Note::Ends(run, Moment { raw: BTreeMap::new(), ..after })
    }

    fn last_lay(&self) -> BTreeMap<String, String> {
        self.jobs.last().map(|it| self.jobs.lays.of(it.lay)).unwrap_or_default()
    }

    pub fn adds(&mut self, note: Note) {
        match note {
            Note::Begins(mut job, other) => {
                job.before.raw = self.last_lay();
                for (path, id) in other {
                    match id {
                        Some(id) => drop(job.before.raw.insert(path, id)),
                        None => drop(job.before.raw.remove(&path)),
                    }
                }
                self.missed.retain(|other| *other != job.thing);
                self.jobs.begins(job);
                let many = self.jobs.len().saturating_sub(JOBS);
                self.jobs.drain(..many);
                self.jobs.forgets();
            }
            Note::Step(run, step) => {
                self.jobs.iter_mut().rfind(|it| it.run == run).into_iter().for_each(|it| it.steps.push(step.clone()));
            }
            Note::Late(run) => self.jobs.iter_mut().filter(|it| it.run == run).for_each(|it| it.late = true),
            Note::Ends(run, after) => {
                let Some(at) = self.jobs.iter().rposition(|it| it.run == run) else { return };
                let job = &mut self.jobs[at];
                let same = job.before.tree == after.tree && job.before.large == after.large;
                if same && !after.made && (job.late || job.steps.is_empty()) {
                    let job = self.jobs.remove(at);
                    self.missed.extend(job.late.then_some(job.thing));
                } else {
                    job.after = Some(after);
                }
            }
        }
    }

    /// Writes all of it. With it the lines from before are of another state, and nobody counts them.
    pub fn write(&mut self, own: &Path, pen: &mut Pen) -> Result<()> {
        let many = self.undo.len().saturating_sub(BACK);
        self.undo.drain(..many);
        self.jobs.forgets();
        let was = std::mem::replace(&mut self.whole, Uuid::now_v7());
        let part = own.join("state.part");
        let write = || {
            let all = serde_json::to_vec(self)?;
            let mut to = File::create(&part)?;
            to.write_all(&all)?;
            to.sync_all()?;
            drop(to);
            fs::rename(&part, own.join(WHOLE))?;
            Ok(all.len() as u64)
        };
        let done: io::Result<u64> = write();
        *pen = Pen::default();
        match done {
            Ok(whole) => {
                let at = own.join(LINES);
                let gone = fs::remove_file(&at).is_ok() || !at.exists();
                *pen = Pen { follows: gone, whole, lines: 0 };
                Ok(())
            }
            Err(e) => {
                self.whole = was;
                no(NoCode::Failed, format!("Nova could not write down what changed: {e}"))
            }
        }
    }

    /// Adds these and writes only them. `sure`: a power cut cannot undo it.
    pub fn note(&mut self, own: &Path, pen: &mut Pen, notes: Vec<Note>, sure: bool) -> Result<()> {
        let mut lines = vec![];
        let told = notes.iter().try_for_each(|note| {
            serde_json::to_writer(&mut lines, &Line { after: self.whole, note })?;
            lines.write_all(b"\n")
        });
        notes.into_iter().for_each(|it| self.adds(it));
        if lines.is_empty() {
            return Ok(());
        }
        let more = pen.lines + lines.len() as u64;
        if !pen.follows || more > pen.whole.max(ROOM) {
            return self.write(own, pen);
        }
        let add = || {
            told?;
            let mut to = File::options().create(true).append(true).open(own.join(LINES))?;
            to.write_all(&lines)?;
            if sure { to.sync_data() } else { Ok(()) }
        };
        let done: io::Result<()> = add();
        if done.is_err() {
            // Half a line may stand there now. Nothing can follow that, so all of it is written anew.
            return self.write(own, pen);
        }
        pen.lines = more;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Book, Shelf, Tools, find};
    use nova_model::changes::{Span, What};
    use std::{path::PathBuf, process::Command, sync::Arc};

    /// All of it but the names that it gets anew each time.
    fn all(state: &State) -> String {
        let [whole, parts] = [state.whole, state.stage].map(|it| it.to_string());
        serde_json::to_string(state).unwrap().replace(&whole, "").replace(&parts, "")
    }

    fn moment(tree: usize) -> Moment {
        Moment { tree: format!("tree {tree}"), at: tree as i64, ..Moment::default() }
    }

    fn begins(run: RunId, thing: ThingId, tree: usize) -> Note {
        State::default().begins(thing, run, moment(tree))
    }

    fn step(run: RunId, n: usize) -> Note {
        let why = format!("Why number {n}, \"with\" signs\nand a second line é");
        Note::Step(run, Step { item: None, at: n as i64, path: format!("f{n}.ts"), was: None, is: None, why })
    }

    /// A state that was written whole, then some turns. With each what is remembered after it.
    fn turns(own: &Path) -> (State, Pen, Vec<String>) {
        let (mut state, mut pen) = (State::default(), Pen::default());
        state.kept.insert("a part".into(), Some(vec![1, 2]));
        state.write(own, &mut pen).unwrap();
        let mut then = vec![all(&state)];
        let things = [ThingId::new(), ThingId::new()];
        for n in 0..4 {
            let (run, thing) = (RunId::new(), things[n % 2]);
            // The second is late and changes nothing, and is missed. The third is not late, and is forgotten.
            let mut notes = vec![begins(run, thing, n * 10)];
            notes.extend((0..3).filter(|_| n % 3 == 0).map(|it| step(run, it)));
            notes.extend((n == 1).then_some(Note::Late(run)));
            notes.push(Note::Ends(run, moment(n * 10 + usize::from(n % 3 == 0))));
            for note in notes {
                state.note(own, &mut pen, vec![note], false).unwrap();
                then.push(all(&state));
            }
        }
        (state, pen, then)
    }

    #[test]
    fn lines_that_were_cut_off_anywhere_give_a_state_that_there_was() {
        let own = tempfile::tempdir().unwrap();
        let (_, _, then) = turns(own.path());
        assert!(then[0].contains("a part"));
        let at = own.path().join(LINES);
        let lines = fs::read(&at).unwrap();
        assert_eq!(lines.iter().filter(|it| **it == b'\n').count(), then.len() - 1, "each is a line of its own");
        for cut in 0..=lines.len() {
            // One that has all but its end is one.
            let many =
                lines[..cut].iter().filter(|it| **it == b'\n').count() + usize::from(lines.get(cut) == Some(&b'\n'));
            fs::write(&at, &lines[..cut]).unwrap();
            assert_eq!(all(&State::read(own.path())), then[many], "cut at {cut}");
            // What a disk can leave after a power cut.
            fs::write(&at, [&lines[..cut], &[0; 700]].concat()).unwrap();
            let zeros = all(&State::read(own.path()));
            assert!(zeros == then[many] || many > 0 && zeros == then[many - 1], "zeros from {cut} on");
        }
        // A piece in the middle never came to the disk, and what was written after it did.
        let ends: Vec<_> = lines.iter().enumerate().filter(|it| *it.1 == b'\n').map(|it| it.0).collect();
        for (n, two) in ends.windows(2).enumerate() {
            let mut lines = lines.clone();
            lines[two[0] + 1..two[1]].fill(0);
            fs::write(&at, lines).unwrap();
            assert_eq!(all(&State::read(own.path())), then[n + 1], "line {n} of zeros");
        }
    }

    #[test]
    fn what_comes_after_a_cut_is_not_lost_with_it() {
        let own = tempfile::tempdir().unwrap();
        turns(own.path());
        let at = own.path().join(LINES);
        let lines = fs::read(&at).unwrap();
        fs::write(&at, &lines[..lines.len() - 9]).unwrap();
        let (mut state, mut pen, run) = (State::read(own.path()), Pen::default(), RunId::new());
        for note in [begins(run, ThingId::new(), 90), step(run, 1), step(run, 2)] {
            state.note(own.path(), &mut pen, vec![note], false).unwrap();
            assert_eq!(all(&State::read(own.path())), all(&state));
        }
    }

    /// The new whole stands there, and the old lines were not taken away yet.
    #[test]
    fn lines_from_before_the_whole_are_not_told_twice() {
        let own = tempfile::tempdir().unwrap();
        let (mut state, mut pen, _) = turns(own.path());
        let at = own.path().join(LINES);
        let lines = fs::read(&at).unwrap();
        state.kept.insert("another".into(), None);
        state.write(own.path(), &mut pen).unwrap();
        fs::write(&at, &lines).unwrap();
        assert_eq!(all(&State::read(own.path())), all(&state));
        // A Nova of before reads the whole alone, and writes one without its name.
        let mut old = serde_json::to_value(&state).unwrap();
        old.as_object_mut().unwrap().remove("whole");
        old["turn"] = 77.into();
        fs::write(own.path().join(WHOLE), serde_json::to_vec(&old).unwrap()).unwrap();
        let newer = State::read(own.path());
        assert_eq!((newer.turn, newer.jobs.len()), (77, state.jobs.len()));
        assert_eq!(newer.jobs.iter().map(|it| it.steps.len()).sum::<usize>(), 6);
    }

    /// How Nova 0.0.10 reads `state.json`. What it needs has to stand there, in this form.
    #[derive(Debug, PartialEq, Deserialize)]
    struct Old {
        turn: u64,
        jobs: Vec<OldJob>,
        missed: Vec<ThingId>,
        kept: BTreeMap<String, Option<Vec<u32>>>,
        done: BTreeMap<String, Option<Vec<u32>>>,
    }

    #[derive(Debug, PartialEq, Deserialize)]
    struct OldJob {
        run: RunId,
        thing: ThingId,
        before: OldMoment,
        after: Option<OldMoment>,
        steps: Vec<OldStep>,
    }

    #[derive(Debug, PartialEq, Deserialize)]
    struct OldMoment {
        tree: String,
        head: Option<String>,
        at: i64,
        raw: BTreeMap<String, String>,
        large: BTreeMap<String, (u64, i64)>,
        locked: Vec<String>,
    }

    #[derive(Debug, PartialEq, Deserialize)]
    struct OldStep {
        at: i64,
        path: String,
        was: Option<String>,
        is: Option<String>,
        why: String,
    }

    /// `state-0.0.10.json` was written by that Nova: 12 new files with line ends of both kinds, 4 turns, one part kept.
    #[test]
    fn a_nova_of_0_0_10_and_this_one_read_what_the_other_wrote() {
        let was = include_bytes!("../tests/pretend/state-0.0.10.json");
        let old: Old = serde_json::from_slice(was).unwrap();
        assert!(old.jobs.len() == 4 && old.jobs.iter().all(|it| it.before.raw.len() >= 12) && old.kept.len() == 1);
        let own = tempfile::tempdir().unwrap();
        fs::write(own.path().join(WHOLE), was).unwrap();
        let (mut state, mut pen) = (State::read(own.path()), Pen::default());
        // How files lay after a turn no Nova ever asked.
        let bare = |mut all: Old| {
            all.jobs.iter_mut().filter_map(|it| it.after.as_mut()).for_each(|it| it.raw.clear());
            all
        };
        let of = |own: &Path| bare(serde_json::from_slice(&fs::read(own.join(WHOLE)).unwrap()).unwrap());
        let known = bare(old);
        for _ in 0..2 {
            state.write(own.path(), &mut pen).unwrap();
            assert_eq!(of(own.path()), known);
            state = State::read(own.path());
        }
        // And how they lay before one that was a line at first: one is another now, one is gone, one is new.
        let mut raw = known.jobs[3].before.raw.clone();
        let names: Vec<_> = raw.keys().take(2).cloned().collect();
        raw.insert(names[0].clone(), "another".into());
        raw.remove(&names[1]);
        raw.insert("new.ts".into(), "new".into());
        state.write(own.path(), &mut pen).unwrap();
        let begins = state.begins(ThingId::new(), RunId::new(), Moment { raw: raw.clone(), ..moment(1) });
        state.note(own.path(), &mut pen, vec![begins], true).unwrap();
        let mut again = State::read(own.path());
        again.write(own.path(), &mut Pen::default()).unwrap();
        assert_eq!(of(own.path()).jobs[4].before.raw, raw);
        assert_eq!(of(own.path()).jobs[..4], known.jobs[..]);
    }

    /// Only the last hundred turns are remembered, and so how files lay before them.
    #[test]
    fn how_files_lay_before_the_oldest_turn_is_forgotten() {
        let (mut state, thing) = (State::default(), ThingId::new());
        for n in 0..3 * JOBS {
            let raw = [("always.ts".into(), format!("{n}")), (format!("once{n}.ts"), "1".into())].into();
            let begins = state.begins(thing, RunId::new(), Moment { raw, ..moment(n) });
            state.adds(begins);
        }
        let lays = &state.jobs.lays;
        assert_eq!((lays.files.len(), lays.files["always.ts"].len()), (1 + JOBS, JOBS));
        let oldest = state.jobs.before(&state.jobs[0]).raw;
        assert_eq!(oldest["always.ts"], format!("{}", 2 * JOBS));
        assert_eq!(oldest.len(), 2);
    }

    /// However long a day is, all that is written is about as much as what was told.
    #[test]
    fn many_turns_write_about_what_they_say() {
        let own = tempfile::tempdir().unwrap();
        let (mut state, mut pen, thing) = (State::default(), Pen::default(), ThingId::new());
        state.write(own.path(), &mut pen).unwrap();
        let (mut said, mut wrote, mut had) = (0, 0, 0);
        for turn in 0..120 {
            let run = RunId::new();
            let steps = (0..20).map(|n| step(run, n));
            for note in [begins(run, thing, turn)].into_iter().chain(steps).chain([Note::Ends(run, moment(turn + 1))]) {
                said += serde_json::to_vec(&note).unwrap().len() as u64;
                state.note(own.path(), &mut pen, vec![note], false).unwrap();
                let size = |name| fs::metadata(own.path().join(name)).map_or(0, |it| it.len());
                let lines = size(LINES);
                wrote += if lines > had { lines - had } else { size(WHOLE) };
                had = lines;
                assert!(lines <= size(WHOLE).max(ROOM), "{lines} bytes of lines");
            }
        }
        assert!(wrote < 4 * said, "{wrote} bytes were written for {said}");
        assert_eq!(all(&State::read(own.path())), all(&state));
    }

    /// The disk is full in the middle of a line, and then also for the whole.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_is_said_and_the_next_write_makes_it_whole() {
        let own = tempfile::tempdir().unwrap();
        let (mut state, mut pen, _) = turns(own.path());
        let (at, part, run) = (own.path().join(LINES), own.path().join("state.part"), RunId::new());
        let full = |at: &Path| {
            let _ = fs::remove_file(at);
            std::os::unix::fs::symlink("/dev/full", at).unwrap();
        };
        full(&at);
        full(&part);
        let no = state.note(own.path(), &mut pen, vec![begins(run, ThingId::new(), 90)], true).unwrap_err();
        assert!(no.words.starts_with("Nova could not write down what changed: "), "{}", no.words);
        // There is room for lines again, but one of them is missing: they alone would not do.
        fs::remove_file(&at).unwrap();
        state.note(own.path(), &mut pen, vec![step(run, 1)], false).unwrap_err();
        fs::remove_file(&part).unwrap();
        state.note(own.path(), &mut pen, vec![step(run, 2)], false).unwrap();
        assert_eq!(all(&State::read(own.path())), all(&state));
        // Only the lines are full: the whole takes their place, and nobody hears of it.
        full(&at);
        state.note(own.path(), &mut pen, vec![step(run, 3)], false).unwrap();
        assert_eq!(all(&State::read(own.path())), all(&state));
    }

    struct Luck(u64);

    impl Luck {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    fn git(folder: &Path, args: &[&str]) {
        let who = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "-c", "core.autocrlf=false"];
        let said = Command::new(find("git").unwrap()).current_dir(folder).args(who).args(args).output().unwrap();
        assert!(said.status.success(), "{args:?}: {}", String::from_utf8_lossy(&said.stderr));
    }

    struct Storm {
        room: PathBuf,
        root: PathBuf,
        shelf: Shelf,
        luck: Luck,
        things: [ThingId; 2],
        runs: Vec<RunId>,
        done: Vec<&'static str>,
    }

    impl Storm {
        fn opens(&mut self) {
            self.shelf = Shelf::new(self.room.join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        }

        fn book(&self) -> Arc<Book> {
            self.shelf.book(&self.root).unwrap()
        }

        fn edits(&mut self, folder: &Path) -> PathBuf {
            let at = folder.join(format!("f{}.txt", self.luck.below(5)));
            let word = format!("line {}\n", self.luck.below(1_000_000));
            let had = fs::read_to_string(&at).unwrap_or_default();
            fs::write(&at, if self.luck.below(2) == 0 { had + &word } else { word + &had }).unwrap();
            at
        }

        /// What a person or an agent does next. Much of it is refused, and that has to be remembered as well.
        fn goes_on(&mut self) {
            let (book, thing) = (self.book(), self.things[self.luck.below(2)]);
            let run = self.runs.get(self.luck.below(self.runs.len())).copied();
            let copy = self.room.join("copy");
            let what = |luck: &mut Luck| {
                let look = book.look(thing, Span::Folder, "").unwrap();
                let file = look.files.get(luck.below(look.files.len()))?;
                let part = file.parts.get(luck.below(file.parts.len()))?;
                Some(What { path: file.path.clone(), ids: vec![part.id.clone()], lines: None })
            };
            let name = match (self.luck.below(14), run) {
                (0 | 1, _) if self.runs.len() < 3 => {
                    let run = RunId::new();
                    self.runs.push(run);
                    book.begins(thing, run).unwrap();
                    "begin"
                }
                (2..5, Some(run)) => {
                    let at = self.edits(&self.root.clone());
                    // Sometimes it does not say which file.
                    let path = (self.luck.below(4) > 0).then_some(&*at);
                    book.step(run, None, path, "Because.").unwrap();
                    "step"
                }
                (5, Some(run)) => {
                    book.late(run);
                    "late"
                }
                (6 | 7, Some(run)) => {
                    self.runs.retain(|it| *it != run);
                    book.ends(run).unwrap();
                    "end"
                }
                (8, _) => {
                    let kept = self.luck.below(4) > 0;
                    what(&mut self.luck).into_iter().for_each(|it| drop(book.keep(thing, Span::Folder, &it, kept)));
                    "keep"
                }
                (9, _) => {
                    what(&mut self.luck).into_iter().for_each(|it| drop(book.put_back(thing, Span::Folder, &it)));
                    "drop"
                }
                (10, _) => {
                    let _ = book.undo();
                    "undo"
                }
                (11, _) => {
                    let look = book.look(thing, Span::Folder, "").unwrap();
                    let _ = match self.luck.below(2) {
                        0 => book.commit(thing, Span::Folder, "Some", look.kept),
                        _ => book.commit_all(thing, Span::Folder, "All", &look.id),
                    };
                    "commit"
                }
                (12, _) => {
                    if !copy.exists() {
                        self.shelf.copy(&self.root, &copy).unwrap();
                        "copy"
                    } else {
                        self.edits(&copy);
                        let _ = self.shelf.take(&copy, thing, "one");
                        if self.luck.below(2) == 0 {
                            let _ = self.shelf.gives_back(&self.root, &copy, thing, "one");
                        }
                        "join"
                    }
                }
                _ => {
                    self.opens();
                    "start"
                }
            };
            self.done.push(name);
        }

        /// The Nova of before wrote all of it each time: just what is in memory. So this is what has to come back.
        fn same(&self) {
            let copy = self.room.join("copy");
            for root in [&self.root, &copy].into_iter().filter(|it| it.exists()) {
                let book = self.shelf.book(root).unwrap();
                let it = book.inner();
                assert_eq!(all(&State::read(&it.repo.own)), all(&it.state), "{:?}", self.done);
            }
        }
    }

    #[test]
    fn whatever_is_done_in_whatever_order_all_of_it_is_there_after_a_start() {
        let seeds = std::env::var("NOVA_SEED").ok().and_then(|it| it.parse().ok()).map_or(1..7, |it| it..it + 1);
        for seed in seeds {
            let room = tempfile::tempdir().unwrap();
            let root = room.path().join("shop");
            fs::create_dir(&root).unwrap();
            (0..3).for_each(|n| fs::write(root.join(format!("f{n}.txt")), "one\ntwo\nthree\n".repeat(9)).unwrap());
            git(&root, &["init", "-q", "-b", "main"]);
            git(&root, &["config", "user.name", "Kim"]);
            git(&root, &["config", "user.email", "kim@example.com"]);
            git(&root, &["config", "core.autocrlf", "false"]);
            git(&root, &["add", "-A"]);
            git(&root, &["commit", "-qm", "First"]);
            let mut it = Storm {
                room: room.path().to_owned(),
                root,
                shelf: Shelf::new(room.path().join("nova"), || None),
                luck: Luck(u64::wrapping_mul(seed, 0x9e37_79b9_7f4a_7c15) | 1),
                things: [ThingId::new(), ThingId::new()],
                runs: vec![],
                done: vec![],
            };
            it.opens();
            for _ in 0..60 {
                it.goes_on();
                it.same();
            }
        }
    }
}
