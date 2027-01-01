//! What goes on now stands under the row of a new tab: who needs the person, the agents at work, the servers of this computer
//! and the commands in terminals. One press goes there. Nothing goes on: nothing stands there.

use std::collections::HashSet;

use nova_desk::{HERE, Need, View, words};
use nova_model::{Get, Got, Job, JobId, JobState, Ms, No, Port, Running, ThingId, Up};
use stencil_ui::{Document, Event, NodeId, ui};

use super::runs::{Does, drawn, goes, turns};

use crate::nova::Nova;
use crate::pages::{self, End, Hit, Is};
use crate::press::{Press, opens, press, soon};
use crate::start::Icon;
use crate::{marks, unroll};

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 39;
/// Seconds from one look at the computer to the next, while a new tab is in sight.
const EVERY: f64 = 5.0;
/// And while nobody touched the window for long.
const RESTS: f64 = 60.0;
/// An answer that did not come by then is lost: its engine went away in between.
const LOST: f64 = 20.0;
/// The first picture takes several turns, and is there by then.
const FIRST: f64 = 0.1;

#[derive(Clone, Debug, PartialEq)]
enum One {
    Session(ThingId),
    Job(Job),
    Other(Running),
}

/// What a row is known by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Id {
    Session(ThingId),
    Job(JobId),
    Port(u16),
    Terminal(ThingId),
    Name(String),
}

impl One {
    fn id(&self) -> Id {
        match self {
            Self::Session(id) => Id::Session(*id),
            Self::Job(it) => Id::Job(it.id),
            Self::Other(it) => match (&it.port, it.terminal) {
                (_, Some(id)) => Id::Terminal(id),
                (Some(it), _) => Id::Port(it.port),
                _ => Id::Name(it.name.clone()),
            },
        }
    }

    fn ports(&self) -> &[Port] {
        match self {
            Self::Session(_) => &[],
            Self::Job(it) => &it.ports,
            Self::Other(it) => it.port.as_slice(),
        }
    }

    fn terminal(&self) -> Option<ThingId> {
        match self {
            Self::Session(_) => None,
            Self::Job(it) => it.terminal,
            Self::Other(it) => it.terminal,
        }
    }

    /// The same program, of which more is known by now: whose it is, or where it listens.
    fn became(&self, now: &Self) -> bool {
        let port = |it: &Port| now.ports().iter().any(|now| now.port == it.port);
        matches!((self, now), (Self::Job(_), Self::Other(_)) | (Self::Other(_), Self::Job(_)))
            && (self.terminal().is_some() && self.terminal() == now.terminal() || self.ports().iter().any(port))
    }
}

/// The rows as they stood when the pointer came, for that new tab: nothing moves under a hand.
struct Held {
    new: ThingId,
    rows: Vec<(Id, One)>,
    /// It is over what stands under them: then not even a new one comes at their end.
    under: bool,
}

/// What stands there now.
struct Row {
    key: Id,
    is: One,
    /// Whether it still goes on.
    there: bool,
}

#[derive(Default)]
pub struct Going {
    /// What this computer said last beside the jobs of its sessions.
    others: Vec<Running>,
    /// Which question was the last, whether its answer is still to come, and when it was asked.
    asked: u64,
    out: bool,
    at: Option<f64>,
    /// When it was asked how much each holds.
    weighed: Option<f64>,
    /// When the first question may go out: whoever presses Nova waits for the first picture, and not for this.
    begins: Option<f64>,
    held: Option<Held>,
    /// The new tabs where one sees all of them, and those with room for one column only.
    open: HashSet<ThingId>,
    slim: HashSet<ThingId>,
}

/// The new tabs in front that show them. Not one behind a pane that fills the room.
fn in_sight(nova: &Nova) -> Vec<ThingId> {
    if !pages::has_sessions(nova) {
        return vec![];
    }
    shown(nova).into_iter().filter(|new| super::beside(nova, *new).is_none()).collect()
}

/// All new tabs in front that show a list of what runs, also that of one session.
fn shown(nova: &Nova) -> Vec<ThingId> {
    let new = |view: View| if let View::New(new) = view { Some(new) } else { None };
    let all = nova.desk.tab().into_iter().flat_map(|tab| tab.panes()).filter_map(|it| new(it.view));
    let shown = |new: &ThingId| !pages::begins(nova, *new) && !super::has_ways(nova, *new);
    all.filter(shown).collect()
}

