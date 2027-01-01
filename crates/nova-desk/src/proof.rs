//! What proves work on code, in one line at its end: the tests, what was measured before and after, and the lines. All of it is
//! read from what ran and what changed, and nothing from what the agent says. It is made once, when the turn is over, and with
//! each thing that somebody opens.

use crate::{
    File,
    chat::{Chat, Made, Part, RowId},
    command::{self, For},
    deeds, words,
};
use nova_model::{
    Body, Call, CallState, Ended, Item, Ms, NO_TESTS, Proven, Tool, plugs,
    proof::{self, Measured, each_file, is_code, is_several},
};
use std::{borrow::Cow, cell::LazyCell};

/// So many names of tests, and so many files, stand there by themselves.
const NAMES: usize = 8;
const FILES: usize = 12;
/// So many lines of the first change of a file.
const LINES: usize = 6;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proof {
    pub tests: Option<Tests>,
    /// The largest change first. Whether more or less is better, Nova does not know.
    pub numbers: Vec<Measured>,
    pub added: u32,
    pub removed: u32,
    pub files: usize,
    /// Files beside them that somebody else had a hand in too, or may have had. They are in no sum.
    pub unsure: usize,
    /// It is that of a whole plan, which can be read and committed as one: "6 steps in 14 min".
    pub plan: Option<String>,
    pub open: Option<Shows>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Something failed, and nothing put it right.
    Failed,
    /// The tests ran after the last change, and all is well.
    Passed,
    /// A file of code changed after they ran, so they prove nothing of it.
    Changed,
    /// They were cut off, or run on behind the turn.
    Unended,
    /// They ran, and what stands after them hides how they ended.
    Unsaid,
    /// Code changed, and none ran.
    Never,
}

/// A command with tests in it that went well.
struct Well<'a> {
    item: &'a Item,
    read: command::Read,
}

/// How one run of tests ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Bad,
    Good,
    /// It is over, and nobody knows how it went.
    Unsaid,
    /// It was cut off, or runs on.
    Unended,
    /// There was no test in it.
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tests {
    pub is: Stand,
    pub says: String,
}

impl Tests {
    /// Some ran, and a press shows more of that.
    pub fn opens(&self) -> bool {
        self.is != Stand::Never
    }
}

/// The one of the three that is open. One is at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    Tests(Ran),
    Numbers,
    /// The largest change first, and how many more files there are.
    Lines(Vec<Changed>, usize),
}

/// A run of the tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ran {
    pub command: String,
    pub took: Option<Ms>,
    /// By their names, where the output says them.
    pub failed: Vec<String>,
    /// These failed before, and pass now.
    pub mended: Vec<String>,
    /// Of all others in one line.
    pub rest: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// Its first change, each line with its sign. Empty where nobody says it.
    pub first: Vec<String>,
}

fn call(item: &Item) -> Option<&Call> {
    if let Body::Call(call) = &item.body { Some(call) } else { None }
}

/// What the whole plan came to that ended with this turn.
pub(crate) fn through(end: &Item) -> Option<&nova_model::Through> {
    if let Body::Ended(ended) = &end.body { ended.plan.as_deref() } else { None }
}

/// Whether both name the same file: a step says all of its path, and the folder says it from its own top on.
fn is_at(said: &str, path: &str) -> bool {
    let below = |rest: &str| !command::is_whole(path) && rest.ends_with(['/', '\\']);
    said == path || said.replace('\\', "/").strip_suffix(path).is_some_and(below)
}

/// "46" of "46 passed".
fn many(call: &Call, what: &str) -> Option<usize> {
    crate::story::counted(&call.result, what)?.split(' ').next()?.parse().ok()
}

/// The names of the tests that failed, as those who run them print it: Cargo, nextest, Go, pytest, TAP, and those of Node with
/// a cross before the name. Each once.
fn failed_in(out: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for line in out.lines().map(str::trim) {
        let cross = || line.strip_prefix(['✕', '×', '✖', '✗', '✘']);
        let cargo = || line.strip_prefix("test ")?.strip_suffix(" ... FAILED");
        // "FAIL [   0.005s] (3/9) shop pay::rounds"
        let nextest = || line.strip_prefix("FAIL [")?.split_once("] ").map(|it| it.1);
        let go = || line.strip_prefix("--- FAIL: ");
        let pytest = || line.strip_prefix("FAILED ").filter(|it| it.contains("::"))?.split(" - ").next();
        let tap = || {
            let it = line.strip_prefix("not ok ")?;
            Some(it.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start().trim_start_matches("- "))
        };
        let Some(name) = cross().or_else(cargo).or_else(nextest).or_else(go).or_else(pytest).or_else(tap) else {
            continue;
        };
        let name = without_time(without_count(name.trim()));
        if name.chars().any(char::is_alphabetic) && !all.iter().any(|it| it == name) {
            all.push(name.into());
        }
    }
    all
}

