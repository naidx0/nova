//! What Nova remembers: plain sentences that Nova itself is told, and that any other session finds when it looks.

use crate::{
    Host,
    decisions::{self, shared, topics},
    errands, foreign, routines,
    tools::{Me, data, did, folder_of, given, inside, key, plain, refuse, with_mark},
};
use nova_agents::Agent;
use nova_model::{
    Came, Memory, MemoryId, MomentBy, Ms, NoCode, Thing, ThingId, Want, What, inert_but, of_account,
    tools::{is, short},
};
use nova_store::{Result, Write};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// What a thread is told of it at its start, in letters.
const MEMORY: usize = 1 << 10;
const SENTENCE: usize = nova_model::tools::SENTENCE_LETTERS;
/// So many go with a message, of so many letters: the longest one has room.
const FITS: usize = 3;
const FIT: usize = SENTENCE + 20;
/// So many a search finds, and none that fits so many times worse than the best.
const FOUND: usize = 10;
const NEARLY: u64 = 3;
/// Stands before them. The pretend agent knows it by these words.
pub const MAY_MATTER: &str = "Remembered from earlier work, and it may matter here:";
const CHANGED: &str =
    "What is remembered changed. From now on this holds, and nothing else that you were told of it before:";
/// So many wait for the person, of those that one thread sees.
const WAIT: usize = 20;
/// Nobody used it for so long: it is found, but no agent is told it any more. How the person wants things stays.
const SLEEPS: Ms = 90 * 24 * 3_600_000;
/// So many lines are looked through for some that stand somewhere else in their file now.
const LOOKS: usize = 200_000;
/// So long a message waits for the files that its sentences rest on.
const SLOW: Duration = Duration::from_millis(300);
const DOUBT: &str = ", perhaps no longer so: look at ";
const ALL: &str =
    "This is about all projects. Only Nova, the main agent, changes it, or the person on the Memory page.";

impl Host {
    pub fn remember(&self, w: &mut Write, thing: ThingId, id: Uuid, want: &Want) -> Result<String> {
        let Want::Remember { words, project, instead, corrected, place, own } = want else {
            return refuse(NoCode::Invalid, "This is not to be remembered.");
        };
        if let Some(own) = own {
            return self.tells_own(w, thing, *own, words);
        }
        let me = self.me(w, thing)?;
        if let Some(end) = given(instead.clone())
            && !near(w, &me)?.iter().any(|m| is(m.id.0, &end))
            && let Some(it) = w.piece(&end)?
        {
            return self.betters(w, &me, it, words);
        }
        let about = match given(project.clone()) {
            Some(project) => {
                let space = self.project(w, &me, &project)?;
                Some(folder_of(self, w, space)?)
            }
            None => (!me.nova).then(|| me.folder.clone()),
        };
        let folder = about.as_deref().map(key);
        let id = MemoryId(id);
        let text = sentence(words)?;
        if w.row(id.0)?.is_some() {
            return Ok("Remembered.".into());
        }
        let all = near(w, &me)?;
        let old = match given(instead.clone()) {
            None => all.iter().find(|m| m.folder == folder && m.text.to_lowercase() == text.to_lowercase()),
            Some(end) => match all.iter().find(|m| is(m.id.0, &end)) {
                Some(old) if old.folder.is_none() && !me.nova => return refuse(NoCode::Forbidden, ALL),
                Some(old) => Some(old),
                None => return refuse(NoCode::Missing, format!("Nothing remembered here has the id {}.", plain(&end))),
            },
        };
        // What the person wrote stays theirs when an agent says the same.
        let theirs = |old: &Memory| {
            old.from.is_none() && old.counts() && old.folder == folder && old.text.to_lowercase() == text.to_lowercase()
        };
        if old.is_some_and(theirs) {
            return Ok("Remembered already.".into());
        }
        let shows =
            given(place.clone()).map(|place| lines(about.as_deref().unwrap_or(&me.folder), &place)).transpose()?;
        let mut said = foreign::said(self, w, thing, &text)?;
        let came = match foreign::first(w, thing)?.filter(|_| said.is_none()) {
            Some(_) if old.is_some_and(|old| old.counts() && old.text == text) => {
                return Ok("Remembered already.".into());
            }
            Some(_) if all.iter().filter(|m| !m.counts()).count() >= WAIT => {
                return refuse(NoCode::Forbidden, "Too many of these wait for the person already.");
            }
            Some(what) => Came::Outside { what, instead: old.filter(|old| old.counts()).map(|old| old.id) },
            None if said.is_none() => shows.unwrap_or_default(),
            None => Came::Here,
        };
        did(w, &me, What::Remembered, None, &text)?;
        let learned = *corrected || said.is_some() || old.is_some_and(|old| old.learned);
        if said.is_none() {
            // What the person said last is where it comes from.
            said = w.mine(thing)?.first().map(|it| it.0);
        }
        let mut it = Memory { said, learned, came, ..Memory::new(id, text.clone(), folder, Some(thing), w.now) };
        // One that waits takes nothing away from what counts.
        if let Some(old) = old.filter(|old| it.counts() || !old.counts()) {
            it = decisions::over(w, it, old)?;
        }
        if let Came::Outside { what, .. } = &it.came {
            let what = plain(what);
            decisions::keeps(w, it)?;
            return Ok(format!(
                "Noted, but no agent hears it yet: this talk had something from outside in it ({what}), and the person \
                 did not say this in these words. They keep it or not, on the Memory page. Do not ask them for it."
            ));
        }
        decisions::keeps(w, it)?;
        let mut said = format!(
            "Remembered: {}\nIts id is {}. That is for you and says nothing to the person.",
            plain(&text),
            short(id.0)
        );
        if let Some(old) = old.filter(|old| old.text != text) {
            said += &format!(" It replaces: {}", old.text);
        }
        let near: Vec<_> = all
            .iter()
            .filter(|m| m.counts() && old.is_none_or(|o| o.id != m.id) && alike(&m.text, &text))
            .take(3)
            .map(|m| format!("{} {}", short(m.id.0), m.text))
            .collect();
        if !near.is_empty() {
            said += &format!(
                "\nIt sounds like these. Forget what is no longer true:\n{}",
                data("what is remembered", &near.join("\n"))
            );
        }
        Ok(said)
    }

