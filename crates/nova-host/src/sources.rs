//! What the agents of a session read on the web, as Nova itself wrote it down, and the numbers by which their answers name
//! it. It is kept under the id of the session, so it goes with it. No address and no word of a page gets from here into a
//! log or an error.

use crate::{Host, tools, words};
use nova_model::{
    Body, Call, CallState, Ended, Item, Ms, NEW_FILE, Rev, RunId, Thing, ThingId, Tool, Who,
    files::is_document,
    sources::{Against, Kept, Mark, Page, Read, Seen, changed, is_far, marks, shown},
    tools::What,
};
use nova_store::{Finder, Keep, Result, Turn, Write};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

/// Under this name the store keeps it.
const SOURCES: &str = "sources";
/// Of what an agent looked up by itself so much is named.
const OWN: usize = 200;
/// So far back the end of a turn looks for what was in it.
pub const BACK: u32 = 500;

pub fn kept(w: &Write, thing: ThingId) -> Result<Kept> {
    let all: Kept = w.kept(SOURCES, thing.0)?.unwrap_or_default();
    let pages = w.pages_read(thing)?;
    let last = pages.iter().map(|it| it.n).max().unwrap_or(0).max(all.last);
    Ok(Kept { pages, last, ..all })
}

/// Changes what is kept. A long search reads hundreds of pages, so of them only one that is another now is written, and what
/// is known of all of them only when that is another.
fn change<T>(w: &mut Write, thing: ThingId, does: impl FnOnce(&mut Kept) -> T) -> Result<T> {
    let was = kept(w, thing)?;
    let mut all = was.clone();
    let done = does(&mut all);
    w.keep_pages_read(thing, &was.pages, &all.pages)?;
    // Without the page that had it nobody else would know the last number.
    let gone = !was.pages.iter().all(|it| all.pages.iter().any(|new| new.n == it.n));
    if gone || (&was.against, &was.named) != (&all.against, &all.named) {
        w.keep(SOURCES, thing.0, Some(&Kept { pages: vec![], ..all }))?;
    }
    Ok(done)
}

/// Of a session that came from another computer.
pub fn puts(w: &mut Write, thing: ThingId, all: Kept) -> Result<()> {
    change(w, thing, |it| *it = all)
}

impl Host {
    /// Writes down what a window says that an agent read there. The agent hears nothing of it, so it costs no word.
    pub(crate) fn read_there(self: &Arc<Self>, thing: ThingId, seen: &[Seen]) {
        let seen: Vec<_> = seen.iter().filter(|it| is_far(&it.address)).collect();
        if !seen.is_empty() {
            // Who reads a page gets it all the same when this cannot be kept.
            _ = self.write(Keep::Soon, |w| {
                let pages: Vec<_> = seen.iter().map(|it| Page::new(it, w.now)).collect();
                change(w, thing, |all| pages.into_iter().for_each(|page| _ = all.takes(page)))
            });
        }
    }
}

/// What this one said or found, for the other: with the pages behind it, under the numbers that they have there. All that a
/// helper read counts for the one that it works for, of anybody else only what the words name.
pub fn carried<'a>(w: &mut Write, from: ThingId, to: ThingId, text: &'a str) -> Result<Cow<'a, str>> {
    if from == to {
        return Ok(Cow::Borrowed(text));
    }
    let helps = w.thing(from)?.is_some_and(|it| it.from == Some(to));
    let cited: BTreeSet<u32> = marks(text).iter().flat_map(|it| it.all().collect::<Vec<_>>()).collect();
    if cited.is_empty() && !helps {
        return Ok(Cow::Borrowed(text));
    }
    let its = kept(w, from)?;
    // Another computer has a list of its own and does not hear of this one.
    if w.thing(to)?.is_none() || tools::afar::is_far(w, to)? {
        return Ok(changed(text, |n| its.page(n).map(|it| it.address.clone())));
    }
    let of = |n: &u32| its.page(*n).map(Page::counts_as);
    let wants = |it: &&Page| helps || cited.contains(&it.n) || cited.iter().filter_map(of).any(|n| n == it.n);
    let pages: Vec<_> = its.pages.iter().filter(wants).collect();
    if pages.is_empty() {
        return Ok(changed(text, |_| None));
    }
    let mut numbers = HashMap::new();
    change(w, to, |mine| {
        for page in &pages {
            let at = mine.takes((*page).clone());
            numbers.insert(page.n, mine.pages[at].n);
        }
        // One from another computer comes without its print, but whether it is a copy was asked there.
        for (copy, of) in pages.iter().filter_map(|it| Some((it.n, it.same?))) {
            if let (Some(copy), Some(of)) = (numbers.get(&copy), numbers.get(&of)) {
                mine.is_copy(*copy, *of);
            }
        }
        for it in &its.against {
            if let [Some(a), Some(b)] = it.two.map(|n| numbers.get(&n)) {
                mine.stands_against(*a, *b, it.at);
            }
        }
    })?;
    Ok(changed(text, |n| numbers.get(&n).filter(|n| **n > 0).map(|n| format!("s{n}"))))
}

