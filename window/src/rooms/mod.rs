//! The people in a thread: who else reads and writes in it, what each may do, and how somebody is invited or let go.
//! The engine keeps all of it and looks at it on every act; here is only what the sheet shows.
//!
//! An invitation is made with what it is good for before there is a link. When the sheet goes, the one that nobody used
//! yet goes too.

use nova_desk::{HERE, Reach, View};
use nova_model::{
    PersonId, ThingId,
    rooms::{May, Room, See},
};
use nova_road::{EndpointId, Invitation};
use stencil_ui::{Document, Sheet, sheet};

use crate::devices;
use crate::float::Under;
use crate::left::change::guest;
use crate::nova::Nova;

mod share;
#[cfg(test)]
mod tests;
mod view;

pub use share::{MINE, beside, card, could_share, goes_in, hear, onto_box, share_beside, share_files, share_front};
pub use view::{heads, shared_sign};

pub const SHEET: Sheet = sheet!("rooms.css");
pub const NAME: &str = "People in this session";
pub const ENDED: &str = "The owner removed your access";
const OVER: &str = "This code has expired. Invite again";
const FIELD: &str = "room-name";

#[derive(Default)]
enum Step {
    #[default]
    People,
    /// What an invitation will be good for. The smallest is what it is when nobody chooses.
    Choose { workspace: bool, may: May, see: See },
    /// The link and the digits for this one. Nothing until the engine made them.
    Offer { thing: ThingId, guest: PersonId, made: Option<Invitation>, until: f64 },
    /// What the others call the person at this window.
    Name,
}

#[derive(Default)]
pub struct Rooms {
    step: Step,
    trouble: Option<String>,
    /// What this one may do is being changed.
    changes: Option<PersonId>,
    /// The computers whose links were just used. If one is a room, that opens.
    joined: Vec<String>,
    /// What of a room is being read.
    reading: Option<share::Reading>,
    /// Counts what this asks an engine.
    asked: u64,
}

/// The room of this thread, when somebody else is in it.
pub fn of(nova: &Nova, thing: ThingId) -> Option<&Room> {
    nova.desk.company(thing)
}

/// Invitations are made by the computer that has the thread. Nova's own talk is for its person alone,
/// and so is one whose agent would not work with others.
pub fn invites(nova: &Nova, thing: ThingId) -> bool {
    local_session(nova, thing) && nova.desk.works_with_others(thing)
}

pub fn local_session(nova: &Nova, thing: ThingId) -> bool {
    let own = !guest(nova, thing) && nova.desk.nova() != Some(thing) && nova.desk.thing(thing).is_some();
    own && nova.desk.road_of(thing) == Some(HERE)
}

