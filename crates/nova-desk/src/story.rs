//! A turn that is over, opened: the chapters of what it did. A chapter begins where the agent says what it does next, and has
//! that for its name. Opened it has its steps, those of a kind that stand together in one line. Where the agent said
//! nothing the steps stand by themselves.

use crate::{
    chat::{self, Chat, Made, Part, RowId, has_picture, is_looking, read_picture},
    words,
};
use nova_model::{
    Body, Call, CallState, Changes, Item, ItemId, Ms, Tool,
    tools::{Did, What},
};
use std::collections::{HashMap, HashSet};

/// One row of it, at the place of its item.
pub(crate) struct Told {
    pub n: u64,
    pub order: u32,
    pub id: RowId,
    /// How deep it stands. The first is 1.
    pub inside: u8,
    pub made: Option<Made>,
}

/// So long a command runs until the newest line of what it says stands under it. What is over before that says what came of it.
pub const CARD: Ms = 2_000;

pub(crate) fn is_thought(item: &Item) -> bool {
    matches!(item.body, Body::Thought { .. })
}

/// What it said or thought, and not what it did.
fn is_quiet(item: &Item) -> bool {
    matches!(item.body, Body::Words { .. } | Body::Thought { .. })
}

fn call(item: &Item) -> Option<&Call> {
    if let Body::Call(call) = &item.body { Some(call) } else { None }
}

pub(crate) fn is_opened(item: &Item) -> bool {
    matches!(&item.body, Body::Did(did) if did.what == What::Opened)
}

pub(crate) fn why(item: &Item) -> Option<&str> {
    call(item).and_then(words::purpose)
}

/// Also when the last command of several went well: `npm test | tail` says "2 failed" and ends without a fault.
pub(crate) fn failed(item: &Item) -> bool {
    match &item.body {
        Body::Call(call) => {
            call.state == CallState::Failed && !crate::deeds::found_nothing(call)
                || counted(call.own_result(), words::FAILED).is_some_and(|it| !it.starts_with("0 "))
        }
        Body::Did(did) => did.no.is_some() && !did.found_nothing() && !words::missed(did),
        _ => false,
    }
}

/// A headline that its program gave to a thought: a first line that is bold as a whole.
fn headline(text: &str) -> Option<&str> {
    let line = text.trim_start().lines().next()?.trim();
    line.strip_prefix("**")?.strip_suffix("**").map(str::trim).filter(|it| !it.is_empty() && !it.contains("**"))
}

/// A headline of so many letters is all in its line. A longer one is cut there, and stands whole under it.
const FITS: usize = 90;

/// What a thought is about, and what of it stands under that. Nothing, when that would only be the same again.
pub(crate) fn thought(text: &str) -> (Option<String>, String) {
    let text = text.trim();
    let (name, rest) = match (headline(text), nova_model::first_sentence(text)) {
        (Some(name), _) => (Some(name.to_owned()), text.split_once('\n').map_or("", |it| it.1)),
        // What its line says already is not said again under it, but for a name in it that one can press.
        (_, Some((name, rest))) => {
            let whole = name.chars().count() > FITS || text[..text.len() - rest.len()].contains(['`', '[']);
            (Some(name), if whole { text } else { rest })
        }
        _ => (None, text),
    };
    let bare = |it: &str| it.trim().trim_end_matches(['.', ':', '!', '?', '…']).to_lowercase();
    let rest = if name.as_deref().is_some_and(|it| bare(it) == bare(rest)) { "" } else { rest };
    (name, without_holes(rest))
}

/// Its pieces come with as much air as its program likes.
pub(crate) fn without_holes(text: &str) -> String {
    let mut lines: Vec<_> = text.trim().lines().map(str::trim_end).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n")
}

/// Steps with the same one are one line. Nothing: it stands alone.
fn same(item: &Item) -> Option<String> {
    match &item.body {
        // Without a word about what, two of them can be about two things.
        Body::Call(Call { tool: Tool::Other(_), target, .. }) if target.is_empty() => None,
        Body::Call(call) if crate::kept::is_a_number_of_files(call) => None,
        Body::Call(call) if call.tool != Tool::Agent => Some(format!("{:?} {}", call.tool, call.target)),
        Body::Did(_) if has_picture(item) => Some("seen".into()),
        Body::Did(did) if did.said.is_some() || did.sorted.is_some() => None,
        Body::Did(did) => Some(format!("{} {}", did.verb(), words::named(did))),
        _ => None,
    }
}