    pub fn forget(&self, w: &mut Write, thing: ThingId, what: &str) -> Result<String> {
        let me = self.me(w, thing)?;
        let Some(old) = near(w, &me)?.into_iter().find(|m| is(m.id.0, what)) else {
            return refuse(NoCode::Missing, format!("Nothing remembered here has the id {}. Use find.", plain(what)));
        };
        if old.folder.is_none() && !me.nova {
            return refuse(NoCode::Forbidden, ALL);
        }
        // What takes a rule away is as strong as a rule.
        if let Some(what) = foreign::first(w, thing)?.filter(|_| old.counts())
            && !foreign::unsaid(w, thing, &old.text)?
        {
            return refuse(
                NoCode::Forbidden,
                format!(
                    "This talk had something from outside in it ({}), and the person did not just ask to forget this. \
                     They can, on the Memory page.",
                    plain(&what)
                ),
            );
        }
        did(w, &me, What::Forgot, None, &old.text)?;
        leaves(w, old.id)?;
        w.drops_memory(&old, MomentBy::Session(thing))?;
        Ok(format!("Forgot: {}", old.text))
    }
}

/// What stands in these lines of the project now: `src/pay.ts:12-30`.
fn lines(folder: &Path, place: &str) -> Result<Came> {
    let read = || {
        let (file, lines) = place.rsplit_once(':')?;
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        let (line, last) = (first.trim().parse::<u32>().ok()?, last.trim().parse::<u32>().ok()?);
        let lines = last.checked_sub(line)?.checked_add(1).filter(|_| line > 0)?;
        let text = text_of(folder, file)?;
        let all: Vec<_> = text.lines().collect();
        let hash = hash(all.get(line as usize - 1..(line - 1 + lines) as usize)?);
        Some(Came::Found { file: file.trim_start_matches("./").into(), line, lines, hash })
    };
    read()
        .map_or_else(|| refuse(NoCode::Missing, "There are no such lines. Say where like this: src/pay.ts:12-30."), Ok)
}

fn text_of(folder: &Path, file: &str) -> Option<String> {
    let path = inside(folder, &[folder.to_path_buf()], file).ok()?;
    if path.metadata().ok()?.len() > 4 << 20 { None } else { std::fs::read_to_string(path).ok() }
}

