//! Sessions that other programs began on this computer: the person sees which ones there are, ticks some, and they come over.
//! Only opening it looks for them. The engine gives the names, and what is chosen goes back by these: never a path.
//! What did not come stays said until the person saw it, wherever they went meanwhile.

use std::collections::HashSet;

use nova_desk::{HERE, Over, known};
use nova_model::{Act, ActId, Answer, AskId, Do, Get, Got, No, Outcome, SessionRow, Sessions, ThingId, Up};
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, Tag, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn_in, hand, press, taken, typing};
use crate::start::Icon;
use crate::{clock, marks};

pub const NAME: &str = nova_desk::IMPORT;
pub const MINE: u64 = 1 << 48;
/// Whether there are any is asked under this number.
const THERE: u64 = MINE + (1 << 47);
/// Kept with the window: the line at the foot of the list is not wanted any more.
const PIECE: &str = "no-line-for-old-sessions";
const SEARCH: &str = "bring-search";
const ELSEWHERE: &str = "Open Nova on that computer to import its sessions.";
/// How high a line is, as in the style.
const HIGH: f32 = 52.;

#[derive(Default)]
pub struct Bring {
    asked: u64,
    loading: bool,
    /// The engine began, and was not asked again yet.
    anew: bool,
    /// Why there is no list.
    failed: Option<String>,
    rows: Vec<SessionRow>,
    /// Of each: what the search looks in.
    words: Vec<String>,
    issues: Vec<String>,
    /// What stands in the search.
    find: String,
    /// Only what is ticked is shown.
    only: bool,
    shown: Vec<usize>,
    ticked: HashSet<usize>,
    /// From here on a press with Shift ticks.
    from: Option<usize>,
    /// The question of an agent that this answers.
    ask: Option<(ThingId, AskId)>,
    batch: Option<Batch>,
    report: Option<Report>,
}

/// The line at the foot of the list. It is there as long as other programs left sessions on this computer and none of them was
/// ever imported, until the person closes it for good.
#[derive(Default)]
pub struct Offers {
    there: bool,
    closed: bool,
}

impl Offers {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.closed = kept.iter().any(|it| it.0 == PIECE);
    }
}

pub fn is_offered(n: &Nova) -> bool {
    let it = n.see::<Offers>();
    it.there && !it.closed
}

pub fn closes(n: &mut Nova) {
    if !n.see::<Offers>().closed {
        n.my::<Offers>().closed = true;
        n.keep(PIECE, Some(vec![1]));
    }
}

/// What comes now, one after the other.
struct Batch {
    rows: Vec<SessionRow>,
    waits: ActId,
    came: Vec<ThingId>,
    missed: Vec<(String, String)>,
    ask: Option<(ThingId, AskId)>,
}

impl Batch {
    fn next(&self) -> usize {
        self.came.len() + self.missed.len()
    }
}

/// What did not come, each with its reason.
struct Report {
    all: usize,
    missed: Vec<(String, String)>,
    /// It was before the eyes of the person, so it may go when they close it.
    seen: bool,
}

fn maker(row: &SessionRow) -> &str {
    known::label(&row.agent).unwrap_or(&row.agent)
}

fn source(row: &SessionRow) -> &str {
    if row.t3 { "T3 Code" } else { maker(row) }
}

/// Where it stood, or why it does not go on.
fn place(row: &SessionRow) -> &str {
    match &row.reason {
        _ if row.here => "Already imported",
        Some(reason) => reason,
        None => nova_model::files::names(&row.folder).next().unwrap_or(&row.folder),
    }
}

impl Bring {
    fn show(&mut self) {
        let find = self.find.to_lowercase();
        let fits = |i: &usize| {
            if self.only {
                self.ticked.contains(i)
            } else {
                find.split_whitespace().all(|it| self.words[*i].contains(it))
            }
        };
        self.shown = (0..self.rows.len()).filter(fits).collect();
        self.from = None;
    }

    fn search(&mut self, words: String) {
        (self.find, self.only) = (words, false);
        self.show();
    }

