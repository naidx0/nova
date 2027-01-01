//! Choosing the window: small living pictures of what is open, and one press. A yes to an agent's question lends the
//! window that it means when that is clear, and leads here when it is not.

use std::collections::HashMap;
use std::rc::Rc;

use nova_desk::{Need, Question};
use nova_model::{Answer, AskId, ThingId};
use nova_windows::{Open, meant as means};
use stencil_ui::{Document, NodeId, ui};

use super::{Lending, Picture, asks, blind, lend, lend_as, lending, open, opening, seen, tab};
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn_in, press};
use crate::start::Icon;

pub const NAME: &str = if could() { "Lend a window" } else { "Lend a tab of Chrome" };
/// The answer that stands only here, at the computer where the window is: every window of its program, whose number follows.
/// No engine hears it.
const WHOLE: u32 = u32::MAX;
/// A press this soon after the question began to mean another window was for the one before, in seconds.
const JUST: f64 = 0.35;
/// In place of the number of a program that is not open yet. No program has it.
const CLOSED: u32 = 0;
/// The name of a program where it stands in a button or a line.
pub fn short(program: &str) -> String {
    nova_model::clip(program, PROGRAM)
}

/// Before the yes to a program that is not open yet.
const OPENS: &str = "Open and lend";
/// Longer names of programs are cut in an answer.
const PROGRAM: usize = 28;
/// Seconds between two looks at which window a question means, while one can see it.
const AGAIN: f64 = 1.0;

/// Whether one can be lent by hand, with its living picture beside the talk.
pub const fn could() -> bool {
    cfg!(any(windows, target_os = "macos", test))
}

/// Whether the sheet has anything to offer: a tab of Chrome can be lent everywhere.
pub fn offers(nova: &Nova) -> bool {
    could() || seen(nova).chrome.own.is_some()
}

/// The sheet while it is open.
pub struct Choice {
    pub(super) ask: Option<AskId>,
    pub(super) to: ThingId,
    /// This Mac shows Nova no other program yet.
    blind: bool,
    tiles: Vec<(Open, Rc<Picture>)>,
}

/// Shows what could be lent to this thread. `ask`: the question that a choice answers.
pub fn choose(nova: &mut Nova, to: ThingId, ask: Option<AskId>) {
    let mut all = if could() { open(nova) } else { vec![] };
    all.retain(|it| seen(nova).lent.iter().all(|one| one.window() != Some(it.id)));
    // What cannot be lent stands last.
    all.sort_by_key(|it| it.no.is_some());
    let tiles = all.into_iter().map(|it| {
        let picture = if it.no.is_none() { Picture::of(&it, nova.window) } else { Picture::none() };
        (it, picture)
    });
    let tiles = tiles.collect();
    if nova.is_open(NAME) {
        nova.shut();
    }
    lending(nova).choice = Some(Choice { ask, to, blind: blind(nova), tiles });
    nova.sheet(Under::Node(format!("plus-{to}")), NAME, |_, at, _| Box::new(Tiles { at, first: true, drawn: vec![] }));
}

struct Tiles {
    at: NodeId,
    first: bool,
    /// Where each picture stands.
    drawn: Vec<(NodeId, Rc<Picture>)>,
}

impl Area for Tiles {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        // What was open when it was opened stays until it closes, also while it fades.
        let Some(it) = seen(nova).choice.as_ref().filter(|_| news.own::<Lending>()) else { return };
        let mut places = vec![NodeId::default(); it.tiles.len()];
        let rooms = &mut places;
        ui!(retain doc, self.at =>
            <div class="lend-sheet">
                <h2 class="lend-head">{NAME}</h2>
                if it.blind {
                    <div class="lend-blind">
                        <p>"Allow Nova to record the screen"</p>
                        <button id="let-see" class="act" on:click={press(asks)}>"Let Nova see them"</button>
                    </div>
                }
                if could() && it.tiles.is_empty() { <p class="lend-none">"No other window is open."</p> }
                <div class="lend-all scrolls">
                    for (n, (open, _)) in it.tiles.iter().enumerate(), key = open.id.0 {
                        <div>{|doc: &mut Document, at| tile(doc, at, n, open, &mut rooms[n])}</div>
                    }
                </div>
                {|doc: &mut Document, at| tab::offer(doc, at, nova)}
            </div>
        );
        self.drawn = places.into_iter().zip(it.tiles.iter().map(|(_, picture)| picture.clone())).collect();
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        let Some(port) = drawn_in(doc, self.at, ".lend-all") else { return };
        for (node, picture) in &self.drawn {
            picture.fit(doc, *node, port);
        }
        if std::mem::take(&mut self.first)
            && let Some(first) = doc.tab_stops(self.at).first().copied()
        {
            doc.focus(first);
        }
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        self.drawn.iter().for_each(|(_, picture)| picture.place(None));
    }
}

fn tile(doc: &mut Document, at: NodeId, n: usize, it: &Open, room: &mut NodeId) -> NodeId {
    let more = it.no.map_or_else(|| it.program.clone(), str::to_owned);
    ui!(retain doc, at =>
        <button id={format!("window-{n}")} class="lend-tile" aria-label={format!("{}, {more}", it.name)} title={it.name.clone()} disabled={it.no.is_some()}
            on:click={press(move |nova| pick(nova, n))}>
            <span ref={room} class="lend-picture"><i:{Icon::Monitor}/></span>
            <span class="lend-name fades">{&it.name}</span>
            <span class="lend-more">{more}</span>
        </button>
    )
}

fn pick(nova: &mut Nova, n: usize) {
    let Some(it) = lending(nova).choice.take() else { return };
    nova.shut();
    if let Some((open, _)) = it.tiles.get(n) {
        lend(nova, open, it.to, it.ask);
    }
}