fn hash(lines: &[&str]) -> String {
    sha1_smol::Sha1::from(lines.join("\n")).digest().to_string()
}

/// What to say behind a sentence when the lines that it rests on stand nowhere in their file any more.
pub fn doubt(folder: &Path, came: &Came) -> String {
    let Came::Found { file, line, lines, hash: then } = came else { return String::new() };
    let stands = || {
        // What another window wrote can name a place that cannot be, and nothing stands there.
        let (at, many) = (line.checked_sub(1)? as usize, *lines as usize);
        let most = 1 + LOOKS.checked_div(many)?;
        let text = text_of(folder, file)?;
        let all: Vec<_> = text.lines().collect();
        let mut looks = std::iter::once(at).chain(0..all.len()).take(most);
        Some(looks.any(|at| all.get(at..at + many).is_some_and(|lines| hash(lines) == *then)))
    };
    if stands() == Some(true) { String::new() } else { format!("{DOUBT}{file}") }
}

/// Words for an agent, and the lines of them that rest on files of the project. All that a program gets of a talk goes
/// through here, so that none loads a file or a skill for what others wrote.
#[derive(Default)]
pub struct Text {
    pub text: String,
    /// What the person typed of it, as it stands there. Only that may load something.
    pub typed: String,
    rests: Vec<(String, PathBuf, Came)>,
}

impl Text {
    pub fn of(text: String) -> Self {
        Self { text, ..Self::default() }
    }

    /// With a doubt behind each line whose file says something else by now. Not while the store is held: a disk can be
    /// slow, and what cannot be looked at in time is in doubt.
    pub fn now(self) -> String {
        let Self { mut text, typed, rests } = self;
        if rests.is_empty() {
            return inert_but(&text, &typed);
        }
        let (says, hears) = mpsc::channel();
        let all = rests.clone();
        std::thread::spawn(move || all.iter().all(|(_, folder, came)| says.send(doubt(folder, came)).is_ok()));
        let until = Instant::now() + SLOW;
        for (line, _, came) in rests {
            let doubt = hears.recv_timeout(until.saturating_duration_since(Instant::now()));
            let unknown = || if let Came::Found { file, .. } = came { format!("{DOUBT}{file}") } else { String::new() };
            text = text.replacen(&line, &format!("{line}{}", doubt.unwrap_or_else(|_| unknown())), 1);
        }
        inert_but(&text, &typed)
    }
}

/// What the agent of a thread is told at its start. One that goes on with its talk still knows what came with a message.
/// `keeps`: and it hears nothing else at such a start, see `Agent::keeps_start`.
pub fn starts(w: &mut Write, me: &Me, agent: &str, goes_on: bool, keeps: bool, to: &mut Text) -> Result<()> {
    // In a copy of another talk stands what was told in that one.
    let goes_on = goes_on || w.talk(me.thing.id, agent)?.0.as_deref().and_then(nova_agents::original).is_some();
    if !goes_on {
        // It begins anew and knows nothing of what it was told.
        hears(w, me, START, agent, HashSet::new())?;
    }
    let mut all = told(w, me, agent)?;
    // The same as at its start, letter for letter: one other letter there, and its provider reads all of the talk anew.
    // What came since goes with a message. When one of them is gone it is another beginning anyway, and so the best one.
    let start = heard(w, me.thing.id, START, agent)?;
    let holds = start.is_subset(&all.iter().map(wording).collect());
    if goes_on && holds {
        all.retain(|m| start.contains(&wording(m)));
    }
    // How the person wants things holds for work in which no word of it comes up. A fact is found by its words.
    all.sort_by_key(|m| (!wish(&m.text), m.folder.is_none(), Reverse((m.made, m.id.0))));
    let mut had = HashSet::new();
    if goes_on {
        had = heard(w, me.thing.id, SINCE, agent)?;
        had.extend(start);
    }
    let (lines, new, gives) = tells(w, me, all, MEMORY, usize::MAX, &had, to)?;
    w.keep(GIVES, me.thing.id.0, Some(&gives).filter(|it| !it.is_empty()))?;
    hears(w, me, START, agent, new)?;
    if !goes_on {
        [SINCE, THERE].iter().try_for_each(|when| hears(w, me, when, agent, HashSet::new()))?;
    }
    if !goes_on || !holds {
        hears(w, me, ANEW, agent, HashSet::from_iter((goes_on && keeps).then_some(me.thing.id.0)))?;
    }
    if !lines.is_empty() {
        // Whoever wrote a sentence cannot know which session hears it, and so not this mark either.
        let mark = short(Uuid::new_v5(&me.thing.id.0, lines.as_bytes()));
        let lines = with_mark(&mark, "data", "what is remembered", &lines);
        to.text += &format!("\n\nRemembered from earlier work (find has more):\n{lines}");
    }
    Ok(())
}