    fn all(&mut self) {
        self.ticked.extend(&self.shown);
    }

    fn tick(&mut self, at: usize, shift: bool) {
        let Some(&i) = self.shown.get(at) else { return };
        if let Some(from) = self.from.filter(|_| shift) {
            self.ticked.extend(&self.shown[from.min(at)..=from.max(at)]);
            return;
        }
        if !self.ticked.insert(i) {
            self.ticked.remove(&i);
        }
        self.from = Some(at);
        if self.only {
            self.only = !self.ticked.is_empty();
            self.show();
        }
    }
}

pub fn open(n: &mut Nova) {
    opens(n, String::new(), None);
}

/// From the settings or a sheet over them, which stay, or from the search, which goes first.
pub fn open_alone(n: &mut Nova) {
    if n.desk.over() == Over::Find {
        n.shut();
    }
    open(n);
}

fn is_up(n: &Nova) -> bool {
    n.is_open(NAME) || n.is_open_over(NAME)
}

/// Over the settings it goes alone.
fn shuts(n: &mut Nova) {
    if n.is_open_over(NAME) { n.shut_over() } else { n.shut() }
}

/// Whether this answer can be given now. A yes to an agent that wants old sessions opens the list with its words in the search,
/// and is given when something came.
pub fn answers(n: &mut Nova, thing: ThingId, ask: AskId, answer: &Answer) -> bool {
    if *answer != Answer::Picked(vec![0]) {
        return true;
    }
    let find = n.desk.questions(thing).iter().find(|q| q.id == ask && q.sessions).map(|q| q.why.to_owned());
    let Some(find) = find else { return true };
    if n.desk.road_of(thing).is_some_and(|road| road != HERE) {
        n.tell(ELSEWHERE);
    } else {
        opens(n, find, Some((thing, ask)));
    }
    false
}

fn opens(n: &mut Nova, find: String, ask: Option<(ThingId, AskId)>) {
    let it = n.my::<Bring>();
    if it.batch.is_none() {
        (it.find, it.ask) = (find, ask);
        // What was not seen yet comes first.
        if it.report.is_none() {
            look(n);
        }
    }
    if !is_up(n) {
        sheet(n);
    }
}

fn sheet(n: &mut Nova) {
    let under = n.at_press();
    let make = |doc: &mut Document, at, _: &Nova| -> Box<dyn Area> {
        doc.add_class(at, "bring-place");
        Box::new(Sheet(at))
    };
    if n.desk.over() == Over::Settings || n.is_over_all() {
        n.sheet_over(under, NAME, make)
    } else {
        n.sheet(under, NAME, make)
    }
}

fn look(n: &mut Nova) {
    let it = n.my::<Bring>();
    let id = it.asked.max(MINE) + 1;
    let (find, ask) = (std::mem::take(&mut it.find), it.ask);
    *it = Bring { asked: id, loading: true, find, ask, ..Default::default() };
    n.ask_road(HERE, Up::Get { id, get: Get::Sessions });
}

pub fn hear(n: &mut Nova, id: u64, got: Result<Got, No>) {
    if id == THERE {
        // An engine from before that cannot say it has no line.
        n.my::<Offers>().there = matches!(got, Ok(Got::SessionsThere(true)));
        return;
    }
    let it = n.my::<Bring>();
    if id != it.asked || !it.loading {
        return;
    }
    it.loading = false;
    match got {
        Ok(Got::Sessions(Sessions { rows, issues })) => {
            let words =
                |it: &SessionRow| format!("{} {} {} {}", it.name, it.folder, source(it), maker(it)).to_lowercase();
            it.words = rows.iter().map(words).collect();
            (it.rows, it.issues) = (rows, issues);
            it.show();
            let find = it.find.clone();
            n.later(move |doc, _| {
                if let Some(field) = doc.get_element_by_id(SEARCH) {
                    doc.set_input_value(field, &find);
                    doc.focus(field);
                }
            });
        }
        Ok(_) => it.failed = Some("Nova couldn't search for sessions.".into()),
        Err(no) => it.failed = Some(no.words),
    }
}

