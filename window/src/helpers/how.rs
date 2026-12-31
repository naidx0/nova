//! Where and how a helper ran: its computer in its line, and in its talk a quiet line where each run began.

use nova_desk::{Absent, Desk, RanAt, RanOn, Run};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use crate::start::Icon;
use crate::{clock, marks, signs};

pub const SHEET: Sheet = sheet!("how.css");

/// A name of more letters is longer than what stands under each other begins behind.
const LONG: usize = 28;

/// So many runs are told under the pointer. Its page has them all.
const TOLD: usize = 3;

/// For the pointer over a line of the list: a short line for each run, the newest ones in the order in which they ran.
pub fn briefly(d: &Desk, id: ThingId) -> String {
    let runs = d.each_run(id);
    let follows = d.where_it_ran(id).filter(|it| matches!(it.at, RanAt::Follows(..))).map(|it| it.says);
    let before = runs.len().saturating_sub(TOLD);
    let more = (before > 0).then(|| format!("and {before} before"));
    // Nobody wrote it down.
    let bare = (runs.is_empty() && follows.is_none()).then(|| d.how_it_ran(id));
    let bare = bare.and_then(|it| Some(it.first()?.0.join(", ")));
    let all = follows.into_iter().chain(bare).chain(runs.into_iter().skip(before).map(|it| it.brief)).chain(more);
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
pub struct Columns {
    letters: [usize; 3],
    /// Some line has a word before its time.
    words: bool,
    /// Some computer is away, which only its sign says.
    gone: bool,
}

impl Columns {
    pub fn of<'a>(all: impl Iterator<Item = (&'a str, &'a str, Option<&'a RanOn>)>, [words, gone]: [bool; 2]) -> Self {
        let long = |all: [usize; 3], (name, model, on): (&str, &str, Option<&RanOn>)| {
            let on = on.map_or(0, |it| wide(&it.nick));
            [all[0].max(wide(name).min(LONG)), all[1].max(wide(model)), all[2].max(on)]
        };
        Self { letters: all.fold([0; 3], long), words, gone }
    }

    pub fn style(&self) -> String {
        let [name, model, on] = self.letters;
        format!("--names: {name}; --models: {model}; --nicks: {on}")
    }

    /// The names of the computers have room in a list that is so wide, counted as `helpers.css` does it: with their signs,
    /// and where that is too much without them.
    fn fit(&self, wide: f32) -> [bool; 2] {
        let letters: usize = self.letters.iter().sum();
        let (word, gap) = if wide > 508.0 { (72.0, 10.0) } else { (66.0, 8.0) };
        let rest = 16.0 + 72.0 + 4.0 * gap + if self.words { word + gap } else { 0.0 };
        let room = wide - 33.0 - rest - letters as f32 * 0.49 * 13.5;
        [room > 43.0 + 20.0, room > 35.0 && !self.gone]
    }

    /// Whether they stand there is known to the list, for the line that the keyboard is at.
    pub fn watch(self, doc: &mut Document, list: NodeId) {
        struct Seen(Columns);
        if doc.state::<Seen>(list).is_some_and(|it| it.0 == self) {
            return;
        }
        doc.set_state(list, Seen(self));
        doc.observe_size(list, move |doc, list, room| {
            let [both, alone] = self.fit(room.w);
            doc.toggle_class(list, "names-computers", both || alone);
            doc.toggle_class(list, "names-alone", alone && !both);
        });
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

/// The quiet lines in its talk over the first that it said or did in a run. Most rows have none, and no place for one.
pub fn begins(doc: &mut Document, node: NodeId, all: &[Run]) {
    let had = doc.children(node).iter().any(|it| doc.has_class(*it, "began-here"));
    doc.toggle_class(node, "begins-run", !all.is_empty());
    if all.is_empty() && !had {
        return;
    }
    let at = ui!(retain doc, node =>
        <div class="began-here">
            for (n, it) in all.iter().enumerate(), key = n { <p class="began-run" title={whole_run(it)}><span class="began-sign" aria-hidden="true"><i:{marks::agent(&it.agent)}/></span><span class="fades">{&it.line}</span></p> }
        </div>
    );
    if let Some(first) = doc.children(node).first().copied().filter(|it| *it != at) {
        doc.insert_before(node, at, Some(first));
    }
}

/// All of it with the whole folder, for the pointer.
fn whole_run(it: &Run) -> String {
    let says = it.says.join(", ");
    if it.folder.is_empty() { says } else { format!("{says}\n{}", it.folder) }
}
