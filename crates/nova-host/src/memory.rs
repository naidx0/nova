//! What Nova remembers: plain sentences that later threads get to see.

use crate::{
    Host, days,
    decisions::{self, shared, topics},
    foreign, routines,
    tools::{Me, data, did_keep, folder_of, given, inside, key, plain, refuse, with_mark},
};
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

/// What a thread is told of it at its start, in bytes.
const MEMORY: usize = 1 << 10;
/// Nova itself is about the person and not about one project, so it is told more: a portrait. Each part of it has so much
/// of that for itself, and what one leaves the next one gets. With their names that is 1,400 bytes.
const PORTRAIT: [(&str, usize); 3] = [("For now", 330), ("How they want things", 690), ("About them", 330)];
const SENTENCE: usize = 300;
/// So many go with a message, of so many bytes: the longest one has room.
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

const THEIRS: &str =
    "The person said the old one themselves, and only a turn that they began with their own words changes that.";
const THEY: &str = "They decide it on the Memory page. Do not ask them for it.";

/// The person has to say something about it.
fn waits(it: &Memory) -> bool {
    !it.counts() || it.leaves.is_some()
}

impl Host {
    pub fn remember(&self, w: &mut Write, thing: ThingId, id: Uuid, want: &Want) -> Result<String> {
        let Want::Remember { words, project, instead, corrected, place, own, until } = want else {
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
        let until = given(until.clone())
            .map(|day| {
                let no = "`until` is the last day on which it holds, today or later, like 2027-01-10.";
                days::end(&day, w.now).map_or_else(|| refuse(NoCode::Invalid, no), Ok)
            })
            .transpose()?;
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
        let shows =
            given(place.clone()).map(|place| lines(about.as_deref().unwrap_or(&me.folder), &place)).transpose()?;
        remembers(w, &me, self.nova, New { id, text, folder, until, shows, corrected: *corrected }, old, &all)
    }

    pub fn forget(&self, w: &mut Write, thing: ThingId, what: &str) -> Result<String> {
        let me = self.me(w, thing)?;
        let Some(old) = near(w, &me)?.into_iter().find(|m| is(m.id.0, what)) else {
            return refuse(NoCode::Missing, format!("Nothing remembered here has the id {}. Use find.", plain(what)));
        };
        if old.folder.is_none() && !me.nova {
            return refuse(NoCode::Forbidden, ALL);
        }
        forgets(w, &me, old)
    }
}

/// What a session wants to be remembered.
pub struct New {
    pub id: MemoryId,
    pub text: String,
    pub folder: Option<String>,
    pub until: Option<Ms>,
    /// The lines of the project that say so.
    pub shows: Option<Came>,
    /// Its agent says that the person corrected it.
    pub corrected: bool,
}

/// A session notes it, instead of `old`. `all`: what is remembered for it.
pub fn remembers(
    w: &mut Write,
    me: &Me,
    nova: ThingId,
    it: New,
    old: Option<&Memory>,
    all: &[Memory],
) -> Result<String> {
    let New { id, text, folder, until, shows, corrected } = it;
    let thing = me.thing.id;
    let again = |old: &&Memory| old.text.to_lowercase() == text.to_lowercase();
    // What the person wrote stays theirs when an agent says the same.
    let theirs = old.filter(again).is_some_and(|old| old.from.is_none() && old.counts() && !old.rests(w.now));
    if theirs && until.is_none_or(|_| old.is_some_and(|old| old.until == until)) {
        return Ok("Remembered already.".into());
    }
    let mut said = foreign::said(nova, w, thing, &text)?;
    // What the person said gives way to their own word, and not to what an agent makes of one.
    let began = foreign::began(w, me)?;
    let stronger = old.filter(|old| old.counts() && old.outright() && (!again(old) || old.until != until)).and(began);
    let outside = match stronger {
        Some(began) => Some(began.to_owned()),
        None => foreign::first(w, thing)?.filter(|_| said.is_none()),
    };
    let came = match outside {
        Some(_) if old.is_some_and(|old| old.counts() && !old.rests(w.now) && old.text == text) => {
            return Ok("Remembered already.".into());
        }
        Some(_) if all.iter().filter(|m| waits(m)).count() >= WAIT => {
            return refuse(NoCode::Forbidden, "Too many of these wait for the person already.");
        }
        Some(what) => Came::Outside { what, instead: old.filter(|old| old.counts()).map(|old| old.id) },
        None if said.is_none() => shows.unwrap_or_default(),
        None => Came::Here,
    };
    // That it is a correction is what its agent says. It is one where the person is there.
    let theirs = began.is_none() && (corrected || said.is_some());
    let learned = theirs || old.is_some_and(|old| old.learned || again(&old) && old.outright());
    if said.is_none() {
        // What the person said last is where it comes from.
        said = w.mine(thing)?.first().map(|it| it.0);
    }
    let mut it = Memory { said, learned, came, until, ..Memory::new(id, text.clone(), folder, Some(thing), w.now) };
    // One that waits takes nothing away from what counts.
    if let Some(old) = old.filter(|old| it.counts() || !old.counts()) {
        it = decisions::over(w, it, old)?;
    }
    let was = old.filter(|old| old.text != text).map_or("", |old| &old.text);
    if let Came::Outside { what, .. } = &it.came {
        let what = plain(what);
        decisions::keeps(w, it)?;
        did_keep(w, thing, What::Remembered, &text, was, true)?;
        if stronger.is_some() {
            return Ok(format!("Noted, but no agent hears it yet. {THEIRS} ({what}) {THEY}"));
        }
        return Ok(format!(
            "Noted, but no agent hears it yet: this talk had something from outside in it ({what}), and the person \
                 did not say this in these words. They keep it or not, on the Memory page. Do not ask them for it."
        ));
    }
    decisions::keeps(w, it)?;
    did_keep(w, thing, What::Remembered, &text, was, false)?;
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

/// A session forgets it, or asks the person whether it may.
pub fn forgets(w: &mut Write, me: &Me, old: Memory) -> Result<String> {
    let thing = me.thing.id;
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
    if let Some(began) = foreign::began(w, me)?.filter(|_| old.counts() && old.outright()) {
        if old.leaves.is_none() {
            if near(w, me)?.iter().filter(|m| waits(m)).count() >= WAIT {
                return refuse(NoCode::Forbidden, "Too many of these wait for the person already.");
            }
            did_keep(w, thing, What::Forgot, &old.text, "", true)?;
            w.put_memory(Memory { leaves: Some(thing), ..old })?;
        }
        return Ok(format!("It is still remembered. {THEIRS} ({began}) {THEY}"));
    }
    w.drops_memory(&old, MomentBy::Session(thing))?;
    did_keep(w, thing, What::Forgot, &old.text, "", false)?;
    Ok(format!("Forgot: {}", old.text))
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
<<<<<<< the-base
/// `keeps`: and it hears nothing else at such a start, see `Agent::keeps_start`.
pub fn starts(w: &mut Write, me: &Me, agent: &str, goes_on: bool, keeps: bool, to: &mut Text) -> Result<()> {
    let mut all = told(w, me)?;
||||||| e1dbdef52f
pub fn starts(w: &mut Write, me: &Me, agent: &str, goes_on: bool, to: &mut Text) -> Result<()> {
    let mut all = told(w, me)?;
=======
pub fn starts(w: &mut Write, me: &Me, agent: &str, goes_on: bool, to: &mut Text) -> Result<()> {
>>>>>>> as-it-was
    // The same as at its start, letter for letter: one other letter there, and its provider reads all of the talk anew.
    // What came since goes with a message. When one of them is gone it is another beginning anyway, and so the best one.
    // One that ended meanwhile said until when it holds.
    let start = heard(w, me.thing.id, START, agent)?;
<<<<<<< the-base
    let holds = start.is_subset(&all.iter().map(wording).collect());
    if goes_on && holds {
||||||| e1dbdef52f
    if goes_on && start.is_subset(&all.iter().map(wording).collect()) {
=======
    let mut all = known(w, me)?;
    if goes_on && start.is_subset(&all.iter().map(wording).collect()) {
>>>>>>> as-it-was
        all.retain(|m| start.contains(&wording(m)));
    } else {
        all = told(w, me)?;
        // What Nova noted about the person is no rule for work. A session gets it with a message that it fits.
        let about = |m: &Memory| m.folder.is_none() && m.from.is_some() && !wants(m);
        all.retain(|m| me.nova || !about(m));
    }
    // How the person wants things holds for work in which no word of it comes up. A fact is found by its words.
    all.sort_by_key(|m| (!wish(&m.text), m.folder.is_none(), Reverse((m.made, m.id.0))));
    let mut had = HashSet::new();
    if goes_on {
        had = heard(w, me.thing.id, SINCE, agent)?;
        had.extend(start);
    }
    let (lines, new, gives) =
        if me.nova { portrait(w, me, all, &had, to)? } else { tells(w, me, all, MEMORY, usize::MAX, &had, to)? };
    w.keep(GIVES, me.thing.id.0, Some(&gives).filter(|it| !it.is_empty()))?;
    hears(w, me, START, agent, new)?;
    if !goes_on {
        hears(w, me, SINCE, agent, HashSet::new())?;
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

/// What Nova knows about the person, by what it is for. All that has room, and no part takes the room of another.
fn portrait(w: &mut Write, me: &Me, all: Vec<Memory>, had: &HashSet<Uuid>, to: &mut Text) -> Result<Lines> {
    let mut parts: [Vec<Memory>; 3] = Default::default();
    for it in all {
        let part = if it.until.is_some() { 0 } else { 2 - usize::from(wants(&it)) };
        parts[part].push(it);
    }
    // What ends first is the nearest.
    parts[0].sort_by_key(|it| (it.until, it.id));
    let mut picks: [Vec<bool>; 3] = parts.each_ref().map(|part| vec![false; part.len()]);
    let mut left = 0;
    // First each in its own room, then in what is left of all.
    for own in [true, false] {
        for (at, (_, room)) in PORTRAIT.iter().enumerate() {
            let mut room = if own { *room } else { std::mem::take(&mut left) };
            for (it, picked) in parts[at].iter().zip(&mut picks[at]).filter(|it| !*it.1) {
                let size = long(it);
                if size <= room {
                    (room, *picked) = (room - size, true);
                }
            }
            left += room;
        }
    }
    let (mut lines, mut new, mut given) = (vec![], HashSet::new(), vec![]);
    for (((head, _), part), picks) in PORTRAIT.iter().zip(parts).zip(picks) {
        let all = part.into_iter().zip(picks).filter_map(|(it, picked)| picked.then_some(it)).collect();
        let (part, its, gives) = tells(w, me, all, usize::MAX, usize::MAX, had, to)?;
        if !part.is_empty() {
            lines.push(format!("{head}:\n{part}"));
        }
        new.extend(its);
        given.extend(gives);
    }
    Ok((lines.join("\n"), new, given))
}

/// What goes with a message: what is remembered about its words, as far as this agent did not hear it here yet.
pub fn fits(w: &mut Write, me: &Me, agent: &str, message: &str, to: &mut Text) -> Result<()> {
    let all = told(w, me)?;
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

/// What an agent here may be told by itself. The main one gets what is about a project from its search.
fn told(w: &Write, me: &Me) -> Result<Vec<Memory>> {
    let mut all = known(w, me)?;
    let sleeps = |m: &Memory| w.now - m.used > SLEEPS && m.from.is_some() && !wants(m);
    all.retain(|m| !(me.nova && m.folder.is_some() || m.rests(w.now) || sleeps(m)));
    Ok(all)
}

/// It says how the person wants things, or they said it when they corrected or wished something.
fn wants(it: &Memory) -> bool {
    it.learned || wish(&it.text)
}

/// Its words, and until when they hold.
pub fn text(it: &Memory, now: Ms) -> String {
    let day =
        it.until.map(|until| format!(" ({} {})", if until > now { "until" } else { "over since" }, days::last(until)));
    plain(&it.text) + &day.unwrap_or_default()
}

fn line(it: &Memory) -> String {
    // At its start and in all that follows the same letters, also after it ended.
    format!("- {} ({})", text(it, Ms::MIN), short(it.id.0))
}

/// So much room it takes, with the doubt that may stand behind it.
fn long(it: &Memory) -> usize {
    line(it).len() + 1 + if let Came::Found { file, .. } = &it.came { DOUBT.len() + file.len() } else { 0 }
}

/// What an agent is told, which sentences that are, and which it did not have before.
type Lines = (String, HashSet<Uuid>, Vec<MemoryId>);

/// As many of these as fit, and which.
fn tells(
    w: &mut Write,
    me: &Me,
    all: Vec<Memory>,
    mut room: usize,
    most: usize,
    had: &HashSet<Uuid>,
    to: &mut Text,
) -> Result<Lines> {
    let (mut lines, mut new, mut given) = (vec![], HashSet::new(), vec![]);
    for memory in all {
        let (line, size) = (line(&memory), long(&memory));
        if size > room || lines.len() >= most {
            continue;
        }
        room -= size;
        if matches!(memory.came, Came::Found { .. }) {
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
/// And what a start would give that has not come about yet.
const GIVES: &str = "gives";
type Told = HashMap<String, HashSet<Uuid>>;

fn heard(w: &Write, thing: ThingId, when: &str, agent: &str) -> Result<HashSet<Uuid>> {
    Ok(w.kept::<Told>(when, thing.0)?.and_then(|mut all| all.remove(agent)).unwrap_or_default())
}

fn hears(w: &mut Write, me: &Me, when: &str, agent: &str, new: HashSet<Uuid>) -> Result<()> {
    let mut all = w.kept::<Told>(when, me.thing.id.0)?.unwrap_or_default();
    if new.is_empty() && all.remove(agent).is_none() {
        return Ok(());
    }
    if !new.is_empty() {
        all.insert(agent.into(), new);
    }
    w.keep(when, me.thing.id.0, Some(&all).filter(|all| !all.is_empty()))
}

/// The agents here may not know any more what came with a message.
pub fn forgot(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<Told>(SINCE, thing.0, None)
}

/// This sentence with these words. Other words are another one, and so is another end.
fn wording(it: &Memory) -> Uuid {
    let end = it.until.map(|until| format!("\n{until}")).unwrap_or_default();
    Uuid::new_v5(&it.id.0, (it.text.clone() + &end).as_bytes())
}

/// Whether this agent heard something here that the person has taken back since, or says in other words now: at its
/// start, and with a message, which stays in its talk.
pub fn outdated(host: &Host, w: &Write, thing: ThingId, agent: &str) -> Result<(bool, bool)> {
    let (start, since) = (heard(w, thing, START, agent)?, heard(w, thing, SINCE, agent)?);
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

/// One plain sentence.
pub fn one_line(text: &str) -> Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.len() > SENTENCE {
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
    const BEGIN: &str = "sk- sk_ pk_ ghp_ gho_ ghs_ github_pat_ glpat- xox akia aiza eyj hf_ npm_";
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
        let begins = word.len() >= 12 && BEGIN.split(' ').any(|b| word.to_lowercase().starts_with(b));
        let mixed = word.len() >= 16
            && digits >= 3
            && small + big >= 3
            && !word.contains(['/', '\\'])
            && (small > 0 && big > 0 || word.len() >= 24);
        begins || mixed
    };
    let digits = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>();
    let card = digits.split(|c: char| !c.is_ascii_digit()).any(|n| (13..=19).contains(&n.len()));
    says || card || low.contains("-----begin") || text.split(split).any(looks)
}

/// Whether two sentences share most of the words that matter.
pub fn alike(a: &str, b: &str) -> bool {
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