fn begin(n: &mut Nova) {
    let it = n.my::<Bring>();
    if it.ticked.is_empty() || it.batch.is_some() {
        return;
    }
    let mut ticked: Vec<_> = it.ticked.drain().collect();
    ticked.sort_unstable();
    let rows = ticked.into_iter().map(|i| it.rows[i].clone()).collect();
    it.batch = Some(Batch { rows, waits: ActId::new(), came: vec![], missed: vec![], ask: it.ask.take() });
    next(n);
}

/// One at a time: what the person does elsewhere waits for one of them at most.
fn next(n: &mut Nova) {
    let Some(batch) = &mut n.my::<Bring>().batch else { return };
    batch.waits = ActId::new();
    if batch.next() == batch.rows.len() { ends(n) } else { says(n) }
}

fn says(n: &mut Nova) {
    let Some(batch) = &n.see::<Bring>().batch else { return };
    let Some(row) = batch.rows.get(batch.next()) else { return };
    let (agent, session, folder) = (row.agent.clone(), row.session.clone(), row.folder.clone());
    let act = Act::Bring { id: row.id, agent, session, folder, size: row.size, ask: batch.ask.map(|it| it.1) };
    let id = batch.waits;
    n.ask_road(HERE, Up::Do(Do { id, act }));
}

/// The engine is there, or there again. What it was asked before may never have come to it, and what it says to that is of a
/// line that it did not know yet.
pub fn welcome(n: &mut Nova, road: &str) {
    if road == HERE {
        let it = n.quiet::<Bring>();
        it.anew = true;
        it.asked += u64::from(it.loading);
    }
}

/// It knows this window now, and is asked again. Under the same id it does nothing twice.
pub fn listed(n: &mut Nova) {
    if std::mem::take(&mut n.quiet::<Bring>().anew) {
        if n.see::<Bring>().loading {
            look(n);
        }
        says(n);
        if !n.see::<Offers>().closed {
            n.ask_road(HERE, Up::Get { id: THERE, get: Get::SessionsThere });
        }
    }
}

pub fn did(n: &Nova, id: ActId) -> bool {
    n.see::<Bring>().batch.as_ref().is_some_and(|it| it.waits == id)
}

pub fn done(n: &mut Nova, outcome: Outcome) {
    let Some(batch) = &mut n.my::<Bring>().batch else { return };
    let row = &batch.rows[batch.next()];
    match outcome {
        Outcome::Ok => batch.came.push(row.id),
        Outcome::No(no) => batch.missed.push((row.name.clone(), no.words)),
    }
    next(n);
}

fn ends(n: &mut Nova) {
    let Some(Batch { came, missed, ask, .. }) = n.my::<Bring>().batch.take() else { return };
    // Its agent hears from the engine which ones came. Without any the question stays.
    if let (Some((thing, ask)), false) = (ask, came.is_empty()) {
        n.act(|d| d.answer(thing, ask, Answer::Picked(vec![0])));
    }
    if !came.is_empty() {
        closes(n);
    }
    let looks = is_up(n);
    if !missed.is_empty() {
        n.my::<Bring>().report = Some(Report { all: came.len() + missed.len(), missed, seen: false });
        return;
    }
    // Who has gone on to something else stays there.
    if !looks {
        return n.tell(if came.len() == 1 {
            "Session imported".into()
        } else {
            format!("{} sessions imported", came.len())
        });
    }
    // What came is in front now, and nothing lies over it.
    if n.is_open_over(NAME) {
        n.shut_over();
    }
    n.shut();
    // Who chose them for an agent is with that one.
    if let (Some(first), None) = (came.first(), ask) {
        super::go(n, *first);
    }
}