/// The same for a message, by whoever says it.
pub fn said<'a>(w: &mut Write, by: &Who, to: ThingId, text: &'a str) -> Result<Cow<'a, str>> {
    if let Who::Agent(from) = by { carried(w, *from, to, text) } else { Ok(Cow::Borrowed(text)) }
}

/// Words that are read later on, when nobody knows any more whose numbers these are.
pub fn bare(text: &mut String) {
    if let Cow::Owned(it) = changed(text, |_| None) {
        *text = it;
    }
}

/// What the end of a turn needs from its rows, which are read once for all that asks.
#[derive(Clone)]
pub struct Rows {
    marks: Vec<Mark>,
    did: Did,
    /// When each message was said, for which turn and by whom, the first one first.
    said: Vec<(Ms, RunId, Who)>,
    /// When the turn before it ended.
    before: Option<Ms>,
    /// It has helpers, or had some.
    helped: bool,
    /// From when on it counts, once what stands before these rows and what helpers did was read beside the writer.
    all_since: Option<Ms>,
    /// The first of these rows. Nothing: there is none before it.
    first: Option<(u64, Ms)>,
    /// When each file was made that it wrote as a new one, by the disk.
    there: HashMap<String, Ms>,
}

/// What an agent did that says whether its answer comes from the web.
#[derive(Clone, Default)]
struct Did {
    /// What its program looked up with a tool of its own.
    looked: Vec<(Ms, String)>,
    /// What it wrote: when, the number of that row, which file, and whether that is a new document.
    wrote: Vec<(Ms, u64, String, bool)>,
}

/// The files that this step wrote, by what its program says of it, and whether each is one that was not there: then it only
/// gave lines. What nobody can tell was there.
fn written(call: &Call) -> Vec<(String, bool)> {
    let gave = |line: &str| line.starts_with('+') || line == "@@ And more" || line == "\u{2026}";
    let files = call.target.strip_suffix(" files").and_then(|it| it.parse::<usize>().ok());
    let Some(files) = files.filter(|_| call.out.starts_with("@@ ")) else {
        let new = call.result == NEW_FILE || !call.out.is_empty() && call.out.lines().all(gave);
        return vec![(call.target.clone(), new)];
    };
    // Codex tells of several at once, each under its name.
    let mut all: Vec<(String, bool)> = vec![];
    for line in call.out.lines() {
        match line.strip_prefix("@@ ").filter(|it| !it.starts_with("Line ") && !gave(line)) {
            Some(path) => all.push((path.into(), true)),
            None => all.iter_mut().last().into_iter().for_each(|it| it.1 &= gave(line)),
        }
    }
    if all.len() < files {
        all.push((String::new(), false));
    }
    all
}

