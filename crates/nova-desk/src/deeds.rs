//! What an agent did beside what a person wants to see of it, in one line of words: what its commands were for, where that is
//! sure, and else only how many they were.

use crate::{
    View,
    command::{self, For},
    kept::{Kept, Known, came_wrong},
    words,
};
use nova_model::{Body, Call, CallState, Changes, Item, ItemId, LentId, Ms, Tool, tools::What, used};
use std::borrow::Cow;

/// What stands before a line of what goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uses {
    /// The key of its sign, empty for one that Nova does not know.
    Service(&'static str),
    Read,
    Write,
    Run,
    Search,
    Web,
    /// It did that with something in Nova.
    Deed,
}

/// One of the newest things that an agent does, in words of now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub id: ItemId,
    /// The place of the step whose words stand under it.
    pub n: u64,
    pub sign: Uses,
    /// The service that it uses for that.
    pub who: String,
    /// While it is at it.
    pub says: String,
    /// Once it is over.
    pub did: String,
    /// The part of these words that is the command itself, for the letters of code. Empty where a person has a word for it.
    pub code: String,
    pub runs: bool,
    /// It went wrong, and what it said of that: "2 failed". Empty for one that did not.
    pub wrong: String,
    /// Nothing put that right yet.
    pub broken: bool,
    /// What came of it, in a word or two: "46 passed", "3 matches". Empty where nothing is worth it.
    pub came: String,
    pub changes: Option<Changes>,
    pub since: Ms,
    /// Whether what it says stands under it by itself.
    pub under: OpenPlace,
    /// What stands there: the last lines of a command, the first ones of a change, each with its sign, and of a search. How many
    /// more lines the change has.
    pub last: Vec<String>,
    /// The same lines of a command in the colours of its program: `nova_model::inks`. Empty where it gave none.
    pub inked: Vec<String>,
    pub more: usize,
    /// Somebody opened it, and sees all of it.
    pub open: Option<Opened>,
    /// How many steps this line says, and whether they stand under it.
    pub many: usize,
    pub shows: bool,
    /// How long it took. Said of a step in a line that says several.
    pub took: String,
    /// A press goes there instead of opening it.
    pub leads: Option<WayTo>,
}

/// Where the line of a step leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WayTo {
    /// What it opened, made or changed, and there the shapes that it drew.
    To(View, Option<Vec<String>>),
    /// A page where one has to sign in, on the computer that has it.
    Signs(View),
    /// In the words of a `Lead`.
    Words(String),
    /// A window of this computer that was lent.
    Lent(LentId),
}

/// As the row of a step that is over does.
fn leads(item: &Item) -> Option<WayTo> {
    let Body::Did(did) = &item.body else { return None };
    let to = did.thing.filter(|_| did.what != What::Removed);
    let to = to.map(if did.what == What::Plan { View::Plan } else { View::Thing });
    let shapes = did.drew.as_ref().map(|it| it.shapes.clone());
    let signs = did.sign_in == Some(true) && shapes.is_none();
    to.map(|to| if signs { WayTo::Signs(to) } else { WayTo::To(to, shapes) })
        .or_else(|| did.lent().map(WayTo::Lent))
        .or_else(|| did.leads.clone().map(WayTo::Words))
}

/// There is one open place in the work: under the newest step that has something to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenPlace {
    #[default]
    No,
    Yes,
    /// It goes on to the next step at that time.
    Until(Ms),
}

/// All of a step: the command or the file as its agent wrote it, and what came out until now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub whole: String,
    pub out: String,
}

impl Now {
    /// What it does, or did when that is over.
    pub fn words(&self) -> &str {
        if self.runs { &self.says } else { &self.did }
    }