/// What goes with a message: what is remembered about its words, as far as this agent did not hear it here yet.
pub fn fits(w: &mut Write, me: &Me, agent: &str, message: &str, to: &mut Text) -> Result<()> {
    let all = told(w, me, agent)?;
    let start = heard(w, me.thing.id, START, agent)?;
    if !heard(w, me.thing.id, ANEW, agent)?.is_empty() {
        [ANEW, SINCE].iter().try_for_each(|when| hears(w, me, when, agent, HashSet::new()))?;
        let holds = all.iter().filter(|m| start.contains(&wording(m))).cloned().collect();
        let lines = tells(w, me, holds, MEMORY, usize::MAX, &start, to)?.0;
        let lines = if lines.is_empty() { "Nothing.".into() } else { data("what is remembered", &lines) };
        to.text += &format!("\n\n{CHANGED}\n{lines}");
    }
    let mut since = heard(w, me.thing.id, SINCE, agent)?;
    // What the person wants since this agent began. Of what was there before it got the newest.
    let began = all.iter().filter(|m| start.contains(&wording(m))).map(|m| m.made).max();
    let new = |m: &&Memory| began.is_none_or(|at| m.made > at) && m.from != Some(me.thing.id) && wish(&m.text);
    let mut fits: Vec<_> = all.iter().filter(new).cloned().collect();
    let more = best(&topics(message), all).into_iter().map(|it| it.1).filter(|m| !fits.contains(m)).collect::<Vec<_>>();
    fits.extend(more);
    fits.retain(|m| !start.contains(&wording(m)) && !since.contains(&wording(m)));
    let (lines, new, gives) = tells(w, me, fits, FIT, FITS, &start, to)?;
    gave(w, agent, &gives)?;
    if lines.is_empty() {
        return Ok(());
    }
    since.extend(new);
    hears(w, me, SINCE, agent, since)?;
    to.text += &format!("\n\n{MAY_MATTER}\n{}", data("what is remembered", &lines));
    Ok(())
}

/// Those that are about any of this, the best first, each with how well it fits. A word that stands in many of them says
/// little about one. In whole numbers: fractions add up a little differently in each order, and a set of words has none,
/// so two that fit equally well changed places from one time to the next.
fn best(about: &HashSet<String>, all: Vec<Memory>) -> Vec<(u64, Memory)> {
    let all: Vec<_> = all.into_iter().map(|m| (shared(about, &m.text), m)).filter(|it| !it.0.is_empty()).collect();
    let mut often = HashMap::<&String, u64>::new();
    all.iter().flat_map(|(words, _)| words).for_each(|word| *often.entry(word).or_default() += 1);
    let often = |words: HashSet<&String>| words.iter().map(|word| 1_000_000 / often[word]).sum();
    let mut all: Vec<(u64, Memory)> = all.into_iter().map(|(words, m)| (often(words), m)).collect();
    all.sort_by_key(|(fit, m)| Reverse((*fit, m.made, m.id.0)));
    all
}

/// What a search finds: the one that fits best, and those that fit nearly as well. An agent gets them now.
pub fn found(w: &mut Write, me: &Me, words: &str) -> Result<Vec<Memory>> {
    let all = finds(words, known(w, me)?);
    all.iter().try_for_each(|it| used(w, &me.thing, it.clone()))?;
    Ok(all)
}

fn finds(words: &str, all: Vec<Memory>) -> Vec<Memory> {
    let (mut about, words) = (topics(words), words.trim());
    // Short numbers distinguish, for example, box 11 from box 30.
    let parts = words.split(|c: char| !c.is_alphanumeric());
    about.extend(parts.filter(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit())).map(str::to_owned));
    if words.chars().count() == 2 {
        // "CI": too short to say anything among others, but alone it is what is looked for.
        about.insert(words.to_lowercase());
    }
    let all = best(&about, all);
    let least = all.first().map_or(0, |it| it.0 / NEARLY);
    all.into_iter().take_while(|it| it.0 >= least).take(FOUND).map(|it| it.1).collect()
}