impl Did {
    fn takes(&mut self, item: &Item) {
        let wrote = match &item.body {
            Body::Call(call) => {
                let target = call.target.trim();
                let is_site = target.contains("://") || nova_model::files::local(target).is_some();
                if call.tool == Tool::Web
                    && !matches!(call.state, CallState::Refused | CallState::Failed)
                    && (!is_site || is_far(target))
                {
                    let what = if is_site { shown(target) } else { words::clip(&words::line(target), 120) };
                    self.looked.push((item.at, what));
                }
                let wrote = call.changes.is_some() || call.tool == Tool::Write && call.state == CallState::Done;
                if wrote { written(call) } else { vec![] }
            }
            // The work of a helper in a copy of the project.
            Body::Did(did) if did.what == What::TookOver && did.no.is_none() => vec![(String::new(), false)],
            Body::Ended(it) => it.wrote.iter().map(|it| (it.path.clone(), it.new)).collect(),
            _ => vec![],
        };
        self.wrote.extend(wrote.into_iter().map(|(path, new)| {
            let new = new && is_document(&path);
            (item.at, item.n, path, new)
        }));
    }

    /// Whether this was work on code: more than new documents. One that was made since then is still new when it is written
    /// again.
    fn is_code(&mut self, since: Ms, there: &HashMap<String, Ms>) -> bool {
        self.wrote.sort_by_key(|it| (it.0, it.1));
        let mut made = HashSet::new();
        self.wrote.iter().filter(|it| it.0 >= since).any(|(_, _, path, new)| {
            // Not every program says that a file was there when it writes all of it. The disk knows.
            let new = *new && there.get(path).is_none_or(|at| *at >= since);
            if new {
                made.insert(path);
            }
            !made.contains(path)
        })
    }

    fn adds(&mut self, other: &Self) {
        self.looked.extend(other.looked.iter().cloned());
        self.wrote.extend(other.wrote.iter().cloned());
    }

    fn is_empty(&self) -> bool {
        self.looked.is_empty() && self.wrote.is_empty()
    }
}

/// What a session and all who helped it did for one answer, by their rows. The words of each helper end a turn of their own
/// while the question is the same, so it is kept, and only a row that is new or another now is read.
#[derive(Default)]
pub struct Work {
    since: Ms,
    all: HashMap<ThingId, (Rev, HashMap<u64, Did>)>,
}

impl Work {
    fn reads(&mut self, finder: &Finder, thing: ThingId) -> Result<&HashMap<u64, Did>> {
        let since = self.since;
        let (rev, all) = self.all.entry(thing).or_default();
        *rev = finder.changed(thing, *rev, since, |item| {
            let mut did = Did::default();
            did.takes(&item);
            if did.is_empty() {
                all.remove(&item.n)
            } else {
                all.insert(item.n, did)
            };
        })?;
        Ok(all)
    }
}

/// `items`: the last ones of its session, the newest first.
pub fn rows(items: &[Item], run: RunId) -> Rows {
    let mut rows = Rows {
        marks: vec![],
        did: Did::default(),
        said: vec![],
        before: None,
        helped: false,
        all_since: None,
        first: items.last().filter(|_| items.len() == BACK as usize).map(|it| (it.n, it.at)),
        there: HashMap::new(),
    };
    for item in items.iter().rev() {
        rows.did.takes(item);
        match &item.body {
            Body::Words { text, .. } if item.run == Some(run) => rows.marks.extend(marks(text)),
            Body::Said(said) => {
                rows.said.extend(item.run.map(|run| (item.at, run, said.by.clone())));
                rows.helped |= matches!(said.by, Who::Agent(_));
            }
            Body::Ended(_) => rows.before = Some(item.at),
            Body::Call(call) => rows.helped |= call.helper.is_some(),
            _ => {}
        }
    }
    rows
}

impl Rows {
    /// Asks the disk about the documents that were written below this folder. Nobody who writes may wait for that.
    pub fn looks(&mut self, folder: &Path) {
        let made = |path: &String| {
            let made = std::fs::metadata(folder.join(path)).ok()?.created().ok()?;
            let ms = made.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
            Some((path.clone(), Ms::try_from(ms).ok()?))
        };
        self.there = self.did.wrote.iter().filter(|it| it.3).filter_map(|it| made(&it.2)).collect();
    }

    /// Whether what these rows have is not all that was done since then.
    fn is_part(&self, since: Ms) -> bool {
        self.helped || self.first.is_some_and(|it| it.1 >= since)
    }

    /// The same as `reads`, where something of the answer may stand elsewhere than in these rows.
    pub fn reads_more(&mut self, host: &Host, work: &mut Work, thing: ThingId, run: RunId, at: Ms) -> Result<()> {
        if self.helped || self.first.is_some() { self.reads(&host.finds()?, work, thing, run, at) } else { Ok(()) }
    }

