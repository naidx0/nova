//! Where and how a helper ran: the name of its computer in its line, and the rest under the pointer.

use nova_desk::{Absent, Desk, RanOn, words};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use crate::{clock, signs};

/// A name that is wider is longer than what stands under each other begins behind.
const LONG: usize = 1372;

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
    let more = (before > 0).then(|| format!("and {before} before"));
    let it = d.helper(id);
    let ended = it.and_then(|it| Some(format!("Ended {}", d.at_the_wall(it.since + it.took?))));
    let all = first.into_iter().chain(runs[before..].iter().map(says)).chain(more).chain(ended);
    all.map(|it| format!("\n{it}")).collect()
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

/// How wide the longest name, model and computer of the list are. What gives way for a name is counted from these, so
/// that it does in every line at the same place.
pub fn columns<'a>(all: impl Iterator<Item = (&'a str, &'a str, Option<&'a RanOn>)>) -> String {
    let long = |all: [usize; 3], (name, model, on): (&str, &str, Option<&RanOn>)| {
        let on = on.map_or(0, |it| wide(&it.nick));
        [all[0].max(wide(name).min(LONG)), all[1].max(wide(model)), all[2].max(on)]
    };
    let [name, model, on] = all.fold([0; 3], long);
    format!("--names: {name}; --models: {model}; --nicks: {on}")
}

/// Of one line. A name that is longer than all others takes the room in its own line alone.
pub fn letters(name: &str) -> String {
    format!("--name-is: {}", wide(name))
}

/// Where it ran, by the name of that computer. One that is away has its sign before it.
pub fn on(doc: &mut Document, at: NodeId, it: &RanOn, gone: Option<&Absent>) -> NodeId {
    let away = gone.or(it.away.as_ref());
    let node = ui!(retain doc, at =>
        <span class="helpers-on">
            if let Some(away) = away { {|doc: &mut Document, at| signs::gone(doc, at, away, false)} }
            else { <span class="computer-name">{&it.nick}</span> }
        </span>
    );
    match away.cloned() {
        Some(away) => {
            let says = (it.says != away.nick && gone.is_none()).then(|| format!("{}. ", it.says)).unwrap_or_default();
            clock::names(doc, node, "title", away.seen, move |ms| format!("{says}{}", away.tells(ms)));
        }
        None => clock::forgets(doc, node, "title", &it.says),
    }
    node
}