/// Whether this answer can be given now. A yes to an agent that wants a window lends it first, and the sheet asks which
/// when that is not clear; then the answer comes with the choice.
pub fn answers(nova: &mut Nova, thing: ThingId, ask: AskId, answer: &Answer) -> bool {
    // The second press of a double one meets the no, which stands there now.
    if opening::since(nova, ask).is_some_and(|at| nova.clock - at < JUST) {
        return false;
    }
    let asks = nova.desk.questions(thing).iter().any(|q| q.id == ask && q.window.is_some());
    // The question goes with the window: one that is lent already is a yes that was given.
    let whole = if let Answer::Picked(it) = answer
        && let [WHOLE, process] = it[..]
    {
        Some(process)
    } else {
        None
    };
    if !asks || whole.is_none() && *answer != Answer::Picked(vec![0]) {
        return true;
    }
    if is_opening(nova, ask) {
        return false;
    }
    if seen(nova).turned.get(&ask).is_some_and(|at| nova.clock - at < JUST) {
        return false;
    }
    match seen(nova).fits.get(&ask).cloned().flatten() {
        Some(open) if whole.is_some() && open.of.map(|it| it.process) == whole => {
            lend_as(nova, &open, thing, Some(ask), true);
        }
        None if opening::fits(nova, ask).is_some() && whole.is_none_or(|it| it == CLOSED) => {
            opening::starts(nova, ask, thing, whole.is_some());
        }
        // It is another one than stood on the button, so the question stays.
        _ if whole.is_some() => {}
        Some(open) => lend(nova, &open, thing, Some(ask)),
        None => choose(nova, thing, Some(ask)),
    }
    false
}

/// Under the question of an agent: the window that a yes lends.
pub fn meant(nova: &Nova, q: &Question) -> Option<String> {
    q.window?;
    if let Some(it) = opening::opens(nova, q.id) {
        return Some(format!("{} is opening.", it.name));
    }
    Some(match seen(nova).fits.get(&q.id)? {
        None if let Some(it) = opening::fits(nova, q.id) => format!("{} is not open yet.", it.name),
        Some(it) => format!("{}, {}", it.name, it.program),
        None => "Which one is not clear. You choose it next.".into(),
    })
}

/// What the yes says where it opens the program first.
pub fn opens_first(nova: &Nova, q: &Question) -> Option<&'static str> {
    q.window?;
    (seen(nova).fits.get(&q.id)?.is_none() && opening::fits(nova, q.id).is_some()).then_some(OPENS)
}

/// What it asks for where a yes opens the program: no window is there to use yet.
pub fn asks_to_open(nova: &Nova, q: &Question) -> Option<String> {
    let it =
        opening::opens(nova, q.id).or_else(|| opening::fits(nova, q.id).filter(|_| opens_first(nova, q).is_some()))?;
    Some(format!("May I open {}?", short(&it.name)))
}

/// What lends every window of its program. Nothing where only single windows are lent.
pub fn whole(nova: &Nova, q: &Question) -> Option<(String, Answer)> {
    let open = seen(nova).fits.get(&q.id).filter(|_| q.window.is_some())?;
    let (program, process) = match open {
        Some(it) => (&it.program, it.of?.process),
        None => (&opening::fits(nova, q.id).filter(|it| it.whole)?.name, CLOSED),
    };
    let name = short(program);
    // Short enough for all of them to stand in one row, as where the program is open.
    let says =
        if process == CLOSED { format!("{OPENS} all of {name}") } else { format!("Lend {name} for this session") };
    Some((says, Answer::Picked(vec![WHOLE, process])))
}

/// The yes was given, and its program opens. Only a no is left to say.
pub fn is_opening(nova: &Nova, ask: AskId) -> bool {
    opening::opens(nova, ask).is_some()
}

/// Which windows the questions in sight mean. Looked at again while one can see them: windows come and go.
pub(super) fn look(nova: &mut Nova) -> Option<f64> {
    let panes = nova.desk.tab().map_or(vec![], |tab| tab.panes());
    let here = panes.iter().filter_map(|p| p.view.thing());
    let needs = nova.desk.needs().iter();
    let needs = needs.filter_map(|need| if let Need::Asks(thing) = need { Some(*thing) } else { None });
    let questions = here.chain(needs).flat_map(|thing| nova.desk.questions(thing));
    let asks: HashMap<AskId, String> = questions.filter_map(|q| Some((q.id, q.window?.to_owned()))).collect();
    if asks.is_empty() {
        if !seen(nova).fits.is_empty() {
            lending(nova).fits.clear();
            lending(nova).turned.clear();
        }
        return None;
    }
    let new = asks.keys().any(|id| !seen(nova).fits.contains_key(id));
    let at = seen(nova).fits_at;
    if nova.clock < at && !new {
        return Some(at);
    }
    let all = open(nova);
    let mut closed = asks.clone();
    closed.retain(|_, words| !nova_windows::fits_any(&all, words));
    let turned = opening::look(nova, &closed);
    let now: HashMap<_, _> = asks.into_iter().map(|(id, words)| (id, means(&all, &words).cloned())).collect();
    let (clock, next) = (nova.clock, nova.clock + AGAIN);
    let it = lending(nova);
    let is = |it: &Option<Open>| it.as_ref().map(|it| (it.id, it.of));
    for (id, _) in now.iter().filter(|(id, now)| it.fits.get(id).is_some_and(|old| is(old) != is(now))) {
        it.turned.insert(*id, clock);
    }
    it.turned.extend(turned.into_iter().filter(|id| it.fits.contains_key(id)).map(|id| (id, clock)));
    (it.fits, it.fits_at) = (now, next);
    Some(next)
}