/// How many things these are. The same one that failed three times failed once, and one that is like no other is one of its own.
fn things(all: &[&Item]) -> usize {
    let says: Vec<_> = all.iter().map(|i| same(i)).collect();
    says.iter().filter(|it| it.is_none()).count() + says.iter().flatten().collect::<HashSet<_>>().len()
}

#[cfg(test)]
pub(crate) fn still_wrong<'a>(items: impl DoubleEndedIterator<Item = &'a Item>) -> HashSet<ItemId> {
    crate::kept::Kept::default().still_wrong(items)
}

/// "14 passed" out of "14 passed, 2 skipped".
pub(crate) fn counted(result: &str, what: &str) -> Option<String> {
    let words: Vec<_> = result.split_whitespace().collect();
    let at = words.windows(2).position(|it| {
        it[1].trim_end_matches([',', ';', '.', ')']) == what && it[0].chars().all(|c| c.is_ascii_digit())
    })?;
    Some(format!("{} {what}", words[at]))
}

/// A chapter as its line says it.
struct Says {
    wrong: bool,
    figure: String,
    changes: Option<Changes>,
}

impl Chat {
    /// Each step has a line where it was done, with what the agent thought between them, while the turn goes on and when somebody
    /// opens it after that.
    pub(crate) fn goes(&self, items: &[&Item], told: &mut Vec<Told>) {
        let small = |i: &&&Item| match &i.body {
            // What it did in Nova's own place says it.
            Body::Call(call) => call.tool != Tool::Agent && (!call.is_in_nova() || failed(i)),
            Body::Did(did) => is_small(did),
            _ => false,
        };
        let row = |item: &Item| {
            let id = RowId { item: item.id, part: Part::Live };
            let broken = self.wrong.contains(&item.id);
            let Some(mut it) = crate::deeds::step(item, &self.kept, broken, self.is_open(id)) else {
                return alone(item);
            };
            if it.last.is_empty() && it.open.is_none() && self.says_still(item, items) {
                crate::deeds::prints(&mut it, item);
            }
            Told { n: item.n, order: ITEM, id, inside: 2, made: Some(Made::Live(it)) }
        };
        let mut seen: Vec<&Item> = vec![];
        for item in items.iter().copied() {
            // One whose picture is still to come has its place, too: there one sees what it does now. Those that follow each
            // other stand side by side.
            if has_picture(item) || is_looking(item) {
                seen.push(item);
                continue;
            }
            let row = match &item.body {
                Body::Thought { .. } => {
                    let id = RowId { item: item.id, part: Part::Item };
                    // Over, it stands as it came until something newer is there: it gets no lower for its end alone.
                    let last = self.newest().next().is_some_and(|it| it.id == item.id);
                    let live = matches!(item.body, Body::Thought { took, .. } if took.is_none() || last)
                        && self.turn_of(item.n).is_none();
                    let made = Some(Made::Thought { open: self.is_open(id), live });
                    Told { n: item.n, order: ITEM, id, inside: 2, made }
                }
                _ if is_not_let(item) => alone(item),
                Body::Call(call) if call.is_refused() && !call.is_in_nova() => {
                    strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
                    self.quiet(&[item], true, (item.id, item.n), told);
                    continue;
                }
                Body::Call(call) if call.is_in_nova() && !failed(item) => continue,
                _ if small(&&item) => {
                    strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
                    told.push(row(item));
                    continue;
                }
                _ => alone(item),
            };
            strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
            told.push(row);
        }
        strip(&seen, |n| self.turn_began(n), told);
    }