    /// Whether nothing but what it says is another one now, in as many lines. A step can say a thousand of them in a second, and
    /// each row that is another one costs a picture.
    pub(crate) fn only_says_more(&self, now: &Self) -> bool {
        let one = |a: &Option<Opened>, b: &Option<Opened>| match (a, b) {
            (Some(a), Some(b)) => (&a.whole, a.out.is_empty()) == (&b.whole, b.out.is_empty()),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.runs
            && now.runs
            && self.last.len() == now.last.len()
            && one(&self.open, &now.open)
            && *now == Self { last: now.last.clone(), inked: now.inked.clone(), open: now.open.clone(), ..self.clone() }
    }
}

/// What came of a step has so many letters at most, or it is not said.
const FIGURE: usize = 24;

/// What came of a step, where that says more than that it is over. A line says itself what was read and which lines changed.
fn came(item: &Item) -> String {
    let call = match &item.body {
        Body::Call(call) => call,
        Body::Did(did) => return words::became(did).into(),
        _ => return String::new(),
    };
    match call.state {
        CallState::Running => return String::new(),
        CallState::Refused if call.is_in_nova() => return words::KEPT.into(),
        CallState::Refused => return words::NOT_ALLOWED.into(),
        CallState::CutOff => return words::HALTED.into(),
        CallState::Failed if found_nothing(call) => return "no matches".into(),
        _ if crate::story::failed(item) => return came_wrong(item),
        CallState::Done | CallState::Failed => {}
    }
    let result = call.own_result().trim();
    let passed = crate::story::counted(result, "passed");
    let says_nothing = matches!(call.tool, Tool::Read | Tool::Write)
        || result.contains('\n')
        || result.chars().count() > FIGURE
        || matches!(result, "no output" | "exit 0")
        || nova_model::shown_line(result) != result;
    passed.unwrap_or_else(|| if says_nothing { String::new() } else { result.to_owned() })
}

/// What a run of the tests said, and whether some of them fail: "48 tests passed", "1 test fails". Nothing for all else, and
/// for one that did not come to its end.
pub(crate) fn tested(item: &Item, kept: &Kept) -> Option<(bool, String)> {
    let Body::Call(call) = &item.body else { return None };
    let ended = matches!(call.state, CallState::Done | CallState::Failed);
    if !ended || kept.get(item).what != For::Tests {
        return None;
    }
    let many = |what| {
        let it = crate::story::counted(call.own_result(), what)?;
        it.split(' ').next()?.parse::<usize>().ok()
    };
    if crate::story::failed(item) {
        let says = match many(words::FAILED).filter(|n| *n > 0) {
            Some(1) => "1 test failed".into(),
            Some(n) => format!("{n} tests failed"),
            None => "Tests failed".into(),
        };
        return Some((true, says));
    }
    let passed =
        many("passed").map_or_else(|| "Tests passed".into(), |n| words::many(n, "test passed", "tests passed"));
    Some((false, passed))
}

/// What a call does and what it did, in words of a person. Those of a service stand beside its name.
pub(crate) fn says(call: &Call) -> Option<[String; 2]> {
    says_of(call, if call.tool == Tool::Run { command::read(&call.target).what } else { For::Other })
}

fn says_of(call: &Call, what: For) -> Option<[String; 2]> {
    let of = call.target.lines().next().unwrap_or_default().trim();
    let line = |state| words::line(&Call { state, ..call.clone() });
    Some(match &call.tool {
        Tool::Agent => return None,
        Tool::Other(name) if let Some((_, place, used)) = used::service(name) => {
            [used.now(&place, of), used.did(&place, of)]
        }
        _ if let Some(why) = words::purpose(call) => [why.into(), why.into()],
        Tool::Write if !of.is_empty() => {
            let did = if call.result == nova_model::NEW_FILE { "Created" } else { "Changed" };
            ["Working in", did].map(|it| format!("{it} {}", words::short(&call.tool, &call.target)))
        }
        Tool::Search if !of.is_empty() => {
            ["Searching", "Searched"].map(|it| format!("{it} {}", words::searched_in("the project", of)))
        }
        Tool::Run => match what {
            For::Tests => ["Running tests", "Ran tests"],
            For::Build => ["Building the project", "Built the project"],
            For::Packages => ["Installing packages", "Installed packages"],
            For::Git => ["Using Git", "Used Git"],
            For::Search => ["Searching the project", "Searched the project"],
            For::Script | For::Other => {
                let itself = nova_model::shown_command(&call.target);
                if !itself.is_empty() {
                    return Some([itself.clone(), itself]);
                }
                ["Working in the terminal", "Worked in the terminal"]
            }
        }
        .map(Into::into),
        _ => [line(CallState::Running), line(CallState::Done)],
    })
}

/// `what`: what its command is for. Whether it went wrong is not said yet: that is so only while nothing put it right.
pub(crate) fn now(item: &Item, what: For) -> Option<Now> {
    let (mut sign, mut who, mut runs) = (Uses::Deed, String::new(), false);
    let [says, did] = match &item.body {
        Body::Call(call) => {
            runs = call.state == CallState::Running;
            sign = match &call.tool {
                Tool::Read => Uses::Read,
                Tool::Write => Uses::Write,
                Tool::Run => Uses::Run,
                Tool::Search => Uses::Search,
                Tool::Web => Uses::Web,
                Tool::Other(name) => {
                    who = used::service(name).map_or_else(String::new, |it| it.1);
                    Uses::Service(used::used(name).service.unwrap_or_default())
                }
                Tool::Agent => return None,
            };
            says_of(call, what)?
        }
        Body::Did(did) => {
            [did.now().unwrap_or_else(|| did.verb()), words::deed(did)].map(|it| format!("{it} {}", words::named(did)))
        }
        _ => return None,
    };
    let changes = if let Body::Call(call) = &item.body { words::lines_of(call) } else { None };
    let changes = changes.filter(|it| it.added + it.removed > 0);
    // Whoever was stopped did not do it.
    let cut = matches!(&item.body, Body::Call(call) if call.state == CallState::CutOff);
    let code = match &item.body {
        Body::Call(call) if call.tool == Tool::Run && did == nova_model::shown_command(&call.target) => did.clone(),
        _ => String::new(),
    };
    let (did, came) = if cut { (says.clone(), words::HALTED.into()) } else { (did, came(item)) };
    let (wrong, last) = (String::new(), vec![]);
    let (broken, under, more, open) = (false, OpenPlace::No, 0, None);
    let (many, shows, took) = (1, false, String::new());
    Some(Now {
        id: item.id,
        n: item.n,
        sign,
        who,
        says,
        did,
        code,
        runs,
        wrong,
        broken,
        came,
        changes,
        since: item.at,
        under,
        last,
        inked: vec![],
        more,
        open,
        many,
        shows,
        took,
        leads: leads(item),
    })
}

/// A program that searches ends with 1 when there is nothing to find.
pub(crate) fn found_nothing(call: &Call) -> bool {
    call.tool == Tool::Run
        && call.result.trim() == "exit 1"
        && call.out.trim().is_empty()
        && command::only_searches(&call.target)
}

/// What a step says stands under it from then on.
pub const OPENS: Ms = 300;
/// A place that would be open for less only flickers.
const SHORT: Ms = 250;

/// Whether there is something to show under it, without reading all of that.
fn has_lines(item: &Item) -> bool {
    let Body::Call(call) = &item.body else { return false };
    let reads = call.tool == Tool::Write && words::lines_of(call).is_some();
    (reads || matches!(call.tool, Tool::Run | Tool::Search)) && !call.out.trim_start().is_empty()
}

/// Under which of these the open place is, the newest first, and when it went or goes on from the one before. The next one takes
/// it over in the moment in which it opens, so that all above stands still.
pub(crate) fn places(steps: &[&Item]) -> Vec<(ItemId, OpenPlace)> {
    let mut all = steps.iter().rev().filter(|i| has_lines(i));
    let Some(newest) = all.next() else { return vec![] };
    let mut next = newest.at;
    let before = all.find(|i| std::mem::replace(&mut next, i.at) - i.at >= SHORT);
    let before = before.map(|i| (i.id, OpenPlace::Until(newest.at + OPENS)));
    [(newest.id, OpenPlace::Yes)].into_iter().chain(before).collect()
}

/// A line for this step, which stays where it is until its turn is put away. `broken`: it went wrong and nothing put it right.
pub(crate) fn step(item: &Item, kept: &Kept, broken: bool, under: OpenPlace, open: bool) -> Option<Now> {
    let known = kept.get(item);
    let mut it = known.now.as_deref().cloned().or_else(|| now(item, known.what))?;
    if broken || crate::story::failed(item) {
        let why = if let Body::Did(did) = &item.body { words::why(did) } else { None };
        (it.wrong, it.came) = (why.map_or_else(|| came_wrong(item), Into::into), String::new());
    }
    if broken || under != OpenPlace::No {
        (it.last, it.more) = lines(item);
        it.inked = inked(item, &it.last);
    }
    (it.broken, it.under) = (broken, under);
    let all = match &item.body {
        Body::Call(call) => Some((&*call.target, &*call.out)),
        Body::Did(did) => Some((&*did.name, did.no.as_deref().filter(|_| !did.found_nothing()).unwrap_or_default())),
        _ => None,
    };
    it.open =
        all.filter(|_| open).map(|(whole, out)| Opened { whole: whole.trim().into(), out: out.trim_end().into() });
    Some(it)
}

/// What steps have in common that follow each other, so that one line says them all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind<'a> {
    Reads,
    Searches,
    Pages,
    /// Lines of this file.
    Changes(&'a str),
    /// This command.
    Runs(&'a str),
}

/// So many different commands in a row have a line of their own.
const COMMANDS: usize = 3;
/// A command of at most so many letters is a name.
const NAMED: usize = 40;

/// Whether a person reads this command as a name. Several in one line of a shell have none.
pub(crate) fn is_a_name(command: &str) -> bool {
    let command = command.trim();
    !command.is_empty()
        && !command.contains(['|', '&', ';', '>', '<', '$', '`', '\n'])
        && command.chars().count() <= NAMED
}

/// Nothing: it stands for itself. So does all that runs, that failed or that says nothing of what it was about.
pub(crate) fn kind(item: &Item) -> Option<Kind<'_>> {
    let Body::Call(call) = &item.body else { return None };
    let alone = call.state != CallState::Done
        || crate::story::failed(item)
        || call.is_in_nova()
        || call.picture.is_some()
        || call.target.trim().is_empty()
        || crate::kept::is_a_number_of_files(call);
    if alone {
        return None;
    }
    Some(match call.tool {
        Tool::Read => Kind::Reads,
        Tool::Search => Kind::Searches,
        Tool::Web => Kind::Pages,
        Tool::Write => Kind::Changes(&call.target),
        Tool::Run => Kind::Runs(&call.target),
        Tool::Agent | Tool::Other(_) => return None,
    })
}

/// These steps, each with those before it that one line says as well. Nothing for one that stands for itself.
pub(crate) fn bunches<'a>(steps: &[(&'a Item, Option<Kind<'a>>)]) -> Vec<Vec<&'a Item>> {
    let mut all: Vec<(Option<Kind>, Vec<&Item>)> = vec![];
    for (item, kind) in steps {
        match all.last_mut().filter(|it| kind.is_some() && it.0 == *kind) {
            Some(it) => it.1.push(item),
            None => all.push((*kind, vec![item])),
        }
    }
    let runs = |it: &(Option<Kind>, Vec<&Item>)| matches!(it.0, Some(Kind::Runs(_)));
    let mut rows = vec![];
    let mut at = 0;
    while at < all.len() {
        let many = all[at..].iter().take_while(|it| runs(it)).count();
        if many > COMMANDS {
            rows.push(all[at..at + many].iter().flat_map(|it| it.1.iter().copied()).collect());
        } else {
            rows.extend(all[at..at + many.max(1)].iter().map(|it| it.1.clone()));
        }
        at += many.max(1);
    }
    rows
}

/// "pay.rs, order.rs and 3 more": the first two of them.
fn names(all: impl Iterator<Item = String>) -> String {
    let mut names: Vec<String> = vec![];
    for name in all {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.len() > 2 {
        let more = names.split_off(2).len();
        names.push(format!("{more} more"));
    }
    words::and(names)
}

/// One line for all of these. `newest` is that of the one whose words stand under it, else of the last.
pub(crate) fn bunch(items: &[&Item], newest: Now, shows: bool) -> Now {
    let calls = || items.iter().filter_map(|i| if let Body::Call(call) = &i.body { Some(call) } else { None });
    let (Some(first), Some(last)) = (items.first(), calls().last()) else { return newest };
    let short = |call: &Call| words::short(&call.tool, &call.target);
    let same = calls().all(|it| it.target == last.target);
    let n = items.len();
    // Of several commands the last one is named by itself, and one that ran again and again as its own line has it.
    let code = match last.tool {
        Tool::Run if same => newest.code.clone(),
        Tool::Run => nova_model::shown_command(&last.target),
        _ => String::new(),
    };
    let did = match last.tool {
        Tool::Read => format!("Read {}", names(calls().map(short))),
        Tool::Search if same => format!("{}, {n} times", newest.did),
        Tool::Search => {
            // A pattern that only a program reads is one more, and has no name.
            let plain = |it: &&Call| words::searched_in("", &it.target).starts_with(" for ");
            let (named, other): (Vec<_>, Vec<_>) = calls().partition(plain);
            let all = named.iter().chain(&other).map(|it| it.target.trim().to_owned());
            match named.len() {
                0 => format!("Searched the project, {n} times"),
                1 => format!("Searched the project for {} and {} more", named[0].target.trim(), n - 1),
                _ => format!("Searched the project for {}", names(all)),
            }
        }
        Tool::Web if same => format!("{}, {n} times", newest.did),
        Tool::Web => format!("{} {}", words::verb(&last.tool, CallState::Done), names(calls().map(short))),
        Tool::Write => newest.did.clone(),
        // Its end fades when it is long, so how often stands before it.
        _ if same && !code.is_empty() => format!("{n} times {code}"),
        _ if same => format!("{}, {n} times", words_of(last, &newest)),
        _ if code.is_empty() => format!("Ran {n} commands"),
        _ => format!("Ran {n} commands, last {code}"),
    };
    let changes = crate::story::changes(items.iter().copied()).filter(|it| it.added + it.removed > 0);
    let came = if matches!(last.tool, Tool::Run) { came(items[n - 1]) } else { String::new() };
    let last_at = items[n - 1].at;
    let since = if newest.under == OpenPlace::No { last_at } else { newest.since };
    Now {
        id: first.id,
        says: did.clone(),
        did,
        code,
        came,
        changes,
        since,
        open: None,
        many: n,
        shows,
        leads: None,
        ..newest
    }
}

/// What the last run of a command did, in the words of its line.
fn words_of(last: &Call, newest: &Now) -> String {
    says(last).map_or_else(|| newest.did.clone(), |it| it[1].clone())
}

/// So many lines of what a step says stand under it.
const LINES: usize = 5;

/// Of a command the last lines, of a search its first hits, of a change the first lines that came or went, and how many more there
/// are of those. They stand there without a press, so they hold no key.
fn lines(item: &Item) -> (Vec<String>, usize) {
    let Body::Call(call) = &item.body else { return Default::default() };
    let own = |all: Vec<&str>| nova_model::shown_lines(&call.out, all.into_iter().map(str::trim_end));
    let all = || call.out.lines().filter(|it| !it.trim().is_empty());
    match call.tool {
        Tool::Write if words::lines_of(call).is_some() => {
            let mut new = all().filter(|it| it.starts_with(['+', '-']) && !it[1..].trim().is_empty());
            let first = own(new.by_ref().take(LINES).collect());
            (first, new.count())
        }
        Tool::Search => (own(all().take(LINES).collect()), 0),
        Tool::Run => {
            let mut last: Vec<_> = all().rev().take(LINES).collect();
            last.reverse();
            (own(last), 0)
        }
        _ => Default::default(),
    }
}

/// The colours of these lines, when they are those that its program coloured. One that is shown without its key has none.
fn inked(item: &Item, last: &[String]) -> Vec<String> {
    let Body::Call(call) = &item.body else { return vec![] };
    let bare = |line: &String| nova_model::inks(line).iter().map(|it| it.1).collect::<String>();
    let all: Vec<_> = call.out.lines().rev().filter(|it| !it.trim().is_empty()).take(last.len()).collect();
    let same = call.inked.len() == all.len()
        && call.inked.iter().zip(all.iter().rev()).all(|(ink, line)| line.starts_with(bare(ink).trim_end()));
    if call.tool != Tool::Run || !same {
        return vec![];
    }
    let plain = all.iter().rev().zip(last).map(|(line, shown)| line.trim_end() == shown);
    let of = |((ink, plain), shown): ((&String, bool), &String)| if plain { ink.clone() } else { shown.clone() };
    call.inked.iter().zip(plain).zip(last).map(of).collect()
}

fn many(says: &str, n: usize) -> String {
    if n > 1 { format!("{says} {n} times") } else { says.into() }
}

/// So many parts has the one line, with the one for all that has no name.
const PARTS: usize = 3;

/// What a step counts as in the one line.
#[derive(Clone, Copy)]
enum Counts<'a> {
    Refused,
    /// It only looked in a service.
    Looked,
    Tool(&'a Tool),
    Command(For),
    /// A command that did not come to its end, or not yet: it still runs.
    Ended {
        no: bool,
    },
    /// It looked for something that is not there.
    Missed,
    Did(What),
}

impl<'a> Counts<'a> {
    /// Nothing: what it did in its place says it.
    fn of(item: &'a Item, known: &Known) -> Option<Self> {
        Some(match &item.body {
            Body::Call(call) if call.is_in_nova() => return None,
            Body::Call(call) if call.is_refused() => Self::Refused,
            Body::Call(_) if known.looks.is_some() => Self::Looked,
            Body::Call(call) => match call.tool {
                Tool::Run => match call.state {
                    _ if matches!(known.what, For::Script | For::Other) => Self::Command(known.what),
                    CallState::Running => Self::Ended { no: false },
                    CallState::CutOff => Self::Ended { no: true },
                    _ => Self::Command(known.what),
                },
                Tool::Search => Self::Command(For::Search),
                _ => Self::Tool(&call.tool),
            },
            Body::Did(_) if crate::chat::is_blank(item) => return None,
            Body::Did(did) if words::missed(did) => Self::Missed,
            Body::Did(did) => Self::Did(did.what),
            _ => return None,
        })
    }

    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Refused, Self::Refused) | (Self::Looked, Self::Looked) | (Self::Missed, Self::Missed) => true,
            (Self::Tool(a), Self::Tool(b)) => words::is_same(a, b),
            (Self::Command(a), Self::Command(b)) => a == b,
            (Self::Did(a), Self::Did(b)) => a == b,
            (Self::Ended { no: a }, Self::Ended { no: b }) => a == b,
            _ => false,
        }
    }

    /// What counts most stands first. Nothing: it has no name that says anything.
    fn place(self) -> Option<usize> {
        Some(match self {
            Self::Command(For::Script | For::Other) => return None,
            Self::Refused => 0,
            Self::Looked => 1,
            Self::Tool(Tool::Other(_)) => 2,
            Self::Command(For::Tests) => 3,
            Self::Command(For::Build) => 4,
            Self::Ended { .. } => 5,
            Self::Tool(Tool::Write) => 6,
            Self::Did(_) | Self::Missed => 7,
            Self::Command(For::Search) => 8,
            Self::Tool(_) => 9,
            Self::Command(For::Packages) => 10,
            Self::Command(For::Git) => 11,
        })
    }

    fn says(self, all: &[&Item], kept: &Kept) -> String {
        let n = all.len();
        match self {
            Self::Refused => format!("{} not allowed", words::many(n, "step", "steps")),
            Self::Ended { no: true } => format!("{} {}", words::many(n, "step", "steps"), words::HALTED),
            Self::Ended { no: false } => format!("{} still running", words::many(n, "step", "steps")),
            Self::Looked => {
                let mut places: Vec<String> = vec![];
                for it in all.iter().filter_map(|i| kept.get(i).into_owned().looks) {
                    if !places.contains(&it) {
                        places.push(it);
                    }
                }
                let last = places.pop().unwrap_or_default();
                let more = if places.is_empty() { String::new() } else { format!("{} and ", places.join(", ")) };
                format!("looked in {more}{last}")
            }
            Self::Command(For::Tests) => many("ran tests", n),
            Self::Command(For::Build) => many("built the project", n),
            Self::Command(For::Packages) => "installed packages".into(),
            Self::Command(For::Git) => many("used Git", n),
            Self::Command(_) => many("searched", n),
            Self::Tool(_) | Self::Did(_) | Self::Missed => {
                let says = words::activity(all.iter().copied(), false);
                let first = says.chars().next().map_or(0, char::len_utf8);
                // "ChatGPT" and the like stand behind their verb, so the first word is always one.
                says[..first].to_lowercase() + &says[first..]
            }
        }
    }
}

