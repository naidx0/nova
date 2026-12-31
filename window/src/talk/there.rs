//! A press on a step leads to the very place: the page, the file or the window that it was about, on the computer that has it.
//! What only that one can show comes in front there. Nobody works in it for that, and nothing of it comes here.

use std::collections::HashMap;

use nova_desk::{Line, Reach, View};
use nova_model::{Get, Got, HostId, InFront, Kind, LentId, No, NoCode, ThingId, Tool, Up, files};

use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::press::opens;
use crate::{control, plugs, windows};

use super::{links, sees};

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 46;

#[derive(Default)]
pub struct There {
    asked: u64,
    /// The last press, by its number: the road that it went, and what was to be shown.
    waits: HashMap<u64, (String, ThingId, InFront, &'static str)>,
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
    if nova.desk.computer_at(&road).is_none_or(|it| it.reach == Reach::Away) {
        return nova.tell(format!("{name} is away"));
    }
    let it = nova.my::<There>();
    it.asked += 1;
    let id = MINE + it.asked;
    // Only the last press is told what came of it.
    it.waits = HashMap::from([(id, (road.clone(), thing, what, then))]);
    nova.ask_road(&road, Up::Get { id, get: Get::Show { thing, what } });
}

/// That computer is away after all. The press is over, also once it is back.
pub fn away(nova: &mut Nova, road: &str) {
    let gone = nova.my::<There>().waits.extract_if(|_, it| it.0 == road).next();
    if let Some((_, (_, thing, ..))) = gone {
        nova.tell(format!("{} is away", called(nova, thing)));
    }
}

pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Got, No>) {
    if nova.see::<There>().waits.get(&id).is_none_or(|it| it.0 != road) {
        return;
    }
    let Some((_, thing, what, then)) = nova.my::<There>().waits.remove(&id) else { return };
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