    /// One line in words for all of these, at the end of their stretch, and open all of them under it. `wrong`: it is only for what went wrong. Else it says so of those among them that nothing put right.
    fn quiet(&self, all: &[&Item], wrong: bool, (item, n): (ItemId, u64), told: &mut Vec<Told>) {
        if all.is_empty() {
            return;
        }
        let aside = all.iter().all(|i| is_aside(i));
        let order = if wrong && !aside { ITEM + QUIET } else { ITEM + 2 * QUIET };
        // Both can begin with the same step.
        let id = RowId { item, part: if wrong { Part::Kind } else { Part::Rest } };
        let ((mut says, mut figure), open) = (crate::deeds::quiet(all, wrong, &self.kept), self.is_open(id));
        if !wrong && all.first().is_some_and(|i| self.is_cut(i.n)) {
            says += words::MORE_BEFORE;
        }
        let looks = !wrong && !self.wrong.is_empty();
        let bad: Vec<_> = all.iter().copied().filter(|i| looks && self.wrong.contains(&i.id)).collect();
        if let Some(last) = bad.last() {
            let many = things(&bad);
            figure = if many > 1 { format!("{many} {}", words::FAILED) } else { crate::kept::came_wrong(last) };
        }
        if aside {
            figure = words::ASIDE.into();
        }
        let wrong = wrong && !aside || !bad.is_empty();
        if open && wrong {
            figure.clear();
        }
        let made = Made::Quiet { says, figure, wrong, reads: small(all, open), open };
        told.push(Told { n, order, id, inside: 2, made: Some(made) });
        if open {
            block(all, (n, order + 1), told);
        }
    }
}

/// The person has to do something about it, in the settings of their computer, and its row leads there.
pub(crate) fn is_not_let(item: &Item) -> bool {
    call(item).is_some_and(|it| it.result == nova_model::NOT_LET)
}

/// Its helper did not get to its end, and that is decided.
fn is_aside(item: &Item) -> bool {
    call(item).is_some_and(|it| it.helper.is_some() && it.result == words::ASIDE)
}

/// A row of its own, where it happened.
fn alone(item: &Item) -> Told {
    let id = RowId { item: item.id, part: Part::Item };
    Told { n: item.n, order: ITEM, id, inside: 2, made: None }
}

/// It goes into the one line. Who was put on something, what was said to others and what was sorted have their own.
fn is_small(did: &Did) -> bool {
    did.said.is_none() && did.sorted.is_none() && !matches!(did.what, What::Helper | What::Started)
}

pub(crate) fn words_in(thought: &Item) -> &str {
    if let Body::Thought { text, .. } = &thought.body { text.trim() } else { "" }
}

/// The pictures that it saw stand beside each other, where the first of them is.
fn strip(seen: &[&Item], began: impl Fn(u64) -> Option<Ms>, told: &mut Vec<Told>) {
    let Some(one) = seen.first() else { return };
    let id = RowId { item: one.id, part: Part::Item };
    let of: Vec<_> = seen.iter().map(|i| i.n).collect();
    let made = (of.len() > 1).then(|| Made::Again(of, began(one.n)));
    told.push(Told { n: one.n, order: ITEM, id, inside: 2, made });
}

/// These in a block, at this place and from this order on. What was done again is one of them, and so are thoughts in a row.
fn block(all: &[&Item], (n, from): (u64, u32), told: &mut Vec<Told>) {
    let (mut rows, mut had) = (Vec::<Vec<&Item>>::new(), HashMap::new());
    for item in all.iter().copied() {
        let next = rows.len();
        let at = match chat::says(item) {
            Some(says) => *had.entry(says).or_insert(next),
            None if is_thought(item) && rows.last().is_some_and(|it| is_thought(it[0])) => next - 1,
            None => next,
        };
        if at == next {
            rows.push(vec![]);
        }
        rows[at].push(item);
    }
    for (items, order) in rows.iter().zip(from..) {
        let id = RowId { item: items[0].id, part: Part::Item };
        let of: Vec<_> = items.iter().map(|i| i.n).collect();
        let made = (of.len() > 1).then_some(Made::Again(of, None));
        told.push(Told { n, order, id, inside: BLOCK, made });
    }
}

/// The pictures that stand small under the line of these. Open it leaves them to the lines under it.
pub(crate) fn small(all: &[&Item], open: bool) -> Vec<u64> {
    all.iter().filter(|i| !open && read_picture(i).is_some()).map(|i| i.n).collect()
}

/// Between the lines for all else and what stands under them.
const QUIET: u32 = 1 << 20;
/// How deep the steps stand that lie in one block under their line.
pub const BLOCK: u8 = 3;

/// Behind the head, a chapter, a rest and all that a rest opens into, which begin with it.
pub(crate) const ITEM: u32 = 1 << 30;

