//! Where and how a helper ran and what it does now: short in its line, and the rest under the pointer.

use nova_desk::{Desk, Helper, RanOn, words};
use nova_model::{Fares, Mark, ThingId};
use stencil_ui::{Document, NodeId, ui};

use crate::start::Icon;
use crate::{clock, marks, signs};

/// A name that is wider is longer than what stands under each other begins behind.
const LONG: usize = 2200;

/// So many runs are told under the pointer.
const TOLD: usize = 3;

/// For the pointer over a line of the list: a short line for each run, the newest ones in the order in which they ran, and
/// when the last one came to its end.
pub fn briefly(d: &Desk, id: ThingId) -> String {
    let runs = d.each_run(id);
    let before = runs.len().saturating_sub(TOLD);
    let says = |it: &nova_desk::Run| {
        let took = it.took.and_then(words::took_them).map(|it| format!(", {it}")).unwrap_or_default();
        format!("{}{took}", it.brief)
    };
    // Before all of them what it follows, or that nobody knows how it ran.
    let whole = d.how_it_ran(id);
    let first = whole.first().filter(|_| whole.len() > runs.len()).map(|it| it.0.join(", "));
    let more = (before > 0).then(|| format!("and {before} earlier"));
    let it = d.helper(id);
    let ended = it.and_then(|it| Some(format!("Ended {}", d.at_the_wall(it.since + it.took?))));
    let all = first.into_iter().chain(runs[before..].iter().map(says)).chain(more).chain(ended);
    let says: String = all.map(|it| format!("\n{it}")).collect();
    // What no run says yet: with which model it is to run, and where.
    let model = if runs.is_empty() { d.runs_as(id) } else { String::new() };
    let on = d.where_it_ran(id).map(|it| it.says).unwrap_or_default();
    let more: Vec<_> = [model, on].into_iter().filter(|it| !says.to_lowercase().contains(&it.to_lowercase())).collect();
    if more.is_empty() { says } else { format!("\n{}{says}", more.join(", ")) }
}

/// All of it, for who hears the line.
pub fn whole(d: &Desk, id: ThingId) -> String {
    d.how_it_ran(id).into_iter().map(|it| it.0.join(", ")).collect::<Vec<_>>().join(". ")
}

/// How wide it is, in hundredths of the size of its letters: as Geist draws them at the weight of a name, by kinds.
fn wide(text: &str) -> usize {
    let one = |it: char| match it {
        'i' | 'j' | 'l' | 'I' | ' ' | '.' | ',' | '\'' | ':' | '(' | ')' => 28,
        'f' | 'r' | 't' | '-' => 41,
        'a' | 'c' | 'e' | 's' | 'v' | 'y' | 'z' => 57,
        'W' | 'M' | 'w' | 'm' => 90,
        it if it.is_uppercase() => 70,
        it if it.is_ascii_lowercase() => 60,
        _ => 64,
    };
    text.chars().map(one).sum()
}

/// How wide the longest name and computer of a table are, so that each column begins at one place in all its lines.
pub fn columns<'a>(all: impl Iterator<Item = (&'a str, Option<&'a RanOn>)>) -> String {
    let long = |all: [usize; 2], (name, on): (&str, Option<&RanOn>)| {
        [all[0].max(wide(name).min(LONG)), all[1].max(on.map_or(0, |it| wide(&it.nick)))]
    };
    let [name, on] = all.fold([0; 2], long);
    format!("--names: {name}; --nicks: {on}")
}

/// What it does now, what it asks, what is missing or what came of it. Nothing of one that is done and said nothing.
pub fn now(d: &Desk, it: &Helper) -> String {
    let row = it.thing.and_then(|id| d.thing(id));
    let line = || Some(it.line.clone()).filter(|it| !it.is_empty() && !words::says_nothing(it));
    let asks = || Some(it.question.clone()).filter(|it| !it.is_empty());
    let says = match it.fares(d.now()) {
        Fares::Needs if it.took.is_none() => {
            asks().or_else(|| line().filter(|_| row.is_some_and(|it| it.mark == Mark::Asks)))
        }
        Fares::Done => return line().unwrap_or_default(),
        Fares::Stopped { failed: true } => line(),
        _ if it.away.is_some() => None,
        Fares::Works => line(),
        // What is missing, or whom it waits for: else its line is still the last thing that it did.
        Fares::Waits if row.is_some_and(|it| it.lacks.is_some() || it.limit.is_some()) => line(),
        Fares::Waits => row.map(|it| d.waits_on(it)).filter(|it| !it.is_empty()),
        _ => None,
    };
    says.unwrap_or_else(|| d.word_of(it).into())
}

/// Where it ran, by what kind of computer that is and its name. One that is away has its sign there, and `gone` it is now.
pub fn on(doc: &mut Document, at: NodeId, it: Option<&RanOn>, gone: Option<&nova_desk::Absent>) -> NodeId {
    let away = gone.or(it.and_then(|it| it.away.as_ref()));
    let node = ui!(retain doc, at =>
        <span class="helpers-on">
            if let Some(away) = away { {|doc: &mut Document, at| signs::gone(doc, at, away, gone.is_some())} }
            else if let Some(it) = it {
                if let Some(made) = it.made { <i:{marks::computer(made)}/> }
                <span class="computer-name">{&it.nick}</span>
            }
        </span>
    );
    match it.zip(away.cloned()).filter(|_| gone.is_none()) {
        Some((it, away)) => {
            let says = (it.says != away.nick).then(|| format!("{}. ", it.says)).unwrap_or_default();
            clock::names(doc, node, "title", away.seen, move |ms| format!("{says}{}", away.tells(ms)));
        }
        // The line it stands in says where that is, and with which model.
        None => {
            clock::forgets(doc, node, "title", "");
            doc.remove_attr(node, "title");
        }
    }
    node
}