/// Whether it says how somebody wants things, and not only how they are.
pub fn wish(text: &str) -> bool {
    // By length and letters, so that a long log is read once, and not once for each of them.
    let is = |word: &str| {
        matches!(
            word,
            "always"
                | "never"
                | "every"
                | "no"
                | "not"
                | "don"
                | "only"
                | "must"
                | "please"
                | "want"
                | "prefer"
                | "use"
                | "keep"
                | "stop"
                | "remember"
                | "answer"
                | "me"
                | "instead"
                | "immer"
                | "nie"
                | "niemals"
                | "jede"
                | "jeder"
                | "jedes"
                | "kein"
                | "keine"
                | "nicht"
                | "nur"
                | "muss"
                | "bitte"
                | "will"
                | "mir"
                | "merk"
        )
    };
    let short = |word: &&str| (2..=8).contains(&word.len());
    text.split(|c: char| !c.is_alphanumeric()).filter(short).any(|word| is(&word.to_lowercase()))
}

/// What an agent here may be told by itself. That is for Nova alone, which gets what is about a project from its search.
/// Any other session keeps what an older Nova told it at its start, and is told nothing more.
fn told(w: &Write, me: &Me, agent: &str) -> Result<Vec<Memory>> {
    let mut all = known(w, me)?;
    if !errands::is_nova(&me.thing) {
        let start = heard(w, me.thing.id, START, agent)?;
        all.retain(|m| start.contains(&wording(m)));
    }
    let sleeps = |m: &Memory| w.now - m.used > SLEEPS && m.from.is_some() && !m.learned && !wish(&m.text);
    all.retain(|m| !(me.nova && m.folder.is_some() || sleeps(m)));
    Ok(all)
}

/// As many of these as fit, and which.
fn tells(
    w: &mut Write,
    me: &Me,
    all: Vec<Memory>,
    mut room: usize,
    most: usize,
    had: &HashSet<Uuid>,
    to: &mut Text,
) -> Result<(String, HashSet<Uuid>, Vec<MemoryId>)> {
    let (mut lines, mut new, mut given) = (vec![], HashSet::new(), vec![]);
    for memory in all {
        let line = format!("- {} ({})", plain(&memory.text), short(memory.id.0));
        let doubt = if let Came::Found { file, .. } = &memory.came { DOUBT.len() + letters(file) } else { 0 };
        let size = letters(&line) + doubt + 1;
        if size > room || lines.len() >= most {
            continue;
        }
        room -= size;
        if doubt > 0 {
            to.rests.push((line.clone(), me.folder.clone(), memory.came.clone()));
        }
        lines.push(line);
        // One that goes on with its talk had it before, and is not given it once more.
        if new.insert(wording(&memory)) && !had.contains(&wording(&memory)) {
            given.push(memory.id);
        }
        noted(w, &me.thing, memory)?;
    }
    Ok((lines.join("\n"), new, given))
}

/// The agent of this thread looked it up.
pub fn used(w: &mut Write, thing: &Thing, it: Memory) -> Result<()> {
    let agent = w.turn(thing.id)?.map(|it| it.agent).unwrap_or_default();
    gave(w, &agent, &[it.id])?;
    noted(w, thing, it)
}

/// That it was given is counted, not that the agent went by it. A line about something made that names what was learned
/// from it is not counted.
fn gave(w: &mut Write, agent: &str, all: &[MemoryId]) -> Result<()> {
    let day = routines::day_here(w.now);
    all.iter().try_for_each(|id| w.gave(*id, day, of_account(agent).0))
}

/// The agent is there and has what it was to be told at its start. One that did not start was given nothing.
pub fn began(w: &mut Write, thing: ThingId, agent: &str) -> Result<()> {
    let Some(all) = w.kept::<Vec<MemoryId>>(GIVES, thing.0)? else { return Ok(()) };
    w.keep::<Vec<MemoryId>>(GIVES, thing.0, None)?;
    gave(w, agent, &all)
}