/// Looks at the computer only while somebody sees it. Gives when the next look is due.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    [others(nova), weighs(nova)].into_iter().flatten().reduce(f64::min)
}

/// How much each holds, wherever a list of them is in sight: here, in the side of a session or over its box.
fn weighs(nova: &mut Nova) -> Option<f64> {
    if nova.unseen || shown(nova).is_empty() && !nova.is_open(crate::talk::going::NAME) {
        return None;
    }
    let (clock, pause) = (nova.clock, if nova.rests { RESTS } else { EVERY });
    let due = nova.see::<Going>().weighed.map_or(0.0, |at| at + pause);
    if clock < due {
        return Some(due);
    }
    nova.quiet::<Going>().weighed = Some(clock);
    nova.act(|d| d.ask_weights());
    Some(clock + pause)
}

fn others(nova: &mut Nova) -> Option<f64> {
    let seen = in_sight(nova);
    // A press took that new tab away from under the pointer, which then never left it.
    if nova.see::<Going>().held.as_ref().is_some_and(|it| !seen.contains(&it.new)) {
        nova.my::<Going>().held = None;
    }
    if nova.unseen || seen.is_empty() {
        return None;
    }
    let (clock, it) = (nova.clock, nova.see::<Going>());
    let begins = it.begins.unwrap_or(clock + FIRST);
    if clock < begins {
        nova.quiet::<Going>().begins = Some(begins);
        return Some(begins);
    }
    let pause = if nova.rests { RESTS } else { EVERY };
    let due = it.at.map_or(0.0, |at| at + if it.out { LOST } else { pause });
    if clock < due {
        // A wake that is ordered comes, also when nobody sees the window by then. An answer is mostly there at once, so for
        // the one that is lost none is ordered far ahead.
        let next = clock + EVERY - (clock - it.at.unwrap_or(clock)) % EVERY;
        return Some(if it.out { due.min(next) } else { due });
    }
    let it = nova.my::<Going>();
    (it.asked, it.out, it.at) = (it.asked + 1, true, Some(clock));
    let id = MINE + it.asked;
    nova.ask_road(HERE, Up::Get { id, get: Get::Running });
    Some(clock + EVERY)
}

/// What went on a minute ago is nothing for whoever comes back.
pub fn anew(nova: &mut Nova) {
    if !nova.see::<Going>().out {
        let it = nova.quiet::<Going>();
        (it.at, it.weighed) = (None, None);
    }
}

pub fn hear(nova: &mut Nova, id: u64, got: Result<Got, No>) {
    if id != MINE + nova.see::<Going>().asked {
        return;
    }
    let it = nova.my::<Going>();
    it.out = false;
    // An engine that cannot say it has said nothing.
    it.others = if let Ok(Got::Running(all)) = got { all } else { vec![] };
}

/// What this computer would say, and it is not asked again.
#[cfg(test)]
pub fn pretends(nova: &mut Nova, all: Vec<Running>) {
    let it = nova.my::<Going>();
    (it.asked, it.at, it.others) = (it.asked + 1, Some(f64::MAX), all);
    it.out = false;
}

/// It was asked just now, and the answer is lost on the way.
#[cfg(test)]
pub fn loses(nova: &mut Nova) {
    let it = nova.my::<Going>();
    (it.asked, it.out) = (it.asked + 1, true);
}

/// How often it was looked for.
#[cfg(test)]
pub fn looks(nova: &Nova) -> u64 {
    nova.see::<Going>().asked
}

/// Whether an answer is still to come.
#[cfg(test)]
pub fn waits(nova: &Nova) -> bool {
    nova.see::<Going>().out
}

