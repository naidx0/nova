//! A turn that is over, opened: the chapters of what it did. A chapter begins where the agent says what it does next, and has
//! that for its name. Opened it has its steps, those of a kind that stand together in one line. Where the agent said
//! nothing the steps stand by themselves.

use crate::{
    chat::{self, Away, Chat, Made, Part, RowId, has_picture, is_blank, is_looking, read_picture},
    deeds::OpenPlace,
    words,
};
use nova_model::{
    AskKind, AskState, Body, Call, CallState, Changes, Item, ItemId, Ms, StepName, Tool, step_name,
    tools::{Did, What},
};
use std::collections::{HashMap, HashSet};

/// So many chapters with something to see stand open, the last ones.
const OPEN: usize = 4;
/// So many changed files show their lines in one chapter.
const FILES: usize = 2;
/// What came of a call to a service is one figure, or it is not said.
const FIGURE: usize = 24;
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

pub(crate) fn why(item: &Item) -> Option<&str> {
    call(item).and_then(words::purpose)
}

/// Also when the last command of several went well: `npm test | tail` says "2 failed" and ends without a fault.
pub(crate) fn failed(item: &Item) -> bool {
    match &item.body {
        Body::Call(call) => {
            call.state == CallState::Failed && !crate::deeds::found_nothing(call)
                || counted(result(call), words::FAILED).is_some_and(|it| !it.starts_with("0 "))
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

/// What came of a call, in the words of its engine. Empty where that is a number of tests and the call ran none: an older engine
/// took it from whatever a command printed, also from an old log.
pub(crate) fn result(call: &Call) -> &str {
    let is_count = |it: &str| {
        it.split_once(' ').is_some_and(|(many, what)| {
            many.bytes().all(|b| b.is_ascii_digit()) && ["passed", words::FAILED].contains(&what)
        })
    };
    let ran_none = || match call.tool {
        Tool::Run => !nova_model::runs_tests(&call.target),
        // Codex says so of a command that only reads.
        Tool::Read | Tool::Search => true,
        _ => false,
    };
    if call.result.split(", ").all(is_count) && ran_none() { "" } else { &call.result }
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
    name: String,
    wrong: bool,
    figure: String,
    changes: Option<Changes>,
}

impl Chat {
    /// What is still broken stands under a turn that is put away, also when its agent says that all is well. Who failed there
    /// and was set aside since keeps a line, which says that.
    pub(crate) fn broken(&self, it: &Away) -> Vec<Told> {
        let steps = || (it.first..=it.last).filter(|n| self.is_away(*n, it)).filter_map(|n| self.at(n));
        let bad = steps().filter(|i| self.wrong.contains(&i.id)).collect::<Vec<_>>();
        let mut told = vec![];
        for all in [bad, steps().filter(|i| is_aside(i)).collect()] {
            if let Some(first) = all.first() {
                self.quiet(&all, true, (first.id, it.first), &mut told);
            }
        }
        told
    }

    /// All rows of what was put away in `it`, in their order.
    pub(crate) fn story(&self, it: &Away) -> Vec<Told> {
        let all = (it.first..=it.last).filter_map(|n| self.at(n));
        let all: Vec<_> = all.filter(|i| !is_blank(i) && !self.is_told(i) && !self.is_letter(i)).collect();
        let is_in = |i: &Item| self.is_away(i.n, it) && !decided(i);
        let wrong = &self.wrong;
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
            self.content(only, wrong, &mut told);
            told.sort_by_key(|it| (it.n, it.order));
            return told;
        }
        let last = chapters.len() - 1;
        let shows = |at: &usize| *at == last || chapters[*at].iter().any(|i| shows(i));
        let open: HashSet<_> = (0..=last).rev().filter(shows).take(OPEN).collect();
        for (at, it) in chapters.iter().enumerate() {
            self.chapter(it, wrong, open.contains(&at), &mut told);
        }
        told.sort_by_key(|it| (it.n, it.order));
        told
    }

    /// `opens`: it stands open until the person shuts it.
    fn chapter(&self, items: &[&Item], wrong: &HashSet<ItemId>, opens: bool, told: &mut Vec<Told>) {
        let Some(first) = items.first() else { return };
        let text =
            |i: &&Item| if let Body::Words { text, .. } = &i.body { Some((i.id, step_name(text)?)) } else { None };
        let mut names: Vec<(ItemId, StepName)> = items.iter().filter_map(text).collect();
        // What it is about to do says more than what it found.
        let at = names.iter().position(|it| it.1.next).unwrap_or(0);
        let named = if names.is_empty() { None } else { Some(names.swap_remove(at)) };
        let id = RowId { item: first.id, part: Part::Chapter };
        let open = self.is_open(id) != opens;
        let steps: Vec<_> = items.iter().copied().filter(|i| !is_words(i)).collect();
        let mut services: Vec<&'static str> = vec![];
        for it in steps.iter().filter_map(|i| call(i)).filter(|_| !open) {
            let Tool::Other(name) = &it.tool else { continue };
            if let Some((key, ..)) = nova_model::used::service(name)
                && !services.contains(&key)
            {
                services.push(key);
            }
        }
        let Says { name, wrong: bad, figure, changes } = says(items, named.as_ref().map(|it| &*it.1.name), wrong);
        told.push(Told {
            n: first.n,
            order: 1,
            id,
            inside: 1,
            made: Some(Made::Chapter { name, wrong: bad, services, figure, changes, open }),
            of: vec![],
        });
        if !open {
            return;
        }
        for item in items.iter().filter(|i| is_words(i)) {
            let rest = named.as_ref().filter(|it| it.0 == item.id).map(|it| it.1.rest.clone());
            if rest.as_ref().is_some_and(String::is_empty) {
                continue;
            }
            let id = RowId { item: item.id, part: Part::Item };
            told.push(Told { n: item.n, order: ITEM, id, inside: 2, made: rest.map(Made::Says), of: vec![item.n] });
        }
        self.content(&steps, wrong, told);
    }

    /// What a person wants to see of these steps, where each happened, and all else in one line under it.
    fn content(&self, items: &[&Item], wrong: &HashSet<ItemId>, told: &mut Vec<Told>) {
        let (Some(first), Some(last)) = (items.first(), items.last()) else { return };
        let (mut thinks, mut seen, mut bad, mut left) = (vec![], vec![], vec![], vec![]);
        let mut services: Vec<(&str, Vec<&Item>)> = vec![];
        let mut files: Vec<(&str, Vec<&Item>)> = vec![];
        for item in items.iter().copied() {
            match &item.body {
                _ if is_thought(item) => thinks.push(item),
                _ if has_picture(item) => seen.push(item),
                _ if is_not_let(item) => told.push(alone(item)),
                // Its line says that it failed.
                Body::Call(call) if call.tool == Tool::Agent => told.push(alone(item)),
                _ if wrong.contains(&item.id) => bad.push(item),
                Body::Call(call) if call.is_refused() => bad.push(item),
                Body::Call(Call { tool: Tool::Other(name), .. }) if nova_model::used::service(name).is_some() => {
                    match services.iter_mut().find(|it| it.0 == name) {
                        Some(it) => it.1.push(item),
                        None => services.push((name, vec![item])),
                    }
                }
                Body::Call(call) if is_change(item) => match files.iter_mut().find(|it| it.0 == call.target) {
                    Some(it) => it.1.push(item),
                    None => files.push((&call.target, vec![item])),
                },
                Body::Call(_) => left.push(item),
                Body::Did(did) if is_small(did) => left.push(item),
                // Who helped, what agents said to each other and what was answered have lines of their own.
                _ => told.push(alone(item)),
            }
        }
        let mut row = |item: &Item, made: Made, of: &[&Item]| {
            let id = RowId { item: item.id, part: Part::Kind };
            let of = of.iter().map(|i| i.n).collect();
            told.push(Told { n: item.n, order: ITEM, id, inside: 2, made: Some(made), of });
        };
        let opened = |item: &Item| self.is_open(RowId { item: item.id, part: Part::Kind });
        if let Some(one) = thinks.first() {
            let text = thinks.iter().map(|i| words_in(i)).filter(|it| !it.is_empty()).collect::<Vec<_>>().join("\n\n");
            row(one, Made::Thinks { text, open: opened(one) }, &thinks);
        }
        let mut under = vec![];
        for (name, all) in &services {
            let Some((key, place, used)) = nova_model::used::service(name) else { continue };
            let one = call(all[0]).filter(|_| all.len() == 1);
            let of = one.and_then(|it| it.target.lines().next()).unwrap_or_default().trim();
            let figure = one.map_or("", |it| it.result.trim());
            let says_nothing = |it: &str| {
                it.contains('\n')
                    || it.chars().count() > FIGURE
                    || it.starts_with("exit ")
                    || it.ends_with(" lines")
                    || it == "no output"
                    || nova_model::shown_line(it) != it
            };
            let figure = if says_nothing(figure) { "" } else { figure };
            let open = opened(all[0]);
            let says = used.beside(&place, of, all.len());
            row(
                all[0],
                Made::Service { key, name: place, says, figure: figure.into(), reads: small(all, open), open },
                all,
            );
            if open {
                under.push((all[0].n, ITEM + 1, all.clone()));
            }
        }
        // Those in which most changed show their lines, each where it was changed first.
        let size = |all: &[&Item]| changes(all.iter().copied()).map_or(0, |it| it.added + it.removed);
        files.sort_by_key(|it| (std::cmp::Reverse(size(&it.1)), it.1[0].n));
        for (at, (path, all)) in files.iter().enumerate() {
            let Some(changes) = changes(all.iter().copied()).filter(|_| at < FILES) else {
                left.extend(all);
                continue;
            };
            let out = all.iter().filter_map(|i| call(i)).map(|it| it.out.trim_end()).filter(|it| !it.is_empty());
            let out = out.collect::<Vec<_>>().join("\n");
            row(
                all[0],
                Made::Change {
                    places: all.iter().map(|i| i.n).collect(),
                    path: (*path).into(),
                    out,
                    changes,
                    open: opened(all[0]),
                },
                all,
            );
        }
        left.sort_by_key(|i| i.n);
        strip(&seen, |n| self.turn_began(n), told);
        self.quiet(&bad, true, (bad.first().map_or(first.id, |i| i.id), last.n), told);
        self.quiet(&left, false, (first.id, last.n), told);
        for (n, from, all) in under {
            block(&all, (n, from), told);
        }
    }

    /// The same while the turn goes on: each step has a line where it was done, with what the agent thought between them, and stays
    /// there. `runs`: nothing was said behind these steps yet, so what the newest of them says stands under it.
    pub(crate) fn goes(&self, items: &[&Item], runs: bool, told: &mut Vec<Told>) {
        let small = |i: &&&Item| match &i.body {
            // What it did in Nova's own place says it.
            Body::Call(call) => call.tool != Tool::Agent && (!call.is_in_nova() || failed(i)),
            Body::Did(did) => is_small(did),
            _ => false,
        };
        let places = if runs {
            crate::deeds::places(&items.iter().copied().filter(|i| small(&i) && !has_picture(i)).collect::<Vec<_>>())
        } else {
            vec![]
        };
        let step = |item: &Item, open| {
            let under = places.iter().find(|it| it.0 == item.id).map_or(OpenPlace::No, |it| it.1);
            crate::deeds::step(item, &self.kept, self.wrong.contains(&item.id), under, open)
        };
        // What somebody opened they read, and it stays a line of its own.
        let stands_alone = |i: &Item| {
            self.wrong.contains(&i.id) || is_not_let(i) || self.is_open(RowId { item: i.id, part: Part::Live })
        };
        let (mut seen, mut steps): (Vec<&Item>, Vec<(&Item, Option<crate::deeds::Kind>)>) = (vec![], vec![]);
        let bunches = |steps: &mut Vec<(&Item, Option<crate::deeds::Kind>)>, told: &mut Vec<Told>| {
            for all in crate::deeds::bunches(&std::mem::take(steps)) {
                let first = all[0];
                let row = |item: &Item, part, inside, it| Told {
                    n: item.n,
                    order: ITEM,
                    id: RowId { item: item.id, part },
                    inside,
                    made: Some(Made::Live(it)),
                    of: vec![item.n],
                };
                if let [one] = all[..] {
                    let open = self.is_open(RowId { item: one.id, part: Part::Live });
                    told.push(step(one, open).map_or_else(|| alone(one), |it| row(one, Part::Live, 2, it)));
                    continue;
                }
                let has = |yes: bool| {
                    let is = |it: &OpenPlace| if yes { *it == OpenPlace::Yes } else { *it != OpenPlace::No };
                    places.iter().filter(|it| is(&it.1)).find_map(|it| all.iter().find(|i| i.id == it.0))
                };
                let newest = has(true).or_else(|| has(false)).unwrap_or(&all[all.len() - 1]);
                let Some(newest) = step(newest, false) else { continue };
                let shows = self.is_open(RowId { item: first.id, part: Part::Bunch });
                told.push(row(first, Part::Live, 2, crate::deeds::bunch(&all, newest, shows)));
                // They stand under it, wherever their own places are.
                for (item, order) in all.iter().zip(ITEM + 1..).filter(|_| shows) {
                    let open = self.is_open(RowId { item: item.id, part: Part::Step });
                    let took = call(item).and_then(|it| it.took).and_then(words::took).unwrap_or_default();
                    let it = crate::deeds::step(item, &self.kept, false, OpenPlace::No, open);
                    let it = it.map(|it| crate::deeds::Now { took, ..it });
                    told.extend(it.map(|it| Told { n: first.n, order, ..row(item, Part::Step, 3, it) }));
                }
            }
        };
        for item in items.iter().copied() {
            // One whose picture is still to come has its place, too: there one sees what it does now. Those that follow each
            // other stand side by side.
            if has_picture(item) || is_looking(item) {
                bunches(&mut steps, told);
                seen.push(item);
                continue;
            }
            let row = match &item.body {
                Body::Thought { .. } => {
                    let id = RowId { item: item.id, part: Part::Item };
                    let live = matches!(item.body, Body::Thought { took: None, .. }) && self.turn_of(item.n).is_none();
                    let made = Some(Made::Thought { open: self.is_open(id), live });
                    Told { n: item.n, order: ITEM, id, inside: 2, made, of: vec![item.n] }
                }
                _ if is_not_let(item) => alone(item),
                Body::Call(call) if call.is_refused() && !call.is_in_nova() => {
                    bunches(&mut steps, told);
                    strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
                    self.quiet(&[item], true, (item.id, item.n), told);
                    continue;
                }
                Body::Call(call) if call.is_in_nova() && !failed(item) => continue,
                _ if small(&&item) => {
                    strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
                    steps.push((item, crate::deeds::kind(item).filter(|_| !stands_alone(item))));
                    continue;
                }
                _ => alone(item),
            };
            bunches(&mut steps, told);
            strip(&std::mem::take(&mut seen), |n| self.turn_began(n), told);
            told.push(row);
        }
        bunches(&mut steps, told);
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
        let made = Made::Quiet { says, figure, wrong, reads: small(all, open), open };
        told.push(Told { n, order, id, inside: 2, made: Some(made), of: vec![] });
        if open {
            block(all, (n, order + 1), told);
        }
    }
}

/// The person has to do something about it, in the settings of their computer, and its row leads there.
fn is_not_let(item: &Item) -> bool {
    call(item).is_some_and(|it| it.result == nova_model::NOT_LET)
}

/// Its helper did not get to its end, and that is decided.
fn is_aside(item: &Item) -> bool {
    call(item).is_some_and(|it| it.helper.is_some() && it.result == words::ASIDE)
}

/// A row of its own, where it happened.
fn alone(item: &Item) -> Told {
    let id = RowId { item: item.id, part: Part::Item };
    Told { n: item.n, order: ITEM, id, inside: 2, made: None, of: vec![item.n] }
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
    let made = (of.len() > 1).then(|| Made::Again(of.clone(), began(one.n)));
    told.push(Told { n: one.n, order: ITEM, id, inside: 2, made, of });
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
        let made = (of.len() > 1).then(|| Made::Again(of.clone(), None));
        told.push(Told { n, order, id, inside: BLOCK, made, of });
    }
}

/// The pictures that stand small under the line of these. Open it leaves them to the lines under it.
fn small(all: &[&Item], open: bool) -> Vec<u64> {
    all.iter().filter(|i| !open && read_picture(i).is_some()).map(|i| i.n).collect()
}

/// Between the lines for all else and what stands under them.
const QUIET: u32 = 1 << 20;
/// How deep the steps stand that lie in one block under their line.
pub const BLOCK: u8 = 3;

/// It changed a file, and which lines is something to see.
fn is_change(item: &Item) -> bool {
    call(item)
        .is_some_and(|it| it.tool == Tool::Write && words::lines_of(it).is_some_and(|it| it.added + it.removed > 0))
        && !failed(item)
}

/// A person wants to see this of a turn that is over.
fn shows(item: &Item) -> bool {
    let of_service = |it: &Call| matches!(&it.tool, Tool::Other(name) if nova_model::used::service(name).is_some());
    has_picture(item) || is_change(item) || call(item).is_some_and(of_service)
}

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
                let of = |what| counted(result(call), what)?.split(' ').next()?.parse::<usize>().ok();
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
    let Says { wrong, figure, changes, .. } = says(steps, Some(""), wrong);
    if wrong || changes.is_some() || figure.ends_with(" passed") {
        return (wrong, figure, changes);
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
fn says(items: &[&Item], name: Option<&str>, wrong: &HashSet<ItemId>) -> Says {
    let steps: Vec<_> = items.iter().copied().filter(|i| !is_quiet(i)).collect();
    let calls = || steps.iter().filter_map(|i| call(i));
    let name = name.map_or_else(|| words::work(steps.iter().copied()), Into::into);
    let bad: Vec<_> = steps.iter().copied().filter(|i| wrong.contains(&i.id)).collect();
    let many = things(&bad);
    let tests = |i: &&Item| counted(result(call(i)?), words::FAILED);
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
        calls().filter(|it| it.state == CallState::Done).filter_map(|it| counted(result(it), "passed")).next_back();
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