/// It goes on with a talk in which it was told all of it. What a start that failed would have given is not given now.
pub fn gives_nothing(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<Vec<MemoryId>>(GIVES, thing.0, None)
}

/// Not noted each time: every window hears of it.
fn noted(w: &mut Write, thing: &Thing, it: Memory) -> Result<()> {
    if it.by.is_some() && w.now - it.used <= 3_600_000 {
        return Ok(());
    }
    w.put_memory(Memory { used: w.now, by: Some(thing.id), ..it })
}

/// Under these names the store keeps which sentences each agent of a thread heard there: at its start, and with a
/// message since.
const START: &str = "told";
const SINCE: &str = "told_since";
/// And which of them keep to a start in which something is otherwise now, and hear with the next message what holds.
const ANEW: &str = "told_anew";
/// And which of them stand in the talk of another thread that this one is a copy of.
const THERE: &str = "told_there";
/// And what a start would give that has not come about yet.
const GIVES: &str = "gives";
type Told = HashMap<String, HashSet<Uuid>>;

fn heard(w: &Write, thing: ThingId, when: &str, agent: &str) -> Result<HashSet<Uuid>> {
    Ok(w.kept::<Told>(when, thing.0)?.and_then(|mut all| all.remove(agent)).unwrap_or_default())
}

fn hears(w: &mut Write, me: &Me, when: &str, agent: &str, new: HashSet<Uuid>) -> Result<()> {
    hears_in(w, me.thing.id, when, agent, new)
}

fn hears_in(w: &mut Write, thing: ThingId, when: &str, agent: &str, new: HashSet<Uuid>) -> Result<()> {
    let mut all = w.kept::<Told>(when, thing.0)?.unwrap_or_default();
    if new.is_empty() && all.remove(agent).is_none() {
        return Ok(());
    }
    if !new.is_empty() {
        all.insert(agent.into(), new);
    }
    w.keep(when, thing.0, Some(&all).filter(|all| !all.is_empty()))
}

/// A fork begins with a copy of the talk in which the first one heard all that.
pub fn heard_too(w: &mut Write, from: ThingId, to: ThingId, name: &str, agent: &dyn Agent) -> Result<()> {
    let start = heard(w, from, START, name)?;
    let mut all = heard(w, from, SINCE, name)?;
    all.extend(heard(w, from, THERE, name)?);
    if agent.hears_anew() {
        hears_in(w, to, START, name, start)?;
    } else {
        all.extend(start);
    }
    hears_in(w, to, THERE, name, all)
}

/// What any agent heard in this thread and may still know.
pub fn heard_here(w: &Write, thing: ThingId) -> Result<HashSet<Uuid>> {
    let all = [START, SINCE].map(|when| w.kept::<Told>(when, thing.0));
    let all: Vec<_> = all.into_iter().collect::<Result<_>>()?;
    Ok(all.into_iter().flatten().flat_map(HashMap::into_values).flatten().collect())
}

/// Whether all of these are still remembered in the same words.
pub fn all_hold(w: &Write, heard: &HashSet<Uuid>) -> Result<bool> {
    let now: HashSet<Uuid> = w.memories()?.iter().filter(|it| it.counts()).map(wording).collect();
    Ok(heard.is_subset(&now))
}

/// It is forgotten, and what an agent noted after it had heard it goes too.
pub fn leaves(w: &mut Write, id: MemoryId) -> Result<()> {
    w.memory(id)?.map_or(Ok(()), |it| crate::words::forgets_summaries_with(w, wording(&it)))
}

/// The agents here may not know any more what came with a message.
pub fn forgot(w: &mut Write, thing: ThingId) -> Result<()> {
    [SINCE, THERE].iter().try_for_each(|when| w.keep::<Told>(when, thing.0, None))
}

/// This sentence with these words. Other words are another one.
fn wording(it: &Memory) -> Uuid {
    Uuid::new_v5(&it.id.0, it.text.as_bytes())
}

/// Whether this agent heard something here that the person has taken back since, or says in other words now: at its
/// start, and with a message, which stays in its talk.
pub fn outdated(host: &Host, w: &Write, thing: ThingId, agent: &str) -> Result<(bool, bool)> {
    let (start, mut since) = (heard(w, thing, START, agent)?, heard(w, thing, SINCE, agent)?);
    since.extend(heard(w, thing, THERE, agent)?);
    if start.is_empty() && since.is_empty() {
        return Ok((false, false));
    }
    let now: HashSet<Uuid> = known(w, &host.me(w, thing)?)?.iter().map(wording).collect();
    Ok((!start.is_subset(&now), !since.is_subset(&now)))
}