/// In their order: who needs the person, who works, what listens, what runs in a terminal.
fn live(nova: &Nova) -> Vec<(Id, One)> {
    let d = &nova.desk;
    let asks = d.needs().iter().filter_map(|it| if let Need::Asks(id) = it { Some(*id) } else { None });
    let mut talks: Vec<_> = asks.collect();
    for id in d.running() {
        // A helper goes on within the session that it helps.
        let helps = d.thing(*id).and_then(|it| it.from).is_some_and(|it| d.thing(it).is_some_and(|it| it.is_thread()));
        if !helps && !talks.contains(id) {
            talks.push(*id);
        }
    }
    let jobs: Vec<_> = d.jobs_running().into_iter().cloned().map(One::Job).collect();
    let taken: HashSet<u16> = jobs.iter().flat_map(|it| it.ports().iter().map(|it| it.port)).collect();
    let own = |it: &&Running| it.port.as_ref().is_none_or(|it| !taken.contains(&it.port));
    let others = nova.see::<Going>().others.iter().filter(own).cloned().map(One::Other);
    let mut rest: Vec<_> = jobs.into_iter().chain(others).collect();
    // What holds much and nobody uses is what one looks for here, the largest first.
    let alone = |it: &One| if let One::Job(it) = it { d.left_alone(it) } else { None };
    rest.sort_by_key(|it| (std::cmp::Reverse(alone(it)), it.ports().is_empty()));
    // A terminal keeps its row whatever turns out to run in it. Two can run in one, and the second has its own.
    let mut seen = HashSet::new();
    let known = |it: One| {
        let key = it.terminal().filter(|id| seen.insert(*id)).map_or_else(|| it.id(), Id::Terminal);
        (key, it)
    };
    talks.into_iter().map(One::Session).chain(rest).map(known).collect()
}

fn stands(all: Vec<(Id, One)>) -> Vec<Row> {
    all.into_iter().map(|(key, is)| Row { key, is, there: true }).collect()
}

fn held(nova: &Nova, held: &Held) -> Vec<Row> {
    let mut live = live(nova);
    let mut takes = |old: &(Id, One), so: &dyn Fn(&(Id, One)) -> bool| {
        live.iter().position(so).map(|at| Row { key: old.0.clone(), is: live.remove(at).1, there: true })
    };
    let mut rows: Vec<_> = held.rows.iter().map(|old| takes(old, &|it| it.0 == old.0)).collect();
    // Only what is nobody else's by now can be what one of them became.
    for (row, old) in rows.iter_mut().zip(&held.rows).filter(|it| it.0.is_none()) {
        *row = takes(old, &|it| old.1.became(&it.1));
    }
    let ended = |(row, old): (Option<Row>, &(Id, One))| {
        row.unwrap_or_else(|| Row { key: old.0.clone(), is: old.1.clone(), there: false })
    };
    let mut all: Vec<_> = rows.into_iter().zip(&held.rows).map(ended).collect();
    if !held.under {
        all.extend(stands(live));
    }
    all
}

fn rows(nova: &Nova, new: ThingId) -> Vec<Row> {
    let mut all = match nova.see::<Going>().held.as_ref().filter(|it| it.new == new) {
        Some(it) => held(nova, it),
        None => stands(live(nova)),
    };
    // In the half of a split it stands among the open tabs already, or right beside.
    let (offered, beside) = (nova.desk.offered(new), nova.desk.beside_half(new));
    let there = |id: &ThingId| beside.contains(id) || offered.iter().any(|it| it.main == View::Thing(*id));
    all.retain(|it| !matches!(&it.is, One::Session(id) if there(id)));
    all
}

/// The sessions among them, which stand nowhere else under this box.
pub fn sessions(nova: &Nova) -> Vec<ThingId> {
    let state = nova.see::<Going>();
    let all = state.held.as_ref().map_or_else(|| stands(live(nova)), |it| held(nova, it));
    all.into_iter().filter_map(|it| if let One::Session(id) = it.is { Some(id) } else { None }).collect()
}

pub fn is_held(nova: &Nova, new: ThingId) -> bool {
    nova.see::<Going>().held.as_ref().is_some_and(|it| it.new == new)
}

/// So many go on now, and in so many columns they stand there.
pub fn many(nova: &Nova, new: ThingId) -> (usize, usize) {
    (live(nova).len(), if nova.see::<Going>().slim.contains(&new) { 1 } else { 2 })
}

/// The pointer came over them, or over what stands `under` them, or it left.
pub fn holds(nova: &mut Nova, new: ThingId, under: bool, over: bool) {
    let was = nova.see::<Going>().held.as_ref().is_some_and(|it| (it.new, it.under) == (new, under));
    if over != was {
        let now = over.then(|| Held { new, rows: live(nova), under });
        nova.my::<Going>().held = now;
    }
}

/// How wide its page is, from each picture.
pub fn fit(doc: &mut Document, nova: &Nova, new: ThingId, (under, wide): (NodeId, f32)) {
    reads(doc, under, nova.larger());
    let slim = wide < 640.0;
    if wide > 0.0 && nova.see::<Going>().slim.contains(&new) != slim {
        soon(doc, move |n| {
            let all = &mut n.my::<Going>().slim;
            if slim {
                all.insert(new)
            } else {
                all.remove(&new)
            };
        });
    }
}

