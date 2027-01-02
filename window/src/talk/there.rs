//! A press on a step leads to the very place: the page, the file or the window that it was about, on the computer that has it.
//! What only that one can show comes in front there. Nobody works in it for that, and nothing of it comes here.

use nova_desk::{Line, Reach, View};
use nova_model::{Get, Got, HostId, InFront, Kind, LentId, Ms, No, NoCode, STOP_WAITS, ThingId, Tool, Up, files};

use stencil_ui::{Document, NodeId, ui};

use crate::nova::{Nova, now};
use crate::press::opens;
use crate::{control, plugs, windows};

use super::{links, sees};

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 46;

#[derive(Default)]
pub struct There {
    asked: u64,
    /// Only the last press is told what came of it.
    waits: Option<Press>,
}

struct Press {
    id: u64,
    at: Ms,
    road: String,
    thing: ThingId,
    what: InFront,
    /// What to do there.
    then: &'static str,
}

impl Press {
    /// By the clock on the wall: the one of the pictures stands still while this computer sleeps.
    fn counts(&self) -> bool {
        now() - self.at < STOP_WAITS
    }
}

/// Where a press on a step leads.
#[derive(Clone)]
pub enum Leads {
    /// Beside the talk, with what it drew lit.
    Drawn(View, Vec<String>),
    /// `signs`: one had to sign in there.
    To(View, bool),
    /// In the words of a `Lead`.
    Lead(Option<HostId>, String),
    Lent(LentId),
    /// The picture that it read, as it was then.
    Shot(String),
    File(String),
}

/// Nothing: a press opens what came out of it, under it.
pub fn of(nova: &Nova, thing: ThingId, it: &Line) -> Option<Leads> {
    if let Some(to) = it.to {
        return Some(it.drew.map_or(Leads::To(to, it.signs), |drew| Leads::Drawn(to, drew.shapes.clone())));
    }
    if let Some(words) = it.leads {
        return Some(Leads::Lead(nova.desk.is_on(thing), words.to_owned()));
    }
    if let Some(lent) = it.lent {
        return Some(Leads::Lent(lent));
    }
    // A picture that was read is looked at. All else that is known of that step is its name.
    let shot = it.reads.last().filter(|it| !it.path.is_empty() && sees::is_there(nova, thing, it));
    if let Some(shot) = shot {
        return Some(Leads::Shot(shot.kept.to_owned()));
    }
    let bare = it.out.trim().is_empty() && !it.live && it.wrong.is_none();
    (it.tool == Some(&Tool::Read) && bare).then(|| Leads::File(it.whole.to_owned()))
}

/// The same of a step in the words that it had while it went on. While it does, a press on what it read opens that under it, and the next
/// press shuts that, also when the turn is over by then.
pub fn of_step(nova: &Nova, thing: ThingId, it: &nova_desk::Now, reads: &[nova_desk::Shot]) -> Option<Leads> {
    use nova_desk::WayTo;
    if it.open.is_some() {
        return None;
    }
    if let Some(to) = it.leads.clone() {
        return Some(match to {
            WayTo::To(to, Some(shapes)) => Leads::Drawn(to, shapes),
            WayTo::To(to, None) => Leads::To(to, false),
            WayTo::Signs(to) => Leads::To(to, true),
            WayTo::Words(words) => Leads::Lead(nova.desk.is_on(thing), words),
            WayTo::Lent(lent) => Leads::Lent(lent),
        });
    }
    if !nova.desk.is_of_past(thing, it.id) {
        return None;
    }
    let shot = reads.last().filter(|it| !it.path.is_empty() && sees::is_there(nova, thing, it));
    if let Some(shot) = shot {
        return Some(Leads::Shot(shot.kept.to_owned()));
    }
    let (path, out) = nova.desk.command(thing, it.id)?;
    (it.sign == nova_desk::Uses::Read && it.wrong.is_empty() && out.is_empty()).then(|| Leads::File(path.to_owned()))
}

/// The path of a file that was written: what changed stands under it, and a press opens the file.
pub fn file(doc: &mut Document, at: NodeId, thing: ThingId, path: String) -> NodeId {
    let says = path.clone();
    ui!(retain doc, at =>
        <button class="file along gave-file" title="Open the file" on:click={opens(move |n| links::open_file(n, thing, &path, false))}>{says}</button>
    )
}