/// With each turn of the window: a report that nobody saw comes back as soon as nothing else is open, and what a closed sheet
/// held is let go.
pub fn turn(n: &mut Nova) {
    // The settings lie over it, and it is gone when they close.
    let (open, free) = (n.is_open(NAME) && n.desk.over() == Over::Nothing || n.is_open_over(NAME), n.nothing_is_open());
    let it = n.quiet::<Bring>();
    if let Some(report) = &mut it.report {
        if open || !free {
            report.seen = open;
        } else if report.seen {
            it.report = None;
        } else {
            // Of a menu only the interface knows, and it is not taken from under the hand.
            n.later(|doc, _| {
                if doc.query_all("body > .pop:not(.closing)").is_ok_and(|it| it.is_empty()) {
                    hand(doc, |n| {
                        if n.see::<Bring>().report.is_some() && n.nothing_is_open() {
                            sheet(n);
                        }
                    });
                }
            });
        }
    } else if !open
        && it.batch.is_none()
        && (it.loading || it.failed.is_some() || !it.words.is_empty() || !it.issues.is_empty())
    {
        *it = Bring { asked: it.asked, anew: it.anew, ..Default::default() };
    }
}

/// What one has of it afterwards, of those that are ticked or of all.
fn goes_on(ticked: usize, only_read: usize) -> String {
    const GOES: &str = "continues with the same agent and full history when you send a message.";
    match (ticked, only_read) {
        (1, 1) => "You can read it here, but not continue it.".into(),
        (1, _) => format!("It {GOES}"),
        (_, 0) => format!("Each {GOES}"),
        (all, some) if all == some => "You can read them here, but not continue them.".into(),
        (_, some) => format!("Each {GOES} {some} of them are read-only."),
    }
}

struct Sheet(NodeId);

fn keys(doc: &mut Document, ev: &mut Event) {
    // In the search it is for what stands there.
    let writes = doc.matches(ev.target, "input") && !doc.input_value(ev.target).is_empty();
    if ev.mods.primary && ev.key == Some(Key::Char('a')) && !writes {
        taken(ev);
        hand(doc, |n| n.my::<Bring>().all());
    }
}

fn lines(doc: &mut Document, list: NodeId, it: &Bring) {
    doc.bind_item_rows(list, |doc, at, _, old| {
        let node = old.unwrap_or_else(|| doc.create(Tag::Div));
        let i = it.shown[at];
        let (row, on) = (&it.rows[i], it.ticked.contains(&i));
        let sign = if row.t3 { Icon::MessageSquare } else { marks::agent(&row.agent) };
        ui!(retain doc, node =>
            <button class="row bring-row" class:marked={on} role="checkbox" aria-checked={on.to_string()} title={row.folder.clone()}
                on:click={move |doc: &mut Document, ev: &mut Event| {
                    let shift = ev.mods.shift;
                    hand(doc, move |n| n.my::<Bring>().tick(at, shift));
                }}>
                <span class="yes-box bring-box">if on { <i:{Icon::Check}/> }</span>
                <span class="room-who">
                    <span class="bring-line">
                        <span class="room-called fades">{&row.name}</span>
                        if row.end > 0 { <span class="room-more">{|doc: &mut Document, at| clock::brief(doc, at, row.end)}</span> }
                    </span>
                    <span class="bring-line room-more">
                        <span class="bring-source"><i:{sign}/>{source(row)}</span>
                        <span class="fades">{place(row)}</span>
                    </span>
                </span>
            </button>
        );
        node
    });
}