    /// Reads the rest beside the writer. For sixteen helpers that can be many thousand rows, and nobody may wait for them.
    fn reads(&mut self, finder: &Finder, work: &mut Work, thing: ThingId, run: RunId, at: Ms) -> Result<()> {
        let all = if self.helped { finder.things()?.0 } else { vec![] };
        let from: HashMap<_, _> = all.iter().filter_map(|it| Some((it.id, it.from?))).collect();
        let since = self.since(thing, run, at, |id| Ok(from.get(&id) == Some(&thing)))?;
        if since != work.since {
            *work = Work { since, ..Work::default() };
        }
        if let Some((first, _)) = self.first.filter(|it| it.1 >= since) {
            let older = work.reads(finder, thing)?.iter().filter(|it| *it.0 < first);
            older.for_each(|it| self.did.adds(it.1));
        }
        let (mut next, mut known) = (vec![thing], HashSet::from([thing]));
        while let Some(id) = next.pop() {
            for helper in all.iter().filter(|it| it.from == Some(id) && it.touched >= since) {
                if known.insert(helper.id) {
                    work.reads(finder, helper.id)?.values().for_each(|it| self.did.adds(it));
                    next.push(helper.id);
                }
            }
        }
        self.all_since = Some(since);
        Ok(())
    }

    /// From when on what was done is for this answer. With the words of a helper a turn goes on with the question for which
    /// that one worked, and one that begins by itself with what came since the turn before it.
    fn since(&self, thing: ThingId, run: RunId, began: Ms, is_helper: impl Fn(ThingId) -> Result<bool>) -> Result<Ms> {
        let helps = |by: &Who| -> Result<bool> {
            let Who::Agent(id) = by else { return Ok(false) };
            // What helpers found comes in the name of the session itself.
            Ok(*id == thing || is_helper(*id)?)
        };
        let since = match self.said.iter().find(|it| it.1 == run) {
            Some(it) if helps(&it.2)? => {
                let mut asked = None;
                for (at, _, by) in self.said.iter().rev() {
                    if !helps(by)? {
                        asked = Some(*at);
                        break;
                    }
                }
                asked
            }
            Some(_) => None,
            None => self.before,
        };
        Ok(since.map_or(began, |it| it.min(began)))
    }
}

/// The turn is over. It says what was read for its answer, what its words name, and whether the answer says where it comes from:
/// what was looked up on the web does, also when it was written down in new documents. Work on code does not.
pub fn ends(w: &mut Write, thing: &Thing, turn: &Turn, rows: &Rows, ended: &mut Ended) -> Result<()> {
    let mut all = kept(w, thing.id)?;
    let named = |mark: &Mark| mark.all().filter(|n| all.page(*n).is_some()).collect::<Vec<_>>();
    let cited: BTreeSet<u32> = rows.marks.iter().flat_map(named).collect();
    if !cited.is_empty() {
        let now = w.now;
        all = change(w, thing.id, |all| {
            rows.marks.iter().flat_map(Mark::against).for_each(|[a, b]| all.stands_against(a, b, now));
            all.named.extend(&cited);
            all.clone()
        })?;
    }
    let since = rows.all_since.map_or_else(
        || {
            let is_helper = |id| Ok(w.thing(id)?.is_some_and(|it| it.from == Some(thing.id)));
            rows.since(thing.id, turn.run, turn.at, is_helper)
        },
        Ok,
    )?;
    let mut did = rows.did.clone();
    let mut read = all.since(since, &cited);
    did.looked.sort_by_key(|it| it.0);
    for (_, what) in did.looked.iter().filter(|it| it.0 >= since) {
        read.own.many += 1;
        if !what.is_empty() && read.own.what.len() < OWN && !read.own.what.contains(what) {
            read.own.what.push(what.clone());
        }
    }
    if !read.is_empty() {
        // Where it was signed in as the person it did something for them, and nobody else could look there.
        let looked = read.own.many > 0 || read.now().any(|it| it.no.is_none() && !it.signed);
        // What its commands wrote is not in a row yet.
        did.wrote
            .extend(ended.wrote.iter().map(|it| (w.now, u64::MAX, it.path.clone(), it.new && is_document(&it.path))));
        // What nobody read may have been work on code.
        let unread = rows.all_since.is_none() && rows.is_part(since);
        read.stands = looked && !unread && !did.is_code(since, &rows.there);
        ended.read = Some(read.into());
    }
    Ok(())
}