pub fn follow(nova: &mut Nova, thing: ThingId, to: Leads) {
    match to {
        Leads::Drawn(to, shapes) => {
            if let View::Thing(it) = to {
                plugs::lights(nova, it, shapes);
            }
            nova.act_then_type(|d| d.view_beside(thing, to));
        }
        Leads::To(to, signs) => goes(nova, thing, to, signs),
        Leads::Lead(on, words) => control::leads(nova, on, &words),
        Leads::Lent(lent) => shows(nova, thing, InFront::Lent(lent), ""),
        Leads::Shot(kept) => crate::files::looks_at(nova, thing, &kept),
        Leads::File(path) => links::open_file(nova, thing, &path, false),
    }
}

/// A step with a page, a session or a terminal. `signs`: one had to sign in there.
fn goes(nova: &mut Nova, thing: ThingId, to: View, signs: bool) {
    let page = to.thing().filter(|_| matches!(to, View::Thing(_)));
    let Some(id) = page else { return nova.act_then_type(|d| super::rows::goes(d, to)) };
    match nova.desk.thing(id).map(|it| &it.kind) {
        // Its row stands on that computer alone.
        None if !nova.desk.is_here(thing) => shows(nova, thing, InFront::Page(id), ""),
        // With the sign-ins of this computer it is another page, and an address of that computer is nobody's here.
        Some(Kind::Page { url, .. }) if (signs || files::local(url).is_some()) && !nova.desk.is_here(id) => {
            shows(nova, thing, InFront::Page(id), if signs { ". Sign in there" } else { "" });
        }
        _ => nova.act_then_type(|d| super::rows::goes(d, to)),
    }
}

/// Its session, which waits there for a yes, comes in front there.
pub fn waits(nova: &mut Nova, thing: ThingId) {
    shows(nova, thing, InFront::Page(thing), ". Say yes there");
}

/// How this window calls the computer on which that session works.
fn called(nova: &Nova, thing: ThingId) -> String {
    nova.desk.computer_for(thing).map_or_else(|| "its computer".into(), |it| it.name.to_owned())
}

/// `then`: what to do there.
fn shows(nova: &mut Nova, thing: ThingId, what: InFront, then: &'static str) {
    if let InFront::Lent(lent) = what
        && windows::in_front(nova, lent)
    {
        return;
    }
    let name = called(nova, thing);
    let Some(road) = nova.desk.road_to(thing).map(str::to_owned) else {
        return nova.tell(format!("It is on {name}. Open it there"));
    };
    // While its line is made anew the question waits for that.
    let gone =
        nova.desk.computer_at(&road).map_or(Some("is away"), |it| (it.reach == Reach::Away).then(|| it.is_gone()));
    if let Some(is) = gone {
        return nova.tell(format!("{name} {is}"));
    }
    asks(nova, Press { id: 0, at: now(), road, thing, what, then });
}

fn asks(nova: &mut Nova, mut press: Press) {
    let it = nova.my::<There>();
    it.asked += 1;
    press.id = MINE + it.asked;
    let (id, get) = (press.id, Get::Show { thing: press.thing, what: press.what });
    let road = press.road.clone();
    it.waits = Some(press);
    nova.ask_road(&road, Up::Get { id, get });
}

/// The line there is a new one. The link does not say this once more, so the window does, for as long as the press counts.
pub fn back(nova: &mut Nova, road: &str) {
    if let Some(press) = nova.my::<There>().waits.take_if(|it| it.road == road && it.counts()) {
        asks(nova, press);
    }
}

/// That computer is away after all. The press is over, also once it is back.
pub fn away(nova: &mut Nova, road: &str) {
    if let Some(it) = nova.my::<There>().waits.take_if(|it| it.road == road) {
        nova.tell(format!("{} is away", called(nova, it.thing)));
    }
}

/// Nobody there said anything in time. Gives when that will be so.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let press = nova.see::<There>().waits.as_ref()?;
    if press.counts() {
        return Some(nova.clock + (press.at + STOP_WAITS - now()) as f64 / 1_000.0);
    }
    let thing = nova.my::<There>().waits.take()?.thing;
    nova.tell(format!("{} is not answering", called(nova, thing)));
    None
}

pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Got, No>) {
    if nova.see::<There>().waits.as_ref().is_none_or(|it| (&*it.road, it.id) != (road, id)) {
        return;
    }
    let Some(Press { thing, what, then, .. }) = nova.my::<There>().waits.take() else { return };
    let name = called(nova, thing);
    nova.tell(match (got, what) {
        (Ok(Got::Shown(_)), InFront::Page(_)) => format!("Open on {name} now{then}"),
        (Ok(Got::Shown(on)), InFront::Lent(_)) => format!("In front on {} now", on.unwrap_or(name)),
        // An engine from before this question.
        (Err(no), _) if no.code == NoCode::Invalid => format!("Update Nova on {name} first"),
        (Err(no), _) => no.words.trim_end_matches('.').to_owned(),
        (Ok(_), _) => return,
    });
}