pub(crate) fn changes<'a>(items: impl Iterator<Item = &'a Item>) -> Option<Changes> {
    let sum = |a: Changes, b: Changes| Changes { added: a.added + b.added, removed: a.removed + b.removed, ..a };
    items.filter_map(|i| crate::words::lines_of(call(i)?)).reduce(sum)
}

/// What came of the turn that goes on, until now. Nothing of what is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub read: usize,
    pub changed: usize,
    pub lines: (u32, u32),
    pub commands: usize,
    /// How many tests passed in the last run of them, when that went well.
    pub passed: usize,
}

/// The steps of a turn, the newest first.
pub(crate) fn tally<'a>(steps: impl Iterator<Item = &'a Item>) -> Tally {
    let (mut it, mut read, mut changed) = (Tally::default(), HashSet::new(), HashSet::new());
    let mut tests = None;
    for item in steps {
        let Some(call) = call(item).filter(|it| !matches!(it.state, CallState::Running | CallState::Refused)) else {
            continue;
        };
        match call.tool {
            Tool::Read if !failed(item) => _ = read.insert(&*call.target),
            Tool::Write if let Some(lines) = crate::words::lines_of(call).filter(|_| !failed(item)) => {
                changed.insert(&*call.target);
                it.lines = (it.lines.0 + lines.added, it.lines.1 + lines.removed);
            }
            Tool::Run => {
                it.commands += 1;
                let of = |what| counted(call.own_result(), what)?.split(' ').next()?.parse::<usize>().ok();
                if tests.is_none() && (of("passed").is_some() || of(words::FAILED).is_some()) {
                    tests = Some(of("passed").filter(|_| !failed(item)).unwrap_or(0));
                }
            }
            _ => {}
        }
    }
    Tally { read: read.len(), changed: changed.len(), passed: tests.unwrap_or(0), ..it }
}

/// What came of these steps, for their head: what failed and nothing put right, else the tests, else the lines, else what was read.
pub(crate) fn came_of(steps: &[&Item], wrong: &HashSet<ItemId>) -> (bool, String, Option<Changes>) {
    let Says { wrong, figure, changes, .. } = says(steps, wrong);
    if wrong || changes.is_some() || figure.ends_with(" passed") {
        return (wrong, figure, changes);
    }
    let seen = steps.iter().filter(|i| has_picture(i)).count();
    if seen > 0 {
        return (false, words::many(seen, "picture", "pictures"), None);
    }
    let reads = steps.iter().filter(|i| !failed(i)).filter_map(|i| call(i));
    let read = reads
        .filter(|it| it.tool == Tool::Read && it.state == CallState::Done)
        .map(|it| &*it.target)
        .collect::<HashSet<_>>()
        .len();
    let figure = if read > 0 { format!("{} read", words::many(read, "file", "files")) } else { String::new() };
    (false, figure, None)
}

/// One figure, and what counts most of it: what failed, else the tests, else the lines, else how much it did.
fn says(items: &[&Item], wrong: &HashSet<ItemId>) -> Says {
    let steps: Vec<_> = items.iter().copied().filter(|i| !is_quiet(i)).collect();
    let calls = || steps.iter().filter_map(|i| call(i));
    let bad: Vec<_> = steps.iter().copied().filter(|i| wrong.contains(&i.id)).collect();
    let many = things(&bad);
    let tests = |i: &&Item| counted(call(i)?.own_result(), words::FAILED);
    if many > 0 {
        let one = if many == 1 { bad.last().and_then(tests) } else { None };
        return Says { wrong: true, figure: one.unwrap_or_else(|| format!("{many} {}", words::FAILED)), changes: None };
    }
    let passed = calls()
        .filter(|it| it.state == CallState::Done)
        .filter_map(|it| counted(it.own_result(), "passed"))
        .next_back();
    let changes =
        if passed.is_none() { changes(steps.iter().copied()).filter(|it| it.added + it.removed > 0) } else { None };
    let figure = match (passed, &changes) {
        (Some(passed), _) => passed,
        (_, Some(_)) => String::new(),
        _ if steps.is_empty() => String::new(),
        _ if steps.iter().any(|i| has_picture(i)) => {
            words::many(steps.iter().filter(|i| has_picture(i)).count(), "image", "images")
        }
        _ => words::many(steps.len(), "step", "steps"),
    };
    Says { wrong: false, figure, changes }
}