/// A turn of a session on another computer ended. Its list stands here under the row of it, by its own numbers.
pub fn comes(w: &mut Write, thing: ThingId, read: &mut Read, on: &str) -> Result<()> {
    let now = w.now;
    change(w, thing, |all| {
        for page in &mut read.pages {
            page.on.get_or_insert_with(|| on.into());
            match all.pages.iter_mut().find(|it| it.is == page.is) {
                Some(was) => *was = page.clone(),
                None => all.pages.push(page.clone()),
            }
            all.last = all.last.max(page.n);
        }
        let new = read.against.iter().filter(|two| !all.against.iter().any(|it| it.two == **two)).copied();
        let new: Vec<_> = new.map(|two| Against { two, at: now }).collect();
        all.against.extend(new);
        let more = all.pages.len().saturating_sub(nova_model::sources::MOST);
        all.pages.drain(..more);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::sources::Print;
    use nova_store::Store;

    /// A long search reads hundreds of pages, and with each of them only that one is written.
    #[test]
    fn one_more_page_writes_a_few_kilobytes_also_behind_three_hundred() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("nova.db");
        let mut store = Store::open(&file).unwrap();
        let looks = rusqlite::Connection::open(&file).unwrap();
        let thing = ThingId::new();
        // What the last write put on the disk: from here on the log begins anew.
        let written = || {
            looks.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| row.get::<_, usize>(1)).unwrap() * (4096 + 24)
        };
        let word = |n: usize| (0..8).map(|at| char::from(b'a' + (n >> (at * 3) & 7) as u8)).collect::<String>();
        let page = |n: usize| {
            let line =
                |at: usize| format!("Of {} and {} a page says something of its own. ", word(n), word(at + 1_000));
            Seen {
                address: format!("https://harbour.example/boats/{n}?q=when+does+the+ferry+to+the+island+leave"),
                title: format!("Boat {n}: when it leaves, what it costs and who may come along on it"),
                status: Some(200),
                print: Print::of(&(0..200).map(line).collect::<String>()),
                ..Seen::default()
            }
        };
        let mut all = vec![];
        written();
        for n in 0..300 {
            let new = Page::new(&page(n), 1);
            store.write(Keep::Soon, |w| change(w, thing, |all| all.takes(new))).unwrap();
            all.push(written());
        }
        let (most, sum) = (all.iter().max().unwrap(), all.iter().sum::<usize>());
        assert!(*most < 40_000 && sum < 300 * 16_000, "at the most {most} bytes for one page, {sum} for all");
        let there = store.write(Keep::Soon, |w| kept(w, thing)).unwrap().0;
        let numbers: Vec<_> = there.pages.iter().map(|it| it.n).collect();
        assert_eq!((numbers, there.last), ((1..=300).collect(), 300), "in the order in which they were read");
        assert!(there.pages.iter().all(|it| !it.print.is_empty()));
    }

    /// Everybody waits for the one write that ends a turn. What sixteen helpers did in a thousand steps each is read before it.
    #[test]
    fn the_end_of_a_turn_holds_nobody_up_however_much_its_helpers_did() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let (boss, run) = (ThingId::new(), RunId::new());
        let row = |id, from| {
            let kind = nova_model::Kind::Thread { pick: None };
            Thing { from, ..Thing::new(id, nova_model::WorkspaceId::new(), kind, "One".into(), 1) }
        };
        store.write(Keep::Soon, |w| w.put_thing(row(boss, None))).unwrap();
        for _ in 0..400 {
            store.write(Keep::Soon, |w| w.put_thing(row(ThingId::new(), None))).unwrap();
        }
        store
            .write(Keep::Soon, |w| {
                for n in 0..16 {
                    let id = ThingId::new();
                    w.put_thing(row(id, Some(boss)))?;
                    for step in 0..1_000 {
                        let (tool, target) = match (n, step) {
                            (3, 5) => (Tool::Web, "https://sea.example/a".to_owned()),
                            _ => (Tool::Read, format!("src/{step}.rs")),
                        };
                        let out = "One line of what it read there. ".repeat(40);
                        let call = Call { tool, target, out, state: CallState::Done, ..Call::default() };
                        w.add(id, nova_model::ItemId::new(), Some(run), Body::Call(call))?;
                    }
                }
                Ok(())
            })
            .unwrap();
        let mut took = vec![];
        let (finder, mut work) = (store.finder().unwrap(), Work::default());
        for _ in 0..5 {
            let mut rows = store.write(Keep::Soon, |w| Ok(rows(&w.newest(boss, 0, BACK)?, run))).unwrap().0;
            rows.helped = true;
            let began = std::time::Instant::now();
            rows.reads(&finder, &mut work, boss, run, 1).unwrap();
            println!("read beside in {:?}", began.elapsed());
            let began = std::time::Instant::now();
            let read = store
                .write(Keep::Soon, |w| {
                    let turn = Turn { run, agent: "a".into(), at: 1 };
                    let mut ended = Ended::default();
                    let boss = w.thing(boss)?.unwrap();
                    ends(w, &boss, &turn, &rows, &mut ended)?;
                    Ok(ended.read)
                })
                .unwrap()
                .0;
            took.push(began.elapsed());
            assert_eq!(read.unwrap().own.many, 1);
        }
        let least = took.iter().min().unwrap();
        println!("held for {took:?}");
        assert!(least.as_millis() < 40, "everybody waited {least:?}");
    }

    /// Each helper that is done ends a turn for the same question. Only what is new or another now is read again, and it
    /// counts once.
    #[test]
    fn what_a_helper_did_since_the_last_time_counts_once_and_a_new_question_begins_anew() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let (boss, helper, run) = (ThingId::new(), ThingId::new(), RunId::new());
        let row = |id, from| {
            let kind = nova_model::Kind::Thread { pick: None };
            Thing { from, ..Thing::new(id, nova_model::WorkspaceId::new(), kind, "One".into(), 1) }
        };
        let looks = |target: &str| {
            let call = Call { tool: Tool::Web, target: target.into(), state: CallState::Done, ..Call::default() };
            Body::Call(call)
        };
        let first = nova_model::ItemId::new();
        store
            .write(Keep::Soon, |w| {
                w.put_thing(row(boss, None))?;
                w.put_thing(row(helper, Some(boss)))?;
                w.add(helper, first, Some(run), looks("https://sea.example/a")).map(drop)
            })
            .unwrap();
        let (finder, mut work) = (store.finder().unwrap(), Work::default());
        let mut found = |at: Ms| {
            let mut rows = rows(&[], run);
            rows.helped = true;
            rows.reads(&finder, &mut work, boss, run, at).unwrap();
            let mut all: Vec<_> = rows.did.looked.into_iter().map(|it| it.1).collect();
            all.sort();
            (all, rows.did.wrote.len())
        };
        let is = |all: &[&str], wrote: usize| {
            (all.iter().map(|it| format!("https://sea.example/{it}")).collect::<Vec<_>>(), wrote)
        };
        assert_eq!(found(1), is(&["a"], 0));
        store
            .write(Keep::Soon, |w| {
                let item = w.item(first)?.unwrap();
                w.put_item(Item { body: looks("https://sea.example/b"), ..item })?;
                w.add(helper, nova_model::ItemId::new(), Some(run), looks("https://sea.example/c"))?;
                let write =
                    Call { tool: Tool::Write, target: "a.rs".into(), state: CallState::Done, ..Call::default() };
                w.add(helper, nova_model::ItemId::new(), Some(run), Body::Call(write)).map(drop)
            })
            .unwrap();
        assert_eq!(found(1), is(&["b", "c"], 1), "one changed, one came, and one file");
        assert_eq!(found(1), is(&["b", "c"], 1), "and nothing since");
        assert_eq!(found(nova_store::now() + 60_000), is(&[], 0), "that was for the question before");
    }
}