/// The others, by name.
pub fn names(room: &Room) -> String {
    let owner = room.me.map(|_| &room.owner);
    let guests = room.guests.iter().map(|g| &g.who).filter(|who| Some(who.id) != room.me);
    owner.into_iter().chain(guests).map(|who| who.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// Who is in it, or, when nobody is, what the first one may do.
pub fn open(nova: &mut Nova, thing: ThingId) {
    if of(nova, thing).is_none() && invites(nova, thing) {
        choose(nova, thing)
    } else {
        to(nova, Step::People)
    }
    lies(nova, thing);
}

/// The sheet on this thread lies over the window, with the step that is chosen.
fn lies(nova: &mut Nova, thing: ThingId) {
    if nova.is_open(NAME) {
        return;
    }
    let pane = nova.desk.tab().and_then(|tab| tab.pane_of(View::Thing(thing)));
    let on = match pane {
        _ if of(nova, thing).is_some() => format!("people-{thing}"),
        Some(pane) => format!("more-{pane}"),
        None => String::new(),
    };
    nova.sheet(Under::Node(on), NAME, move |_, at, _| Box::new(view::People::new(at, thing)));
}

fn choose(nova: &mut Nova, thing: ThingId) {
    to(nova, Step::Choose { workspace: false, may: May::default(), see: See::default() });
    if nova.desk.room(thing).is_none() {
        focus(nova, "");
    }
}

/// Before anybody else hears it, a person says what they are called. `now`: what they were called until now.
fn focus(nova: &mut Nova, now: &str) {
    let now = now.to_owned();
    nova.later(move |doc, _| {
        if let Some(field) = doc.get_element_by_id(FIELD) {
            doc.set_input_value(field, &now);
            doc.focus(field);
        }
    });
}

fn typed(doc: &Document) -> String {
    doc.get_element_by_id(FIELD).map(|field| doc.input_value(field).trim().to_owned()).unwrap_or_default()
}

/// To another step of the sheet. An invitation that nobody used is over with it.
fn to(nova: &mut Nova, step: Step) {
    let it = nova.my::<Rooms>();
    (it.trouble, it.changes) = (None, None);
    if let Step::Offer { thing, guest, .. } = std::mem::replace(&mut it.step, step)
        && !came(nova, thing, guest)
    {
        nova.act(|d| d.end_guest(thing, guest));
        devices::cancel(nova);
    }
}

fn came(nova: &Nova, thing: ThingId, guest: PersonId) -> bool {
    nova.desk.room(thing).is_some_and(|room| room.guests.iter().any(|g| g.who.id == guest))
}

/// First the engine writes down what it is good for, then there is a link.
fn make(nova: &mut Nova, thing: ThingId, name: &str) {
    let Step::Choose { workspace, may, see } = nova.see::<Rooms>().step else { return };
    let guest = nova.act(|d| {
        let guest = d.invite_to(thing, workspace, may, see);
        if !name.is_empty() {
            d.call_me(thing, name);
        }
        guest
    });
    let known: Vec<_> = nova.desk.rooms().flat_map(|room| &room.guests).map(|g| g.who.id.0).collect();
    to(nova, Step::Offer { thing, guest, made: None, until: f64::INFINITY });
    devices::in_turn(
        nova,
        move |c| async move {
            // A key whose room is over could not be used for the next one.
            for (key, _) in c.guests().await?.into_iter().filter(|(_, id)| !known.contains(&id.0)) {
                c.remove(key).await?;
            }
            c.invite_thread(ThingId(guest.0)).await
        },
        move |nova, answer| {
            let good = nova.clock + nova_road::ROOM_CODE.as_secs_f64();
            // Whoever left this step has ended the digits already.
            if !matches!(nova.see::<Rooms>().step, Step::Offer { guest: now, .. } if now == guest) {
                return;
            }
            match answer {
                Ok(it) => {
                    if let Step::Offer { made, until, .. } = &mut nova.my::<Rooms>().step {
                        (*made, *until) = (Some(it), good);
                    }
                }
                Err(why) => {
                    to(nova, Step::People);
                    nova.my::<Rooms>().trouble = Some(why.to_string());
                }
            }
        },
    );
}

fn let_guest(nova: &mut Nova, thing: ThingId, guest: PersonId, may: May) {
    nova.my::<Rooms>().changes = None;
    nova.act(|d| d.let_guest(thing, guest, may));
}

/// Over with one press, since every word more could be one too many. Their key opens nothing from here on. It stays
/// until the next invitation, so that their window can still hear that it is over.
fn end(nova: &mut Nova, thing: ThingId, guest: PersonId) {
    nova.act(|d| d.end_guest(thing, guest));
}

fn rename(nova: &mut Nova, thing: ThingId) {
    let now = nova.desk.room(thing).map_or("", my_name).to_owned();
    to(nova, Step::Name);
    focus(nova, &now);
}

/// What the others call the person at this window until now.
fn my_name(room: &Room) -> &str {
    let me = room.guests.iter().find(|g| Some(g.who.id) == room.me).map(|g| &g.who);
    &me.unwrap_or(&room.owner).name
}

/// Without one it still asks: the Enter behind the sixth digit can come when that had let them in already.
fn named(nova: &mut Nova, thing: ThingId, name: &str) {
    if name.is_empty() {
        return focus(nova, "");
    }
    nova.act(|d| d.call_me(thing, name));
    nova.shut();
}

/// One press, and nothing of it stays here. The owner hears of it when their computer is there; when it is away nobody
/// waits for that, because it may never come back.
fn leave(nova: &mut Nova, thing: ThingId) {
    nova.shut();
    if let Some(road) = nova.desk.road_of(thing).map(String::from) {
        if nova.desk.computer_at(&road).is_some_and(|c| c.reach == Reach::Here) {
            nova.act(|d| d.leave_room(thing));
        } else {
            left(nova, &road);
        }
    }
}

/// The owner ended it: its computer answers, and not with the room.
pub fn shut(nova: &Nova, thing: ThingId) -> bool {
    let at = nova.desk.road_of(thing).and_then(|road| nova.desk.computer_at(road));
    at.is_some_and(|c| c.reach == Reach::Away && c.words == nova_desk::words::CLOSED)
}

/// The room or the computer at the end of this road is over for this window: nothing of it stays.
pub fn left(nova: &mut Nova, road: &str) {
    let Ok(id) = road.parse::<EndpointId>() else { return };
    let road = road.to_string();
    devices::ask(
        nova,
        move |c| async move { c.remove(id).await },
        move |nova, answer| {
            if let Err(why) = answer {
                return nova.tell(why.to_string());
            }
            nova.unlink(&road);
            nova.act(|d| d.forget_computer(&road));
            devices::look(nova);
        },
    );
}

/// A link was used. Whether it leads to a computer or into a room is known once that answers.
pub fn joined(nova: &mut Nova, road: String) {
    nova.my::<Rooms>().joined.push(road);
}

/// Before each picture. Gives when the digits are over.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let it = nova.see::<Rooms>();
    let here = |road: &&String| nova.desk.computer_at(road).is_some_and(|c| c.reach == Reach::Here);
    if let Some(road) = it.joined.iter().find(here).cloned() {
        nova.my::<Rooms>().joined.retain(|it| *it != road);
        let thing = nova.desk.rooms().map(|room| room.thing).find(|it| nova.desk.road_of(*it) == Some(&*road));
        if let Some(thing) = thing.filter(|it| guest(nova, *it)) {
            nova.act(|d| d.go(View::Thing(thing)));
            to(nova, Step::Name);
            lies(nova, thing);
            focus(nova, "");
        } else {
            devices::both(nova, &road);
        }
    }
    devices::gave_up(nova);
    if !nova.is_open(NAME) {
        if !matches!(nova.see::<Rooms>().step, Step::People) {
            to(nova, Step::People);
        }
        return None;
    }
    let Step::Offer { thing, guest, until, .. } = nova.see::<Rooms>().step else { return None };
    let came = came(nova, thing, guest);
    if came || nova.clock >= until {
        to(nova, Step::People);
        nova.my::<Rooms>().trouble = (!came).then(|| OVER.into());
        return None;
    }
    Some(until).filter(|until| until.is_finite())
}
