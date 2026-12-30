//! A turn that is over, opened: the chapters of what it did. A chapter begins where the agent says what it does next, and has
//! that for its name. Opened it has its steps, those of a kind that stand together in one line. Where the agent said
//! nothing the steps stand by themselves.

use crate::{
    chat::{Away, Chat, Made, Part, RowId, has_picture, is_blank, read_picture, was_stopped},
    words,
};
use nova_model::{
    AskKind, AskState, Body, Call, CallState, Changes, Item, ItemId, StepName, Tool, step_name, tools::What,
};
use std::collections::{HashMap, HashSet};

/// So many lines stand there at once. The rest is behind one more.
const LINES: usize = 8;
/// More thoughts than this in one stretch are one line that opens, or they bury what was done.
pub(crate) const THOUGHTS: usize = 3;

/// One row of it, at the place of its item.
pub(crate) struct Told {
    pub n: u64,
    pub order: u32,
    pub id: RowId,
    /// How deep it stands. The first is 1.
    pub inside: u8,
    pub made: Option<Made>,
    /// The places it is made of.
    pub of: Vec<u64>,
}

/// Steps that are the same, or one.
struct Step<'a> {
    at: &'a Item,
    all: Vec<&'a Item>,
}

pub(crate) fn is_thought(item: &Item) -> bool {
    matches!(item.body, Body::Thought { .. })
}

fn is_words(item: &Item) -> bool {
    matches!(item.body, Body::Words { .. })
}

/// What it said or thought, and not what it did.
fn is_quiet(item: &Item) -> bool {
    matches!(item.body, Body::Words { .. } | Body::Thought { .. })
}

fn call(item: &Item) -> Option<&Call> {
    if let Body::Call(call) = &item.body { Some(call) } else { None }
}

/// The person chose one of several ways. A yes to a command is a part of that command, and what is still open stands by itself.
fn decided(item: &Item) -> bool {
    matches!(&item.body, Body::Ask(ask) if ask.state != AskState::Open && matches!(ask.kind, AskKind::Choice { .. }))
}

/// It opened a page, a file or a terminal.
pub(crate) fn is_opened(item: &Item) -> bool {
    matches!(&item.body, Body::Did(did) if did.what == What::Opened)
}

/// Its agent says in a sentence what it is for.
pub(crate) fn says_why(item: &Item) -> bool {
    call(item).is_some_and(|it| words::purpose(it).is_some())
}

/// Steps that stand together and have the same one share a line. Of what was opened there is no tool, and one that says
/// what it is for stands by itself.
fn groups<'a>(step: &Step<'a>, alone: bool) -> Option<Option<&'a Tool>> {
    if is_opened(step.at) {
        return Some(None);
    }
    let tool = &call(step.at).filter(|_| !says_why(step.at))?.tool;
    let shares = if *tool == Tool::Run { alone } else { *tool != Tool::Agent };
    shares.then_some(Some(tool))
}

/// Also when the last command of several went well: `npm test | tail` says "2 failed" and ends without a fault.
pub(crate) fn failed(item: &Item) -> bool {
    match &item.body {
        Body::Call(call) => {
            call.state == CallState::Failed
                || counted(&call.result, words::FAILED).is_some_and(|it| !it.starts_with("0 "))
        }
        Body::Did(did) => did.no.is_some() && !did.found_nothing(),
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
    // Its pieces come with as much air as its program likes.
    let mut lines: Vec<_> = rest.trim().lines().map(str::trim_end).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    (name, lines.join("\n"))
}

/// Steps with the same one are one line. Nothing: it stands alone.
fn same(item: &Item) -> Option<String> {
    match &item.body {
        // Without a word about what, two of them can be about two things.
        Body::Call(Call { tool: Tool::Other(_), target, .. }) if target.is_empty() => None,
        Body::Call(call) if call.tool != Tool::Agent => Some(format!("{:?} {}", call.tool, call.target)),
        Body::Did(_) if has_picture(item) => Some("seen".into()),
        Body::Did(did) if did.said.is_some() || did.sorted.is_some() => None,
        Body::Did(did) => Some(format!("{} {}", did.verb(), words::named(did))),
        _ => None,
    }
}

/// A failure is put right by a later step with the same one that went well: "npm test" for "npm test -- pay".
fn aim(item: &Item) -> Option<String> {
    match &item.body {
        Body::Call(call) if call.tool == Tool::Run => {
            let command = call.target.rsplit_once("&& ").map_or(&*call.target, |it| it.1);
            let mut words = command.split_whitespace();
            let first = words.next().unwrap_or_default();
            let what = words.next().filter(|it| {
                it.starts_with(char::is_alphabetic) && it.chars().all(|c| c.is_alphanumeric() || ":_-".contains(c))
            });
            Some(format!("run {first} {}", what.unwrap_or_default()))
        }
        Body::Call(call) => Some(format!("{:?}", call.tool)),
        Body::Did(did) => Some(format!("{:?}", did.what)),
        _ => None,
    }
}

/// What failed and was not put right by anything after it.
pub(crate) fn still_wrong<'a>(items: impl DoubleEndedIterator<Item = &'a Item>) -> HashSet<ItemId> {
    let (mut well, mut wrong) = (HashSet::new(), HashSet::new());
    for item in items.rev() {
        let Some(aim) = aim(item) else { continue };
        if failed(item) {
            if !well.contains(&aim) {
                wrong.insert(item.id);
            }
        } else if !call(item).is_some_and(|it| was_stopped(it) || it.state == CallState::Running) {
            well.insert(aim);
        }
    }
    wrong
}