/// The room and the words for which a row was measured.
#[derive(PartialEq)]
struct Fitted(f32, String);

/// Six letters of whose it is, and the end of it that fades. With less room it goes away whole, and the name has all of it.
const READ: f32 = 54.0;

fn reads(doc: &mut Document, under: NodeId, larger: f32) {
    for row in doc.query_all_in(under, ".now-on .goes").unwrap_or_default() {
        let now = Fitted(doc.rect(row).raw().w, doc.text_content(row));
        let second = doc.query_all_in(row, ".goes-second").unwrap_or_default();
        let Some(second) = second.first().copied().filter(|_| doc.state::<Fitted>(row) != Some(&now)) else { continue };
        doc.set_state(row, now);
        doc.remove_class(second, "offline");
        let cut = doc.rect(second).raw().w < READ * larger && doc.max_scroll(second).x > 1.0;
        doc.toggle_class(second, "offline", cut);
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId) -> NodeId {
    let all = rows(nova, new);
    let state = nova.see::<Going>();
    let (slim, rows) = (state.slim.contains(&new), super::room(nova, new).rows);
    let most = if slim { rows } else { 2 * rows };
    // So many there were when the pointer came: a new one makes no column of its own under it.
    let were = state.held.as_ref().filter(|it| it.new == new).map_or(all.len(), |it| it.rows.len());
    let (first, more) = all.split_at(all.len().min(most));
    // One goes down the first column and then down the second. The first ones fill theirs, the others share.
    // Those that were alone in one stay so, whatever comes meanwhile.
    let one = if slim || were <= rows.min(super::ALONE) { most } else { super::tall(were, rows) };
    let other = if slim { usize::MAX } else { were.saturating_sub(most).div_ceil(2).max(rows) };
    let open = state.open.contains(&new);
    let says = if open { "Show less".to_owned() } else { format!("{} more", more.len()) };
    ui!(retain doc, at =>
        <div>
            if !all.is_empty() {
                <div class="now-on" role="group" aria-label="In progress"
                    on:pointerenter={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| holds(n, new, false, true))}
                    on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| holds(n, new, false, false))}>
                    {|doc: &mut Document, at| columns(doc, at, nova, new, first, one)}
                    if !more.is_empty() {
                        {|doc: &mut Document, at| unroll::rolls(doc, at, open, |doc, at| columns(doc, at, nova, new, more, other))}
                        <button class="act bare now-on-more digits" aria-expanded={open.to_string()} on:click={press(move |n| {
                            let all = &mut n.my::<Going>().open;
                            if !all.remove(&new) { all.insert(new); }
                        })}><span>{says}</span></button>
                    }
                </div>
            }
        </div>
    )
}

/// `each`: so many stand in the first column, and the rest in the second.
fn columns(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, all: &[Row], each: usize) -> NodeId {
    let (one, two) = all.split_at(all.len().min(each));
    ui!(retain doc, at =>
        <div class="now-on-columns">
            for (n, part) in [one, two].into_iter().enumerate().filter(|it| !it.1.is_empty()), key = n {
                <div class="now-on-column">
                    for it in part.iter(), key = it.key.clone() {
                        <div class="run">{|doc: &mut Document, at| row(doc, at, nova, new, it)}</div>
                    }
                </div>
            }
        </div>
    )
}

/// "Shop on Studio" when that is another computer.
fn from(what: &str, computer: Option<&str>) -> String {
    computer.map_or_else(|| what.to_owned(), |it| format!("{what} on {it}"))
}

fn row(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &Row) -> NodeId {
    match &it.is {
        One::Session(id) => session(doc, at, nova, new, *id),
        One::Job(is) => job(doc, at, nova, new, is, it.there),
        One::Other(is) => other(doc, at, nova, new, is, it.there),
    }
}

fn session(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, id: ThingId) -> NodeId {
    let Some(it) = nova.desk.entry(id) else { return at };
    let project = if it.project == words::NO_PROJECT { "" } else { it.project };
    let far = it.computer.filter(|_| !nova.desk.is_here(id));
    let second = match nova.desk.waits_for(id) {
        Some(it) if it.text.is_empty() => it.short.to_owned(),
        Some(it) => it.text.to_owned(),
        None if project.is_empty() => far.unwrap_or_default().to_owned(),
        None => from(project, far),
    };
    let picture = |doc: &mut Document, at| ui!(retain doc, at => <span class="goes-picture"><span class="now-on-sign">{|doc: &mut Document, at| marks::small(doc, at, it.sign, marks::kind(it.kind))}</span></span>);
    let goes = opens(move |n| n.act_then_type(|d| d.finds_into(new, id)));
    pages::leads(doc, at, false, picture, [it.name, &second], End::of(&it), goes)
}