/// "shop pay::rounds" of "(3/9) shop pay::rounds".
fn without_count(name: &str) -> &str {
    let count = |it: &str| it.contains('/') && it.chars().all(|c| c.is_ascii_digit() || " /".contains(c));
    let rest = name.strip_prefix('(').and_then(|it| it.split_once(") ")).filter(|it| count(it.0));
    rest.map_or(name, |it| it.1.trim())
}

/// Without how long it took: "(4 ms)", "(0.00s)", "4ms". That is another one with every run.
fn without_time(name: &str) -> &str {
    let is_time = |it: &str| {
        let unit = it.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        unit.len() < it.len() && ["ms", "s", "m"].contains(&unit.trim())
    };
    if let Some((rest, time)) = name.strip_suffix(')').and_then(|it| it.rsplit_once('('))
        && is_time(time.trim())
    {
        return rest.trim_end();
    }
    name.rsplit_once(' ').filter(|it| is_time(it.1)).map_or(name, |it| it.0.trim_end())
}

/// The first change of these lines, without what stands around it and without empty lines at its end.
fn first_of<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let new = |it: &&str| it.starts_with(['+', '-']);
    let from = lines.skip_while(|it| !new(it));
    let mut all: Vec<_> = from.take_while(|it| !it.starts_with("@@")).take(LINES).collect();
    all.truncate(all.iter().rposition(|it| new(it) && !it[1..].trim().is_empty()).map_or(0, |at| at + 1));
    all.into_iter().map(Into::into).collect()
}

impl Chat {
    /// All that the turn did that ends here, the newest first. Where a whole plan ends with it, all of that.
    fn work<'a>(&'a self, end: &'a Item) -> impl Iterator<Item = &'a Item> {
        let from = through(end).map(|it| it.from);
        let goes_on = move |i: &&Item| from.map_or_else(|| !matches!(i.body, Body::Ended(_)), |from| i.n >= from);
        let all = (self.from()..end.n).rev().map_while(|n| self.at(n)).take_while(goes_on);
        all.filter(|i| !matches!(i.body, Body::Ended(_)))
    }

    /// The steps of the turn that ends here, or of its plan, the newest first.
    fn steps_of<'a>(&'a self, end: &'a Item) -> impl Iterator<Item = &'a Item> {
        let plan = through(end).is_some();
        self.work(end).filter(move |i| plan || i.run == end.run)
    }