/// Steps with one tool in one line, and how they went. Without a tool they are thoughts.
pub(crate) fn of_a_kind(tool: Option<&Tool>, items: &[&Item], open: bool) -> Made {
    let calls: Vec<_> = items.iter().filter_map(|i| call(i)).collect();
    let failed = items.iter().filter(|i| failed(i)).count();
    let failed = (failed > 0).then(|| format!("{failed} {}", words::FAILED));
    let opened: Vec<_> = items
        .iter()
        .filter_map(|i| if let Body::Did(did) = &i.body { Some(did).filter(|_| is_opened(i)) } else { None })
        .collect();
    let says = match tool {
        Some(tool) => words::kind_of_work(tool, &calls),
        None if !opened.is_empty() => words::opened(&opened),
        None => words::many(items.len(), "thought", "thoughts"),
    };
    Made::Kind {
        says,
        failed,
        changes: changes(items.iter().copied()),
        reads: items.iter().filter(|i| read_picture(i).is_some()).map(|i| i.n).collect(),
        open,
    }
}

/// "14 passed" out of "14 passed, 2 skipped".
fn counted(result: &str, what: &str) -> Option<String> {
    let words: Vec<_> = result.split_whitespace().collect();
    let at = words.windows(2).position(|it| {
        it[1].trim_end_matches([',', ';', '.', ')']) == what && it[0].chars().all(|c| c.is_ascii_digit())
    })?;
    Some(format!("{} {what}", words[at]))
}

/// A chapter as its line says it.
struct Says {
    name: String,
    wrong: bool,
    figure: String,
    changes: Option<Changes>,
}

impl Chat {
    /// All rows of what was put away in `it`, in their order.
    pub(crate) fn story(&self, it: &Away) -> Vec<Told> {
        let all = (it.first..=it.last).filter_map(|n| self.at(n));
        let all: Vec<_> = all.filter(|i| !is_blank(i) && !self.is_told(i)).collect();
        let is_in = |i: &Item| self.is_away(i.n, it) && !decided(i);
        let wrong = still_wrong(all.iter().copied().filter(|i| is_in(i)));
        let mut chapters: Vec<Vec<&Item>> = vec![vec![]];
        let (mut told, mut cut) = (vec![], false);
        for item in all {
            if !is_in(item) {
                // What stands there by itself belongs to the words before it.
                cut = chapters.last().is_some_and(|it| it.iter().any(|i| is_words(i)));
                if decided(item) {
                    let id = RowId { item: item.id, part: Part::Item };
                    told.push(Told { n: item.n, order: ITEM, id, inside: 1, made: None, of: vec![item.n] });
                }
                continue;
            }
            if is_words(item) && (cut || chapters.last().is_some_and(|it| it.iter().any(|i| !is_quiet(i)))) {
                chapters.push(vec![]);
                cut = false;
            }
            chapters.last_mut().into_iter().for_each(|it| it.push(item));
        }
        if let [only] = &chapters[..]
            && !only.iter().any(|i| is_words(i))
        {
            self.lines(only, true, 1, &mut told);
            told.sort_by_key(|it| (it.n, it.order));
            return told;
        }
        // The last pictures stay in sight.
        let last = chapters.iter().rposition(|it| it.iter().any(|i| has_picture(i)));
        for (at, it) in chapters.iter().enumerate() {
            self.chapter(it, &wrong, last == Some(at), &mut told);
        }
        told.sort_by_key(|it| (it.n, it.order));
        told
    }