/// Its page takes the place of the new tab.
fn page(new: ThingId, port: &Port, name: &str) -> Press {
    let hit = Hit { is: Is::Typed, address: port.address(), name: name.to_owned() };
    opens(move |n| pages::takes(n, new, hit.clone()))
}

/// The terminal it runs in, as long as nobody put that away.
fn shell(nova: &Nova, new: ThingId, terminal: Option<ThingId>) -> Option<Press> {
    let id = terminal.filter(|id| nova.desk.thing(*id).is_some_and(|it| !it.settled))?;
    Some(goes(new, View::Thing(id)))
}

/// The title of its page, or the folder it runs in: "node" would say nothing. And with neither where it listens.
fn called(port: &Port, folder: &str) -> String {
    let folder = nova_model::files::names(folder).next();
    let title = port.page.as_deref().filter(|it| !it.is_empty());
    title.or(folder).map_or_else(|| format!("localhost:{}", port.port), str::to_owned)
}

fn job(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &Job, there: bool) -> NodeId {
    let shown = it.ports.iter().find(|it| it.page.is_some());
    let port = shown.or(it.ports.first());
    let name = port.map_or_else(|| it.words.clone(), |port| called(port, &it.folder));
    let talk = nova.desk.entry(it.thing);
    let second = talk
        .as_ref()
        .map_or(String::new(), |talk| from(talk.name, talk.computer.filter(|_| !nova.desk.is_here(it.thing))));
    // The page of another computer is on that one: from here the address leads to something else.
    let opens_it = shown.filter(|_| there && it.state == JobState::Runs && nova.desk.is_here(it.thing));
    let (talk, call) = (it.thing, it.call);
    let to = opens_it.map(|port| page(new, port, &name)).or_else(|| shell(nova, new, it.terminal));
    let to = to.unwrap_or_else(|| opens(move |n: &mut Nova| n.act(|d| d.go_to(talk, call))));
    let again = there && nova.desk.starts_again(it);
    let mut does = vec![];
    if there && it.state == JobState::Runs {
        let to = opens(move |n: &mut Nova| n.act(|d| d.go_to(talk, call)));
        does.extend((!second.is_empty()).then(|| Does::goes_there(second.clone(), to)));
    }
    if there && it.state != JobState::Stopping {
        does.push(turns(it, again));
    }
    let end = match it.state {
        JobState::Stopped if there => End::says(""),
        state => end(there, state == JobState::Stopping, port, it.since, nova.desk.job_holds(it)),
    };
    drawn(doc, at, (&it.words, !there || again), icon(port), [&name, &second], end, Some(to), does)
}

fn other(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &Running, there: bool) -> NodeId {
    let port = it.port.as_ref();
    let name = port.map_or_else(|| it.name.clone(), |port| called(port, &it.name));
    let second = if it.terminal.is_some() { "Terminal" } else { "Outside Nova" };
    let to = port.filter(|_| there).map(|port| page(new, port, &name)).or_else(|| shell(nova, new, it.terminal));
    // Nova ends only what was started in it.
    let stops = it.terminal.filter(|_| there);
    let stops = stops.map(|id| Does::stops(press(move |n| n.act(|d| d.turn_job(id, JobId(id.0), false)))));
    let end = end(there, false, port, it.since, nova_desk::holds(it.mega));
    drawn(doc, at, (&name, !there), icon(port), [&name, second], end, to, stops.into_iter().collect())
}

fn icon(port: Option<&Port>) -> Icon {
    if port.is_some() { Icon::Globe } else { Icon::Terminal }
}

/// How it stands with it, else how much it holds, for how long it runs, and its port at the end.
fn end(there: bool, stops: bool, port: Option<&Port>, since: Ms, holds: Option<String>) -> End<'static> {
    match port {
        _ if !there => End::says("Ended"),
        _ if stops => End::says("Stopping"),
        Some(it) => End::Runs(holds, Some(since), Box::new(End::says(it.port.to_string()))),
        None => End::Runs(holds, None, Box::new(End::Ago(since))),
    }
}