/// Where it only looked, by the name of that place.
pub(crate) fn looked(item: &Item) -> Option<String> {
    let Body::Call(Call { tool: Tool::Other(name), .. }) = &item.body else { return None };
    used::service(name).filter(|it| it.2.looks()).map(|it| it.1)
}

/// In words what these were, and at the right edge what came of them. `wrong`: all of them went wrong.
pub(crate) fn quiet(items: &[&Item], wrong: bool, kept: &Kept) -> (String, String) {
    let call = |i: &&&Item| matches!(i.body, Body::Call(_));
    let figure = if wrong {
        items.iter().rev().find(call).map(|i| came_wrong(i))
    } else {
        items.iter().rev().filter(call).find_map(|i| match kept.get(i) {
            Cow::Borrowed(it) => it.figure.clone(),
            Cow::Owned(it) => it.figure,
        })
    };
    let figure = figure.unwrap_or_default();
    // One that says what it is for says it best.
    if let [one] = items
        && let Some(why) = crate::story::why(one)
    {
        return (why.to_owned(), figure);
    }
    let mut parts: Vec<(Counts, Vec<&Item>)> = vec![];
    for item in items.iter().copied() {
        let Some(is) = Counts::of(item, &kept.get(item)) else { continue };
        match parts.iter_mut().find(|it| it.0.is(is)) {
            Some(it) => it.1.push(item),
            None => parts.push((is, vec![item])),
        }
    }
    if parts.is_empty() {
        return (words::activity(items.iter().copied(), false), figure);
    }
    let all: usize = parts.iter().map(|it| it.1.len()).sum();
    parts.retain(|it| it.0.place().is_some());
    parts.sort_by_key(|it| it.0.place());
    let named: usize = parts.iter().map(|it| it.1.len()).sum();
    // The rest is one part as well.
    parts.truncate(if parts.len() > PARTS || named < all { PARTS - 1 } else { PARTS });
    let more = all - parts.iter().map(|it| it.1.len()).sum::<usize>();
    let says = parts.iter().map(|it| it.0.says(&it.1, kept)).collect::<Vec<_>>().join(", ");
    let says = match (says.is_empty(), more) {
        // What failed is not more of anything.
        (true, _) if wrong => words::many(more, "step", "steps"),
        (true, _) => words::many(more, "more step", "more steps"),
        (_, 0) => says,
        _ => format!("{says} and {}", words::many(more, "more step", "more steps")),
    };
    (words::capital(&says), figure)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(items: &[&Item], wrong: bool) -> (String, String) {
        super::quiet(items, wrong, &Kept::default())
    }

    fn ran(target: &str) -> Item {
        Item {
            body: Body::Call(Call {
                tool: Tool::Run,
                target: target.into(),
                state: CallState::Done,
                ..Call::default()
            }),
            id: nova_model::ItemId::new(),
            thing: nova_model::ThingId::new(),
            n: 1,
            rev: 1,
            at: 1,
            run: None,
            stands: None,
        }
    }

    /// One place is open, under the newest step that has something to show. The one before it closes in the moment in which that
    /// opens, and what comes and goes at once takes it from nobody.
    #[test]
    fn the_open_place_goes_on_to_the_next_step_that_has_something_to_show() {
        let all: Vec<_> = [(1_000, "one"), (2_000, ""), (3_000, "three"), (3_100, "four"), (3_200, "five")]
            .iter()
            .map(|(at, out)| {
                let mut it = ran("npm test");
                it.at = *at;
                if let Body::Call(call) = &mut it.body {
                    call.out = (*out).into();
                }
                it
            })
            .collect();
        let of = |n: usize| {
            let items: Vec<_> = all[..n].iter().collect();
            let at = |id| all.iter().position(|it| it.id == id).unwrap();
            places(&items).into_iter().map(|it| (at(it.0), it.1)).collect::<Vec<_>>()
        };
        assert_eq!(of(0), []);
        assert_eq!(of(1), [(0, OpenPlace::Yes)]);
        assert_eq!(of(2), [(0, OpenPlace::Yes)], "it has nothing to show");
        assert_eq!(of(3), [(2, OpenPlace::Yes), (0, OpenPlace::Until(3_300))]);
        assert_eq!(of(4), [(3, OpenPlace::Yes), (0, OpenPlace::Until(3_400))], "the third was over at once");
        assert_eq!(of(5), [(4, OpenPlace::Yes), (0, OpenPlace::Until(3_500))]);
    }

    #[test]
    fn tests_of_which_some_failed_do_not_say_how_many_passed() {
        let says = |results: &[&str]| {
            let mut all: Vec<_> = results.iter().map(|_| ran("npm test")).collect();
            for (item, result) in all.iter_mut().zip(results) {
                if let Body::Call(call) = &mut item.body {
                    call.result = (*result).into();
                }
            }
            quiet(&all.iter().collect::<Vec<_>>(), false).1
        };
        assert_eq!(says(&["46 passed, 2 failed"]), "2 failed");
        assert_eq!(says(&["46 passed, 2 failed", "48 passed, 0 failed"]), "48 passed", "the newest counts");
        assert_eq!(says(&["12 passed"]), "12 passed");
    }

    /// "Ran the tests" says that they came to an end.
    #[test]
    fn what_still_runs_or_was_stopped_is_not_said_as_done() {
        let is = |target: &str, state| {
            let mut it = ran(target);
            if let Body::Call(call) = &mut it.body {
                call.state = state;
            }
            it
        };
        for (all, says) in [
            (&[("npm test", CallState::Running)][..], "1 step still running"),
            (&[("npm test", CallState::CutOff)], "1 step stopped"),
            (&[("npm test", CallState::Done), ("npm run build", CallState::CutOff)], "Ran tests, 1 step stopped"),
            (&[("ls", CallState::Done), ("npm test", CallState::Running)], "1 step still running and 1 more step"),
            (&[("npm test", CallState::Failed)], "Ran tests"),
        ] {
            let all: Vec<_> = all.iter().map(|it| is(it.0, it.1)).collect();
            assert_eq!(quiet(&all.iter().collect::<Vec<_>>(), false).0, says);
        }
    }

    #[test]
    fn a_command_is_said_by_what_it_is_for_only_where_that_is_sure() {
        let says = |all: &[&str]| {
            let all: Vec<_> = all.iter().map(|it| ran(it)).collect();
            quiet(&all.iter().collect::<Vec<_>>(), false).0
        };
        for (command, words) in [
            ("npm test -- receipt 2>&1 | tail -20", "Ran tests"),
            ("cd shop && CI=1 npm run test:unit", "Ran tests"),
            ("cargo nextest run -p till", "Ran tests"),
            ("npm run build", "Built the project"),
            ("git diff --stat && git diff src/a.ts", "Used Git"),
            ("rg -n \"npm test\" src", "Searched"),
            ("node scripts/export.mjs --month 11", "1 more step"),
            ("npm ci", "Installed packages"),
            // These could be anything.
            ("node -e \"test()\"", "1 more step"),
            ("npm test; rm -rf dist", "1 more step"),
            ("./test", "1 more step"),
            ("sleep 5", "1 more step"),
            // What takes what was found can do anything with it.
            ("rg -l old src | xargs rm", "1 more step"),
            ("rg -l old src | xargs sed -i s/old/new/", "1 more step"),
            ("grep -r old . | sed -i s/a/b/ notes", "1 more step"),
            ("rg old || rm -rf src", "1 more step"),
            ("npm test & rm -rf dist", "1 more step"),
            ("rg \"$(rm -rf dist)\" src", "1 more step"),
            ("rg 'never closed | xargs rm", "1 more step"),
            // Signs in quotes part nothing.
            ("rg -n \"old|new; rm\" src | sort | head -5", "Searched"),
            ("rg old src | sed -n 1,20p", "Searched"),
            ("npm test 2>&1 || true", "Ran tests"),
        ] {
            assert_eq!(says(&[command]), words, "{command}");
        }
        assert_eq!(
            says(&["npm test", "ls", "npm test", "git add a", "pwd"]),
            "Ran tests 2 times, used Git and 2 more steps"
        );
        // What counts comes first, and at most three parts.
        let many = [
            "rg a",
            "node a.mjs",
            "git add a",
            "node b.mjs",
            "ls",
            "rg b",
            "git status",
            "npm ci",
            "pwd",
            "npm test",
            "npm run build",
        ];
        assert_eq!(says(&many), "Ran tests, built the project and 9 more steps");
        assert_eq!(says(&["ls", "node a.mjs", "pwd", "cat a"]), "4 more steps");
        assert_eq!(says(&["npm test", "npm run build", "npm test"]), "Ran tests 2 times, built the project");
    }

    /// Of the second reader: what is said is what was done, for each line that is not so one by one.
    #[test]
    fn reader_a_command_never_says_what_it_did_not_do() {
        let mut wrong = vec![];
        for (command, never) in [
            ("cargo nextest list", "Ran tests"),
            ("cargo test --no-run", "Ran tests"),
            ("pytest --collect-only", "Ran tests"),
            ("npx playwright test --list", "Ran tests"),
            ("npx jest --init", "Ran tests"),
            ("npm run test:reset-db", "Ran tests"),
            ("npm run build:clean", "Built the project"),
            ("xcodebuild test -scheme Shop", "Built the project"),
            ("xcodebuild -list", "Built the project"),
            ("xcodebuild clean", "Built the project"),
            ("echo '{}' > src/config.json && npm test", "Ran tests"),
            ("echo x > .env; npm test", "Ran tests"),
            ("rg TODO src > TODO.md", "Searched"),
            ("grep -v KEY .env > .env.new", "Searched"),
            ("rg old src | sort > list.txt", "Searched"),
            ("rg -l old | sed -Ei s/a/b/ notes.md", "Searched"),
            ("npm test -- a &rm -rf dist", "Ran tests"),
            ("npm ci --dry-run", "Installed packages"),
        ] {
            let says = quiet(&[&ran(command)], false).0;
            if says == never {
                wrong.push(format!("{command}: {says}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    fn went(mut item: Item, tool: Tool, state: CallState, result: &str) -> Item {
        if let Body::Call(call) = &mut item.body {
            (call.tool, call.state, call.result) = (tool, state, result.into());
        }
        item
    }

    /// Of the second reader: something failed, and only something else went well after it.
    #[test]
    fn reader_what_failed_is_put_right_only_by_the_same_one() {
        let linear = || Tool::Other("mcp__linear__create_issue".into());
        let mut wrong = vec![];
        for (tool, failed, well) in [
            (Tool::Run, "npm run build", "npm run lint"),
            (Tool::Run, "node scripts/deploy.mjs", "node scripts/list.mjs"),
            (Tool::Run, "cargo test -p till", "cargo test -p shop"),
            (Tool::Run, "git push", "git status"),
            (Tool::Run, "npm run build && ./deploy.sh", "npm run build && ./list.sh"),
            (Tool::Run, "npm run build | tail -5", "npm run lint | tail -5"),
            (Tool::Write, "src/a.ts", "src/b.ts"),
            (Tool::Read, "src/a.ts", "src/b.ts"),
            (linear(), "Receipt is short", "Print is slow"),
            (Tool::Agent, "Check the shop", "Check the till"),
            (Tool::Agent, "", ""),
        ] {
            let all = [
                went(ran(failed), tool.clone(), CallState::Failed, "exit 2"),
                went(ran(well), tool.clone(), CallState::Done, ""),
            ];
            if crate::story::still_wrong(all.iter()).is_empty() {
                wrong.push(format!("{tool:?}: {failed:?} counts as put right by {well:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