impl Area for Sheet {
    fn draw(&mut self, doc: &mut Document, n: &Nova, news: &News) {
        if !news.own::<Bring>() {
            return;
        }
        let it = n.see::<Bring>();
        doc.toggle_class(self.0, "bring-few", it.report.is_some() || it.batch.is_some() || it.rows.is_empty());
        let all = it.shown.iter().all(|i| it.ticked.contains(i));
        let count = it.ticked.len();
        let label = match count {
            0 => NAME.to_owned(),
            1 => "Import 1 session".to_owned(),
            _ => format!("Import {count} sessions"),
        };
        let only_read = it.ticked.iter().filter(|i| it.rows[**i].reason.is_some()).count();
        let mut list = None;
        ui!(retain doc, self.0 =>
            <div class="bring-sheet room-in" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <h2 class="room-head bring-head">{NAME}</h2>
                if let Some(report) = &it.report {
                    <p class="room-words bring-result">{match (report.all - report.missed.len(), report.all) {
                        (0, 1) => "Couldn't import it.".into(),
                        (0, _) => "Couldn't import any of them.".into(),
                        (came, all) => format!("Imported {came} of {all}. Not imported:"),
                    }}</p>
                    <div class="bring-missed scrolls soft-end">
                        for (i, (name, why)) in report.missed.iter().enumerate(), key = i {
                            <div class="room-who bring-one"><span class="room-called fades">{name}</span><span class="room-more">{why}</span></div>
                        }
                    </div>
                    <div class="room-ends bring-ends">
                        <button id="bring-close" class="act bare" on:click={press(shuts)}>"Close"</button>
                        <button id="bring-look" class="act main" on:click={press(look)}>"Search again"</button>
                    </div>
                } else if let Some(batch) = &it.batch {
                    <p class="room-words bring-wait" role="status">{format!("Importing {} of {}", (batch.next() + 1).min(batch.rows.len()), batch.rows.len())}</p>
                } else if it.loading {
                    <p class="room-words bring-wait" role="status">"Looking for sessions"</p>
                } else if it.rows.is_empty() {
                    <p class="room-words bring-wait" role="status">{it.failed.as_deref().unwrap_or("No sessions from other apps on this computer.")}</p>
                    <div class="bring-issues">
                        for (i, issue) in it.issues.iter().enumerate(), key = i { <p class="room-more">{issue}</p> }
                    </div>
                    <div class="room-ends bring-ends">
                        <button id="bring-close" class="act bare" on:click={press(shuts)}>"Close"</button>
                        <button id="bring-look" class="act main" on:click={press(look)}>"Search again"</button>
                    </div>
                } else {
                    <div class="bring-find">
                        <input id={SEARCH} class="types room-field bring-types" type="text" autocomplete="off" placeholder="Find a session" aria-label="Find a session"
                            on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| n.my::<Bring>().search(text))}/>
                        if !all { <button id="bring-all" class="act bare" on:click={press(|n| n.my::<Bring>().all())}>"Choose all"</button> }
                        if count > 0 {
                            <button id="bring-ticked" class="act bare" aria-pressed={it.only.to_string()} on:click={press(|n| {
                                let it = n.my::<Bring>();
                                it.only = !it.only;
                                it.show();
                            })}>{if it.only { "Show all".into() } else { format!("{count} selected") }}</button>
                        }
                    </div>
                    if it.shown.is_empty() {
                        <p class="room-words grows" role="status">"No matching sessions."</p>
                    } else {
                        {|doc: &mut Document, at| {
                            let node = ui!(retain doc, at => <div class="bring-list scrolls soft-end" role="group" aria-label="Sessions"></div>);
                            list = Some(node);
                            node
                        }}
                    }
                    <div class="bring-issues">
                        for (i, issue) in it.issues.iter().enumerate(), key = i { <p class="room-more">{issue}</p> }
                    </div>
                    <p class="room-more bring-goes">{goes_on(count, only_read)}</p>
                    <div class="room-ends bring-ends">
                        <span class="room-more">"Your originals aren't changed."</span>
                        <button id="bring-close" class="act bare" on:click={press(shuts)}>"Cancel"</button>
                        <button id="bring-now" class="act main" disabled={count == 0} on:click={press(begin)}>{label}</button>
                    </div>
                }
            </div>
        );
        if let Some(list) = list {
            doc.set_uniform_items_css(list, ItemSelection::Widget, it.shown.len(), HIGH);
            doc.set_item_overscan(list, 2);
            lines(doc, list, it);
        }
    }

    fn fit(&mut self, doc: &mut Document, n: &Nova) {
        if let Some(list) = drawn_in(doc, self.0, ".bring-list").filter(|list| doc.items_pending(*list)) {
            lines(doc, list, n.see::<Bring>());
        }
    }
}

#[cfg(test)]
#[path = "bring_tests.rs"]
mod tests;
