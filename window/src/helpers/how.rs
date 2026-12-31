//! Where and how a helper ran: a sign in its line, and on its page a line of signs for each time.

use nova_desk::{Absent, Desk, RanAt, RanOn, Run};
use nova_model::{Ms, ThingId};
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::control::may_one;
use crate::start::Icon;
use crate::{clock, marks, signs};
use nova_desk::words;

pub const SHEET: Sheet = sheet!("how.css");

/// A name of more letters is longer than what stands under each other begins behind.
const LONG: usize = 28;

/// So many runs are told under the pointer. Its page has them all.
const TOLD: usize = 3;

/// For the pointer over a line of the list: a short line for each run, the newest ones in the order in which they ran.
pub fn briefly(d: &Desk, id: ThingId) -> String {
    let how = How::of(d, id);
    let before = how.runs.len().saturating_sub(TOLD);
    let runs = how.runs[before..].iter().map(|it| it.brief.clone());
    let more = (before > 0).then(|| format!("and {before} before"));
    let all = how.follows.map(|it| it.says).into_iter().chain(how.says).chain(runs).chain(more);
    all.map(|it| format!("\n{it}")).collect()
}

/// All of it, for who hears the line.
pub fn whole(d: &Desk, id: ThingId) -> String {
    d.how_it_ran(id).into_iter().map(|it| it.0.join(", ")).collect::<Vec<_>>().join(". ")
}

/// How many letters of the usual width it is as long as. Capitals are wider, and some letters much wider.
fn wide(text: &str) -> usize {
    let one = |it: char| match it {
        'W' | 'M' | 'w' | 'm' => 17,
        it if it.is_uppercase() => 13,
        _ => 10,
    };
    text.chars().map(one).sum::<usize>().div_ceil(10)
}

/// How many letters the longest name, model and computer of the list have. What gives way for a name is counted from these, so
/// that it does in every line at the same place.
#[derive(Clone, Copy, PartialEq)]
pub struct Columns([usize; 3]);

impl Columns {
    pub fn of<'a>(all: impl Iterator<Item = (&'a str, &'a str, Option<&'a RanOn>)>) -> Self {
        let long = |all: [usize; 3], (name, model, on): (&str, &str, Option<&RanOn>)| {
            let on = on.map_or(0, |it| wide(&it.nick));
            [all[0].max(wide(name).min(LONG)), all[1].max(wide(model)), all[2].max(on)]
        };
        Self(all.fold([0; 3], long))
    }

    pub fn style(&self) -> String {
        let [name, model, on] = self.0;
        format!("--names: {name}; --models: {model}; --nicks: {on}")
    }

    /// The names of the computers have room in a list that is so wide, counted as `how.css` does it.
    fn fit(&self, wide: f32) -> bool {
        let letters: usize = self.0.iter().sum();
        let rest = if wide > 508.0 { 16.0 + 72.0 + 48.0 + 5.0 * 10.0 } else { 16.0 + 66.0 + 42.0 + 5.0 * 8.0 };
        letters as f32 * 0.49 * 13.5 + 43.0 + 20.0 + rest < wide - 21.0
    }

    /// Whether they stand there is known to the list, for the line that the keyboard is at.
    pub fn watch(self, doc: &mut Document, list: NodeId) {
        struct Seen(Columns);
        if doc.state::<Seen>(list).is_some_and(|it| it.0 == self) {
            return;
        }
        doc.set_state(list, Seen(self));
        doc.observe_size(list, move |doc, list, room| doc.toggle_class(list, "names-computers", self.fit(room.w)));
    }
}

/// Of one line. A name that is longer than all others takes the room in its own line alone.
/// The room for the name of its computer is counted by itself where only that line has it.
pub fn letters(name: &str, on: Option<&RanOn>) -> String {
    format!("--name-is: {}; --nick-is: {}", wide(name), on.map_or(0, |it| wide(&it.nick)))
}

/// Where it ran, in its line. Its name stands behind the sign while there is room for the whole of it, and always while the
/// keyboard is there. `gone`: that computer is away.
pub fn on(doc: &mut Document, at: NodeId, it: &RanOn, gone: Option<&Absent>) -> NodeId {
    let node = ui!(retain doc, at =>
        <span class="helpers-on" class:gone={gone.is_some()}>
            {|doc: &mut Document, at| signs::place(doc, at, &it.at, gone.is_some())}
            <span class="computer-name">{&it.nick}</span>
        </span>
    );
    let follows = if let RanAt::Follows(_, gone) = &it.at { gone.as_ref() } else { None };
    match gone.or(follows).cloned() {
        Some(away) => {
            let says =
                (it.says != away.nick && follows.is_some()).then(|| format!("{}. ", it.says)).unwrap_or_default();
            clock::names(doc, node, "title", away.seen, move |ms| format!("{says}{}", away.tells(ms)));
        }
        None => clock::forgets(doc, node, "title", &it.says),
    }
    node
}