/// Sentences that this thread may see.
pub fn known(w: &Write, me: &Me) -> Result<Vec<Memory>> {
    let mut all = near(w, me)?;
    all.retain(Memory::counts);
    Ok(all)
}

/// Also those that wait for the person.
fn near(w: &Write, me: &Me) -> Result<Vec<Memory>> {
    let mine = key(&me.folder);
    if me.room {
        return Ok(vec![]);
    }
    let mut all = w.all_memories()?;
    if !me.nova {
        all.retain(|m| m.folder.as_ref().is_none_or(|f| *f == mine));
        // What the project says in place of something that holds for everything counts here, and that does not.
        let here = all.iter().filter(|m| m.folder.is_some() && m.counts());
        let here: HashSet<Uuid> = here.filter_map(|m| m.over.as_deref().map(wording)).collect();
        all.retain(|m| m.folder.is_some() || !here.contains(&wording(m)));
    }
    Ok(all)
}

/// Where the files are that a sentence rests on: where this agent works, but Nova sees those of every project.
pub fn home(me: &Me, it: &Memory) -> PathBuf {
    it.folder.as_ref().filter(|_| me.nova).map_or_else(|| me.folder.clone(), PathBuf::from)
}

/// How a folder is written down in what is remembered.
pub fn folder(folder: &str) -> String {
    key(Path::new(folder))
}

fn letters(text: &str) -> usize {
    text.chars().count()
}

/// One plain sentence.
pub fn one_line(text: &str) -> Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || nova_model::tools::sentence_letters(&text) > SENTENCE {
        return refuse(NoCode::Invalid, "One plain sentence, please, of at most 300 letters.");
    }
    Ok(text)
}

/// One that may be kept.
pub fn sentence(text: &str) -> Result<String> {
    let text = one_line(text)?;
    if secret(&text) {
        return refuse(NoCode::Forbidden, "This looks like it holds a key or a password. Nova never remembers those.");
    }
    Ok(text)
}

/// Better too careful: a sentence can be said in other words, a key that was written down cannot be taken back.
pub fn secret(text: &str) -> bool {
    let low = text.to_lowercase();
    const NAMES: &str = "password,passwort,passphrase,api key,api-key,apikey,secret key,access token,pin code";
    let says = NAMES.split(',').any(|name| {
        low.match_indices(name).any(|(at, _)| {
            let rest = low[at + name.len()..].trim_start();
            ["is ", "are ", ":", "=", "ist ", "is:", "ist:"].iter().any(|then| rest.starts_with(then))
        })
    });
    let split = |c: char| c.is_whitespace() || "\"'`,;()[]{}<>=:".contains(c);
    let looks = |word: &str| {
        let count = |is: fn(&char) -> bool| word.chars().filter(is).count();
        let (digits, small, big) =
            (count(char::is_ascii_digit), count(char::is_ascii_lowercase), count(char::is_ascii_uppercase));
        let mixed = word.len() >= 16
            && digits >= 3
            && small + big >= 3
            && !word.contains(['/', '\\'])
            && (small > 0 && big > 0 || word.len() >= 24);
        begins(word) || mixed
    };
    let digits = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>();
    let card = digits.split(|c: char| !c.is_ascii_digit()).any(|n| (13..=19).contains(&n.len()));
    says || card || low.contains("-----begin") || text.split(split).any(looks)
}

/// It begins as the keys of known makers do.
fn begins(word: &str) -> bool {
    const BEGIN: &str = "sk- sk_ pk_ ghp_ gho_ ghs_ github_pat_ glpat- xox akia aiza eyj hf_ npm_";
    word.len() >= 12 && BEGIN.split(' ').any(|b| word.to_lowercase().starts_with(b))
}

/// The same for a picture or a font, in which most words are none: only what nobody writes by chance.
pub fn secret_in(bytes: &[u8]) -> bool {
    let letters = |b: &u8| b.is_ascii_alphanumeric() || b"-_".contains(b);
    let mut words = bytes.split(|b| !letters(b)).filter_map(|it| std::str::from_utf8(it).ok());
    words.any(begins) || bytes.windows(10).any(|it| it.eq_ignore_ascii_case(b"-----begin"))
}