    /// What is known of the end of the turn, and with a whole plan of all its turns as if they were one.
    fn end_of<'a>(&self, end: &Item, ended: &'a Ended) -> Cow<'a, Ended> {
        let Some(plan) = through(end) else { return Cow::Borrowed(ended) };
        let mut all = ended.clone();
        let tested = self.steps_of(end).find(|i| self.how(i).is_some()).map_or(0, |i| i.n);
        for item in (plan.from..end.n).filter_map(|n| self.at(n)) {
            let Body::Ended(it) = &item.body else { continue };
            all.changed_at = all.changed_at.max(it.changed_at);
            // What nobody saw in a turn that was over before the tests ran lay there when they did.
            if item.n > tested {
                all.seen = [all.seen, it.seen].into_iter().flatten().reduce(|a, b| a && b);
            }
            all.wrote.extend(it.wrote.iter().cloned());
        }
        Cow::Owned(all)
    }

    /// Whether this turn is one of a plan that is through: then the line under the last of them says it for all.
    pub(crate) fn is_told_later(&self, n: u64) -> bool {
        self.throughs.iter().any(|(from, end)| (*from..*end).contains(&n))
    }

    /// Whether a turn is work on code is said here and nowhere else: it changed a file of code, or it changed any file and ran
    /// tests or measured something twice. Nothing under all others. `files`: all that it changed.
    pub(crate) fn proof(&self, end: &Item, files: &[File]) -> Option<Proof> {
        let Body::Ended(ended) = &end.body else { return None };
        let of_several = |it: &File| it.path.strip_suffix(" files").and_then(|it| it.parse::<usize>().ok());
        if files.is_empty() {
            return None;
        }
        let run = self.tests_of(end, ended);
        let numbers = self.numbers(ended);
        let ran = run.as_ref().is_some_and(|it| it.0.is != Stand::Never);
        let plan = through(end);
        if plan.is_none()
            && !ran
            && numbers.is_empty()
            && !files.iter().any(|it| is_code(&it.path) || of_several(it).is_some())
        {
            return None;
        }
        // The lines in the file of a drawing say nothing to a person.
        let lines = || files.iter().filter(|it| plugs::of(&it.path).is_none());
        let is = |part| self.is_open(RowId { item: end.id, part });
        let open = if is(Part::Tests) {
            run.as_ref().and_then(|it| Some(Shows::Tests(self.ran(end, it.1?, it.0.is))))
        } else if is(Part::Numbers) {
            (!numbers.is_empty()).then_some(Shows::Numbers)
        } else if is(Part::Lines) {
            Some(self.lines(end, files))
        } else {
            None
        };
        Some(Proof {
            tests: run.map(|it| it.0),
            numbers,
            added: lines().map(|it| it.added).sum(),
            removed: lines().map(|it| it.removed).sum(),
            files: files.iter().map(|it| of_several(it).unwrap_or(1)).sum(),
            unsure: plan.map_or(0, |it| it.unsure as usize),
            plan: plan.map(words::through),
            open,
        })
    }

    /// How this run of tests ended. Nothing for all else, and for one that was not allowed.
    fn how(&self, item: &Item) -> Option<How> {
        let known = self.kept.get(item);
        let call = call(item).filter(|it| known.what == For::Tests && it.state != CallState::Refused)?;
        let empty = call.result == NO_TESTS || call.state == CallState::Done && call.result == "0 passed";
        Some(match call.state {
            CallState::Running | CallState::CutOff => How::Unended,
            _ if empty => {
                if known.hides {
                    How::Unsaid
                } else {
                    How::Empty
                }
            }
            _ if crate::story::failed(item) => How::Bad,
            _ if known.proves => How::Good,
            _ => How::Unsaid,
        })
    }

    /// Whether this one, which went well, tried in the same place all that the other one tried.
    fn covers(&self, good: &Well, other: &Item, tries: &command::Read) -> bool {
        let between = good.item.n.min(other.n)..good.item.n.max(other.n);
        command::tries_all(&good.read, tries)
            && call(good.item).zip(call(other)).is_some_and(|(a, b)| a.at == b.at)
            && self.kept.is_same_place(good.item, other, between.filter_map(|n| self.at(n)))
    }

    /// All in the turn that ends here that ran tests and went well, the newest first.
    fn well<'a>(&'a self, end: &'a Item) -> Vec<Well<'a>> {
        let well = |i: &&Item| {
            let known = self.kept.get(i);
            known.proves && known.tests != command::Tests::None && self.how(i) != Some(How::Empty)
        };
        let read = |item: &'a Item| Some(Well { item, read: command::read(&call(item)?.target) });
        self.work(end).filter(well).filter_map(read).collect()
    }

    /// Whether one after it that went well put this step right.
    fn put_right(&self, well: &[Well], step: &Item) -> bool {
        let Some(tries) = call(step).map(|it| command::read(&it.target)) else { return false };
        well.iter().take_while(|it| it.item.n > step.n).any(|it| self.covers(it, step, &tries))
    }

    /// Whether the last run of the tests that ended in the turn that ends here fails, or one before it that nothing put right, and
    /// what it said. Nothing where that is not sure. For the quiet line of an answer.
    pub(crate) fn last_tests(&self, end: &Item) -> Option<(bool, String)> {
        let runs: Vec<_> = self.work(end).filter_map(|i| Some((i, self.how(i)?))).collect();
        let well = LazyCell::new(|| self.well(end));
        let bad = runs.iter().find(|it| it.1 == How::Bad && !self.put_right(&well, it.0));
        let ended = || runs.iter().find(|it| matches!(it.1, How::Good | How::Unsaid)).filter(|it| it.1 == How::Good);
        deeds::tested(bad.or_else(ended)?.0, &self.kept)
    }

    /// How the tests stand, and the run that says so. Nothing where nobody can know whether any ran, or how they ended.
    fn tests_of<'a>(&'a self, end: &'a Item, ended: &Ended) -> Option<(Tests, Option<&'a Item>)> {
        let ended = &*self.end_of(end, ended);
        let quiet = |is, says: &str| Tests { is, says: says.into() };
        let runs: Vec<_> = self.steps_of(end).filter_map(|i| Some((i, self.how(i)?))).collect();
        let of = |how: How| runs.iter().filter(move |it| it.1 == how).map(|it| it.0);
        // In a turn of many hours there are thousands, and mostly nothing asks for them.
        let well = LazyCell::new(|| self.well(end));
        if let Some(run) = of(How::Bad).find(|i| !self.put_right(&well, i)) {
            let says = match call(run).and_then(|it| many(it, words::FAILED)).filter(|n| *n > 0) {
                Some(n) => words::many(n, "test failed", "tests failed"),
                None => "The tests failed".into(),
            };
            return Some((Tests { is: Stand::Failed, says }, Some(run)));
        }
        // Tests can be in it, and nobody knows whether they went well.
        if self.steps_of(end).any(|i| self.speaks_of_tests(i) && !self.kept.get(i).proves && !self.put_right(&well, i))
        {
            return None;
        }
        let Some(run) = runs.iter().find(|it| matches!(it.1, How::Good | How::Unsaid)).map(|it| it.0) else {
            if let Some(run) = of(How::Unended).next() {
                return Some((quiet(Stand::Unended, "The tests did not end"), Some(run)));
            }
            return (!self.steps_of(end).any(|i| self.may_test(i)))
                .then(|| (quiet(Stand::Never, "No tests ran"), None));
        };
        let any = proof::any_counts(self.steps_of(end), ended);
        let changed = self.steps_of(end).find(|i| proof::changes(i, any)).map(|i| i.n);
        if !proof::is_last(run, changed, ended) {
            return Some((quiet(Stand::Changed, "Changed after the tests"), Some(run)));
        }
        // One that does not say how it ended counts, unless one that says it tried the same.
        if let Some(run) = of(How::Unsaid).find(|i| !self.put_right(&well, i)) {
            return Some((quiet(Stand::Unsaid, "The tests ran"), Some(run)));
        }
        let last = |i: &Item| {
            let run = well.iter().find(|it| it.item.n == run.n);
            run.zip(call(i)).is_some_and(|(run, it)| self.covers(run, i, &command::read(&it.target)))
        };
        if let Some(cut) = of(How::Unended).find(|i| !last(i) && !self.put_right(&well, i)) {
            return Some((quiet(Stand::Unended, "The tests did not end"), Some(cut)));
        }
        Some((
            match self.sure(end, ended, run) {
                Ok(n) => Tests { is: Stand::Passed, says: words::many(n, "test passed", "tests passed") },
                Err(_) => quiet(Stand::Unsaid, "The tests ran"),
            },
            Some(run),
        ))
    }

    /// How many passed in this run, which went well, where all of it is certain, and else what is not: somebody counted at least
    /// one, nothing speaks against it, they ran here, and since they began came nothing but looking.
    fn sure(&self, end: &Item, ended: &Ended, run: &Item) -> Result<usize, &'static str> {
        let of = call(run).filter(|_| self.kept.get(run).proves).ok_or("The command does not say how they ended")?;
        match of.proven {
            Proven::Unsure => return Err("It printed something that speaks of an error"),
            Proven::Strange => return Err("Nova does not know who counted them"),
            _ => {}
        }
        let n = many(of, "passed").filter(|n| *n > 0).ok_or("It does not say how many passed")?;
        if self.is_elsewhere(end, run) {
            return Err("Nova does not know whether they ran in the right folder");
        }
        // The engine asks the folder at the end, and says when it could not know.
        if ended.seen == Some(false) {
            return Err("Nova could not see whether something changed after them");
        }
        let can_change = |i: &Item| {
            let sent = matches!(i.body, Body::Did(_)) && ended.seen == Some(true);
            i.n > run.n || i.n < run.n && !sent && self.kept.still_works(i, run.at)
        };
        let leaves = |i: &Item| {
            let known = self.kept.get(i);
            known.leaves || known.checks && ended.seen == Some(true)
        };
        let since = ended.changed_at.is_some_and(|at| at > run.at + proof::CLOCKS);
        if since || self.steps_of(end).any(|i| can_change(i) && !leaves(i)) {
            return Err("Something else ran or changed after they began");
        }
        Ok(n)
    }

    /// Whether these tests can be those of another folder than the one that the work was in: the command says so, its shell went
    /// somewhere before, or its program says one that is not over all that the steps wrote.
    fn is_elsewhere(&self, end: &Item, run: &Item) -> bool {
        if self.kept.get(run).elsewhere || self.kept.can_stand_elsewhere(run) {
            return true;
        }
        let at = call(run).map_or("", |it| it.at.trim_end_matches(['/', '\\']));
        if at.is_empty() {
            return false;
        }
        let below = |path: &str| path.strip_prefix(at).is_some_and(|it| it.starts_with(['/', '\\']));
        // A file says its whole path, and its name in the folder of the work. What stands before that name is this folder.
        let fits = |it: &Call| {
            let all = proof::each_file(it).unwrap_or_default();
            let name = all.first().map_or(&*it.target, |it| it.0);
            let folder = it.at.strip_suffix(name).map(|it| it.trim_end_matches(['/', '\\']));
            below(&it.at)
                && folder.is_none_or(|it| it == at || below(it))
                && !all.iter().any(|it| command::is_whole(it.0))
        };
        let mut wrote = self.steps_of(end).filter_map(call).filter(|it| it.tool == Tool::Write).peekable();
        wrote.peek().is_none() || !wrote.all(fits)
    }

    /// Its words or what came of it speak of tests, and it is not known as a run of some.
    fn speaks_of_tests(&self, item: &Item) -> bool {
        let Some(call) = call(item).filter(|it| it.state != CallState::Refused) else { return false };
        let known = self.kept.get(item);
        let counts = || many(call, "passed").is_some() || many(call, words::FAILED).is_some();
        match known.tests {
            command::Tests::Named => true,
            command::Tests::Unknown => counts(),
            command::Tests::None | command::Tests::Sure => false,
        }
    }

    /// Tests can have run in this step, though nobody can be sure: somebody else worked, or a program did that nobody knows.
    fn may_test(&self, item: &Item) -> bool {
        let Some(call) = call(item).filter(|it| it.state != CallState::Refused) else {
            return matches!(&item.body, Body::Did(did) if did.what == nova_model::tools::What::Helper);
        };
        match &call.tool {
            Tool::Agent => true,
            Tool::Run => matches!(self.kept.get(item).tests, command::Tests::Named | command::Tests::Unknown),
            Tool::Other(name) => command::names_tests(std::slice::from_ref(name)),
            _ => false,
        }
    }

    /// What was measured in one and the same place, by something that does not test or build itself: ends that were kept before
    /// can have such.
    fn numbers(&self, ended: &Ended) -> Vec<Measured> {
        let there = |it: &&Measured| {
            let [from, to] = it.runs;
            self.at(from)
                .zip(self.at(to))
                .is_none_or(|(a, b)| self.kept.is_same_place(a, b, (from..to).filter_map(|n| self.at(n))))
        };
        ended.numbers.iter().filter(|it| !proof::makes(&it.command)).filter(there).cloned().collect()
    }

    /// The runs of the same tests before this one that failed, the newest first.
    fn failed_before<'a>(&'a self, end: &'a Item, run: &'a Item) -> impl Iterator<Item = &'a Item> {
        let same =
            |i: &&Item| i.n < run.n && self.kept.is_same(i, run) && deeds::tested(i, &self.kept).is_some_and(|it| it.0);
        self.steps_of(end).filter(same)
    }

    fn ran(&self, end: &Item, run: &Item, is: Stand) -> Ran {
        let Some(it) = call(run) else { return Ran::default() };
        let of = Ran { command: nova_model::shown_command(&it.target), took: it.took, ..Ran::default() };
        let of = if of.command.is_empty() { Ran { command: it.target.trim().into(), ..of } } else { of };
        let passed = many(it, "passed");
        let all = |n: usize| words::many(n, "test passed", "tests passed");
        match is {
            Stand::Failed => {
                let mut failed = failed_in(&it.out);
                failed.truncate(NAMES);
                let more = many(it, words::FAILED).unwrap_or(0).saturating_sub(failed.len());
                let more = (more > 0 && !failed.is_empty()).then(|| format!("{more} more failed"));
                let rest = more.into_iter().chain(passed.filter(|n| *n > 0).map(|n| format!("{n} passed")));
                Ran { failed, rest: rest.collect::<Vec<_>>().join(", "), ..of }
            }
            Stand::Changed if !self.kept.get(run).proves => {
                Ran { rest: "They ran before the last change".into(), ..of }
            }
            Stand::Changed => {
                let says = passed.map_or_else(|| "The tests passed".into(), all);
                Ran { rest: format!("{says} before the last change"), ..of }
            }
            Stand::Unended => Ran { rest: "They did not come to their end".into(), ..of },
            Stand::Unsaid if self.kept.get(run).proves => {
                let Body::Ended(ended) = &end.body else { return of };
                let why = self.sure(end, &self.end_of(end, ended), run).err().unwrap_or_default();
                let says = passed.filter(|n| *n > 0).map(|n| format!("{n} passed. ")).unwrap_or_default();
                Ran { rest: format!("{says}{why}"), ..of }
            }
            Stand::Unsaid | Stand::Never => Ran { rest: "The command does not say how they ended".into(), ..of },
            Stand::Passed => {
                let before: Vec<_> = self.failed_before(end, run).filter_map(call).collect();
                // One that is gone since passes nowhere, so there have to be as many as there were, or its name stands there.
                let count = |it: &Call| Some(many(it, "passed").unwrap_or(0) + many(it, words::FAILED)?);
                let whole = |was: &Call| count(was).zip(passed).is_some_and(|(was, now)| now >= was);
                let mut mended: Vec<String> = vec![];
                for was in &before {
                    for name in failed_in(&was.out) {
                        if (whole(was) || it.out.contains(&name)) && !mended.contains(&name) {
                            mended.push(name);
                        }
                    }
                }
                let known = passed.filter(|n| *n > mended.len()).map(|n| n - mended.len());
                let rest = match (known, &before[..]) {
                    _ if mended.is_empty() => String::new(),
                    (Some(n), [was])
                        if many(was, "passed") == Some(n) && many(was, words::FAILED) == Some(mended.len()) =>
                    {
                        format!("{n} more, {} before too", if n == 1 { "passed" } else { "all passed" })
                    }
                    (Some(n), _) => format!("{n} more passed"),
                    _ => String::new(),
                };
                let more = mended.len().saturating_sub(NAMES);
                mended.truncate(NAMES);
                let rest = if more > 0 { format!("{more} more failed before, {rest}") } else { rest };
                Ran { mended, rest, ..of }
            }
        }
    }

    /// The step that changed this file first.
    fn first_change<'a>(&'a self, end: &'a Item, path: &str) -> Option<&'a Item> {
        let is = |it: &str| is_at(it, path);
        let changed = |i: &&Item| {
            call(i).is_some_and(|it| {
                it.tool == Tool::Write
                    && it.changes.is_some()
                    && (is(&it.target) || each_file(it).is_some_and(|all| all.iter().any(|it| is(it.0))))
            })
        };
        self.steps_of(end).filter(changed).last()
    }

    fn lines(&self, end: &Item, files: &[File]) -> Shows {
        let files = largest(files);
        let more = files.len().saturating_sub(FILES);
        let first = |path: &str| {
            let it = self.first_change(end, path).and_then(call)?;
            // Of what is not here nobody knows how it begins.
            if it.cut > 0 || plugs::of(path).is_some() {
                return None;
            }
            match each_file(it) {
                Some(all) => Some(first_of(all.into_iter().find(|it| is_at(it.0, path))?.1.into_iter())),
                None if is_several(it) => None,
                None => Some(first_of(it.out.lines())),
            }
        };
        let all = files.into_iter().take(FILES).map(|it| Changed {
            path: it.path.clone(),
            added: it.added,
            removed: it.removed,
            first: first(&it.path).unwrap_or_default(),
        });
        Shows::Lines(all.collect(), more)
    }

    /// The places of the steps whose words stand there when this one of the three is open.
    pub(crate) fn proof_of(&self, id: RowId) -> Vec<u64> {
        let Some(end) = self.item(id.item) else { return vec![] };
        let Body::Ended(ended) = &end.body else { return vec![] };
        match id.part {
            Part::Tests => {
                let Some((_, Some(run))) = self.tests_of(end, ended) else { return vec![] };
                self.failed_before(end, run).chain([run]).map(|i| i.n).collect()
            }
            Part::Lines => {
                let files = RowId { part: Part::Files, ..id };
                let Some(Made::Files(files, _)) = self.made(files) else { return vec![] };
                let all = largest(files);
                let mut all: Vec<_> =
                    all.iter().take(FILES).filter_map(|it| Some(self.first_change(end, &it.path)?.n)).collect();
                all.sort_unstable();
                all.dedup();
                all
            }
            _ => vec![],
        }
    }
}

/// The largest change first, and those that are alike as they were touched.
fn largest(files: &[File]) -> Vec<&File> {
    let mut all: Vec<_> = files.iter().collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.added + it.removed));
    all
}