/// What stands on the page of one helper.
pub struct How {
    runs: Vec<Run>,
    /// It only watches that one.
    follows: Option<RanOn>,
    /// Its computer is away, as long as it has something to do there.
    gone: bool,
    /// Instead of all that, when nobody wrote it down.
    says: Option<String>,
}

impl How {
    pub fn of(d: &Desk, id: ThingId) -> Self {
        let runs = d.each_run(id);
        let follows = d.where_it_ran(id).filter(|it| matches!(it.at, RanAt::Follows(..)));
        let bare = runs.is_empty() && follows.is_none();
        let says = bare.then(|| d.how_it_ran(id)).and_then(|it| Some(it.first()?.0.join(", ")));
        let gone = d.helper(id).and_then(|it| it.away).is_some_and(|it| !it.engine);
        Self { runs, follows, gone, says }
    }

    /// Its lines say with which model it ran.
    pub fn has_model(&self) -> bool {
        !self.runs.is_empty()
    }
}

/// A line for each time. What is as it was the time before stands there once.
pub fn draw(doc: &mut Document, at: NodeId, how: &How) -> NodeId {
    let none = Run::default();
    // One that has not begun and watches something says that alone.
    let runs = if how.runs.is_empty() && how.follows.is_some() { std::slice::from_ref(&none) } else { &how.runs };
    let most = |all: &dyn Fn(&Run) -> usize| runs.iter().map(all).max().unwrap_or(0);
    let columns = format!(
        "--models: {}; --places: {}; --begins: {}",
        most(&|it| wide(&it.with)),
        most(&|it| it.place.as_ref().map_or(0, |it| wide(&it.1))),
        most(&|it| began(it, None).chars().count()),
    );
    ui!(retain doc, at =>
        <div class="helpers-how" style={columns} role="group" aria-label="How it ran">
            if let Some(says) = &how.says { <p class="how-unknown">{says}</p> }
            for (n, run) in runs.iter().enumerate(), key = n { <div>{|doc: &mut Document, at| line(doc, at, run, n.checked_sub(1).map(|n| &runs[n]), how)}</div> }
        </div>
    )
}

fn line(doc: &mut Document, at: NodeId, it: &Run, before: Option<&Run>, how: &How) -> NodeId {
    let with = before.is_none_or(|was| (&was.agent, &was.with) != (&it.agent, &it.with)) && !it.agent.is_empty();
    let on = it.on.as_ref().filter(|_| before.is_none_or(|was| was.on != it.on));
    let follows = how.follows.as_ref().filter(|_| before.is_none());
    // It is away now, so that is the one on which it ran last.
    let gone = how.gone && how.runs.last().is_some_and(|last| last.on == it.on);
    let place =
        it.place.as_ref().filter(|_| before.is_none_or(|was| (&was.place, &was.folder) != (&it.place, &it.folder)));
    let may = it.may.filter(|_| before.is_none_or(|was| was.may != it.may));
    let all: Vec<_> = follows.map(|it| &*it.says).into_iter().chain(it.says.iter().map(|it| &**it)).collect();
    let all = marks::listed(&all);
    let title = if it.folder.is_empty() { all.clone() } else { format!("{all}\n{}", it.folder) };
    ui!(retain doc, at =>
        <div class="helper-run" role="img" tabindex="0" title={title} aria-label={all}>
            <span class="run-with">if with { <i:{marks::agent(&it.agent)}/><span class="fades">{&it.with}</span> }</span>
            <span class="run-on">for one in on.into_iter().chain(follows), key = one.says.clone() { <span>{|doc: &mut Document, at| signs::place(doc, at, &one.at, if let RanAt::Follows(_, away) = &one.at { away.is_some() } else { gone })}</span> }</span>
            <span class="run-in">if let Some((branch, name)) = place { <i:{if *branch { Icon::GitBranch } else { Icon::Folder }}/><span class="fades">{name}</span> }</span>
            <span class="run-may">if let Some(may) = may { <i:{may_one::icon(may)}/> }</span>
            <span class="run-began digits">{began(it, before)}</span>
            <span class="run-took">{|doc: &mut Document, at| took(doc, at, it)}</span>
        </div>
    )
}

/// The day stands before the time where it is another one than in the line before.
fn began(it: &Run, before: Option<&Run>) -> String {
    let same = it.day.is_empty() || before.is_some_and(|was| was.day == it.day);
    if same { it.hour.clone() } else { format!("{} {}", it.day, it.hour) }
}

fn took(doc: &mut Document, at: NodeId, it: &Run) -> NodeId {
    let since: Ms = it.began;
    match it.took {
        Some(took) => {
            ui!(retain doc, at => <span class="digits clock">{words::took_them(took).unwrap_or_default()}</span>)
        }
        None if since > 0 => clock::short(doc, at, since),
        None => ui!(retain doc, at => <span></span>),
    }
}