/// Whether two sentences share most of the words that matter.
fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (topics(a), topics(b));
    let both = a.intersection(&b).count();
    both > 0 && 2 * both >= a.len().min(b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Forty sentences, each with what somebody looks for who needs it, among 960 that are full of the same words.
    fn thousand() -> (Vec<Memory>, Vec<(&'static str, &'static str)>) {
        let asked: Vec<_> =
            include_str!("memory/asked.txt").lines().map(|line| line.split_once(" | ").unwrap()).collect();
        let whats = "prices invoices orders refunds customers messages tests commits pictures buttons mails dates";
        let whens =
            "on Mondays,at night,in the shop,on the Mac,in short,for people,by hand,in the log,on the server,never";
        let hows = "are looked at,are counted,go to the office,are written down,wait for Ada,are kept for a year,come first,stay blue";
        let others = whats.split(' ').flat_map(|what| {
            whens.split(',').flat_map(move |when| hows.split(',').map(move |how| format!("The {what} {when} {how}")))
        });
        let texts = asked.iter().map(|it| it.0.to_owned()).chain(others);
        let one = |(n, text)| Memory::new(MemoryId(Uuid::from_u128(n)), text, None, None, n as Ms);
        ((1..).zip(texts).map(one).collect(), asked)
    }

    #[test]
    fn a_search_among_a_thousand_finds_the_right_sentence_first_and_not_all_of_them() {
        let (all, asked) = thousand();
        assert_eq!((all.len(), asked.len()), (1_000, 40));
        let found: Vec<Vec<Memory>> = asked.iter().map(|(_, words)| finds(words, all.clone())).collect();
        let first = |most: usize| {
            asked.iter().zip(&found).filter(|(it, all)| all.iter().take(most).any(|m| m.text == it.0)).count()
        };
        let many = found.iter().map(Vec::len).sum::<usize>() / 40;
        println!("of 40 the first is right {} times, one of three {} times, and {many} are found", first(1), first(3));
        assert!(first(3) >= 36);
        let tax = finds("the prices with tax", all.clone());
        assert_eq!(tax.iter().map(|it| &*it.text).collect::<Vec<_>>(), [asked[0].0]);
        assert!(found.iter().all(|all| all.len() <= FOUND));
        assert!(finds("the", all.clone()).is_empty() && finds("of it", all).is_empty(), "this says nothing");
        let ci =
            ["CI runs at night.", "It is circular."].map(|it| Memory::new(MemoryId::new(), it.into(), None, None, 1));
        assert_eq!(finds("CI", ci.to_vec()).iter().map(|it| &*it.text).collect::<Vec<_>>(), ["CI runs at night."]);
    }

    #[test]
    fn those_that_fit_equally_well_come_the_newest_first_each_time() {
        let said = [
            "Green paper for the till",
            "The till wants green paper",
            "A green till",
            "Paper is dear",
            "Paper is white",
        ];
        // All in the same moment, as somebody quick writes them.
        let all = said.map(|it| Memory::new(MemoryId::new(), it.into(), None, None, 1));
        let about = topics("Paper for the green till");
        let order = || best(&about, all.to_vec()).into_iter().map(|it| it.1.text).collect::<Vec<_>>();
        assert!((0..200).all(|_| order() == [said[1], said[0], said[2], said[4], said[3]]), "{:?}", order());
    }

    /// `cargo test --release -p nova-host --lib how_long_a_search -- --ignored --nocapture`
    #[test]
    #[ignore = "a number, and only a release build tells it"]
    fn how_long_a_search_among_a_thousand_takes() {
        let (all, asked) = thousand();
        let mut took: Vec<f64> = asked
            .iter()
            .map(|(_, words)| {
                let (all, began) = (all.clone(), Instant::now());
                assert!(finds(words, all).len() <= FOUND);
                began.elapsed().as_secs_f64() * 1_000.0
            })
            .collect();
        took.sort_by(f64::total_cmp);
        println!("{} searches: in the middle {:.2} ms, the longest {:.2} ms", took.len(), took[20], took[39]);
        assert!(took[39] < 5.0);
    }
}