    fn chapter(&self, items: &[&Item], wrong: &HashSet<ItemId>, stays: bool, told: &mut Vec<Told>) {
        let Some(first) = items.first() else { return };
        let text =
            |i: &&Item| if let Body::Words { text, .. } = &i.body { Some((i.id, step_name(text)?)) } else { None };
        let mut names: Vec<(ItemId, StepName)> = items.iter().filter_map(text).collect();
        // What it is about to do says more than what it found.
        let at = names.iter().position(|it| it.1.next).unwrap_or(0);
        let named = if names.is_empty() { None } else { Some(names.swap_remove(at)) };
        let id = RowId { item: first.id, part: Part::Chapter };
        let open = self.is_open(id);
        let Says { name, wrong, figure, changes } = says(items, named.as_ref().map(|it| &*it.1.name), wrong);
        told.push(Told {
            n: first.n,
            order: 1,
            id,
            inside: 1,
            made: Some(Made::Chapter { name, wrong, figure, changes, open }),
            of: vec![],
        });
        if !open {
            if stays {
                let seen: Vec<_> = items.iter().copied().filter(|i| has_picture(i)).collect();
                self.lines(&seen, false, 2, told);
            }
            return;
        }
        let mut below = vec![];
        for item in items.iter().filter(|i| is_words(i)) {
            let rest = named.as_ref().filter(|it| it.0 == item.id).map(|it| it.1.rest.clone());
            if rest.as_ref().is_some_and(String::is_empty) {
                continue;
            }
            let id = RowId { item: item.id, part: Part::Item };
            below.push(Told { n: item.n, order: ITEM, id, inside: 2, made: rest.map(Made::Says), of: vec![item.n] });
        }
        let steps: Vec<_> = items.iter().copied().filter(|i| !is_words(i)).collect();
        self.lines(&steps, false, 2, &mut below);
        below.sort_by_key(|it| (it.n, it.order));
        told.extend(below);
    }

    /// `alone`: no chapter is over them, so commands are told by their number as well.
    fn lines(&self, items: &[&Item], alone: bool, inside: u8, told: &mut Vec<Told>) {
        let (mut steps, mut places): (Vec<Step>, HashMap<String, usize>) = (vec![], HashMap::new());
        for item in items {
            let at = same(item).map_or(steps.len(), |same| *places.entry(same).or_insert(steps.len()));
            match steps.get_mut(at) {
                None => steps.push(Step { at: item, all: vec![item] }),
                Some(step) => step.all.push(item),
            }
        }
        let mut thoughts = vec![];
        if steps.iter().filter(|it| is_thought(it.at)).count() > THOUGHTS {
            (thoughts, steps) = steps.into_iter().partition(|it| is_thought(it.at));
        }
        self.line(&thoughts, inside, told);
        let all: Vec<_> = steps
            .chunk_by(|a, b| match (groups(a, alone), groups(b, alone)) {
                (Some(Some(a)), Some(Some(b))) => words::is_same(a, b),
                (a, b) => a.is_some() && a == b,
            })
            .collect();
        // One more line takes no more room than one that says so.
        let stand = if all.len() > LINES + 1 { LINES } else { all.len() };
        all[..stand].iter().for_each(|it| self.line(it, inside, told));
        // Pictures are there to be seen, so none is behind it.
        let (seen, rest): (Vec<_>, Vec<_>) = all[stand..].iter().copied().partition(|it| has_picture(it[0].at));
        seen.iter().for_each(|it| self.line(it, inside, told));
        let Some(first) = rest.first().and_then(|it| it.first()) else { return };
        let id = RowId { item: first.at.id, part: Part::Rest };
        let last = rest.iter().flat_map(|it| it.iter()).filter_map(|it| it.all.last().copied());
        let (steps, about, open) = (rest.iter().map(|it| it.len()).sum(), words::work(last), self.is_open(id));
        told.push(Told {
            n: first.at.n,
            order: 2,
            id,
            inside,
            made: Some(Made::Rest { steps, kinds: vec![], reads: vec![], about, open }),
            of: vec![],
        });
        if open {
            rest.iter().for_each(|it| self.line(it, inside, told));
        }
    }

    /// One step, or several of a kind.
    fn line(&self, steps: &[Step], inside: u8, told: &mut Vec<Told>) {
        let mut inside = inside;
        if let [first, _, ..] = steps
            && let tool = call(first.at).map(|it| &it.tool)
            && (tool.is_some() || is_thought(first.at) || is_opened(first.at))
        {
            let id = RowId { item: first.at.id, part: Part::Kind };
            let open = self.is_open(id);
            let last: Vec<_> = steps.iter().filter_map(|it| it.all.last().copied()).collect();
            let mut made = of_a_kind(tool, &last, open);
            if let Made::Kind { changes: sum, reads, .. } = &mut made {
                let all = || steps.iter().flat_map(|it| it.all.iter().copied());
                *sum = changes(all());
                *reads = all().filter(|i| read_picture(i).is_some()).map(|i| i.n).collect();
            }
            told.push(Told { n: first.at.n, order: 3, id, inside, made: Some(made), of: vec![] });
            if !open {
                return;
            }
            inside += 1;
        }
        // Thoughts of a whole stretch stand together under their line.
        let head = steps.first().filter(|it| steps.len() > 1 && is_thought(it.at)).map(|it| it.at.n);
        for (step, order) in steps.iter().zip(4..) {
            let id = RowId { item: step.at.id, part: Part::Item };
            let of: Vec<_> = step.all.iter().map(|i| i.n).collect();
            let made = (of.len() > 1).then(|| Made::Again(of.clone()));
            let (n, order) = head.map_or((step.at.n, ITEM), |n| (n, order));
            told.push(Told { n, order, id, inside, made, of });
        }
    }
}

/// Behind the head, a chapter, a rest and all that a rest opens into, which begin with it.
pub(crate) const ITEM: u32 = 1 << 30;

pub(crate) fn changes<'a>(items: impl Iterator<Item = &'a Item>) -> Option<Changes> {
    let sum = |a: Changes, b: Changes| Changes { added: a.added + b.added, removed: a.removed + b.removed, ..a };
    items.filter_map(|i| crate::words::lines_of(call(i)?)).reduce(sum)
}

/// One figure, and what counts most of it: what failed, else the tests, else the lines, else how much it did.
fn says(items: &[&Item], name: Option<&str>, wrong: &HashSet<ItemId>) -> Says {
    let steps: Vec<_> = items.iter().copied().filter(|i| !is_quiet(i)).collect();
    let calls = || steps.iter().filter_map(|i| call(i));
    let name = name.map_or_else(|| words::work(steps.iter().copied()), Into::into);
    let bad: Vec<_> = steps.iter().copied().filter(|i| wrong.contains(&i.id)).collect();
    // The same one that failed three times failed.
    let many = bad.iter().filter_map(|i| same(i)).collect::<HashSet<_>>().len();
    let tests = |i: &&Item| counted(&call(i)?.result, words::FAILED);
    if many > 0 {
        let one = if many == 1 { bad.last().and_then(tests) } else { None };
        return Says {
            name,
            wrong: true,
            figure: one.unwrap_or_else(|| format!("{many} {}", words::FAILED)),
            changes: None,
        };
    }
    let passed =
        calls().filter(|it| it.state == CallState::Done).filter_map(|it| counted(&it.result, "passed")).next_back();
    let changes =
        if passed.is_none() { changes(steps.iter().copied()).filter(|it| it.added + it.removed > 0) } else { None };
    let figure = match (passed, &changes) {
        (Some(passed), _) => passed,
        (_, Some(_)) => String::new(),
        _ if steps.is_empty() => String::new(),
        _ if steps.iter().any(|i| has_picture(i)) => {
            words::many(steps.iter().filter(|i| has_picture(i)).count(), "picture", "pictures")
        }
        _ => words::many(steps.len(), "step", "steps"),
    };
    Says { name, wrong: false, figure, changes }
}
