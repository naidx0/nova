//! A folder on another computer: the dialog of this system cannot look there, so its engine says what there is.

use nova_model::{Folders, Get, Got, No, ThingId, Up};
use stencil_ui::{Document, Event, NodeId, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{ends, press};
use crate::start::Icon;

pub const NAME: &str = "Choose a folder";
/// The window's own count for this starts here. Those for rooms and changes are far below.
pub const MINE: u64 = 1 << 43;
const PATH: &str = "elsewhere-path";

#[derive(Default)]
pub struct Looks {
    thing: Option<ThingId>,
    /// The computer: its road, its name and its number in the desk.
    road: String,
    name: String,
    computer: usize,
    asked: u64,
    there: Option<Folders>,
    no: Option<String>,
}

/// False when it is this computer that the session is for.
pub fn open(nova: &mut Nova, thing: ThingId) -> bool {
    let far =
        nova.desk.computer_for(thing).and_then(|it| it.road).filter(|road| *road != nova_desk::HERE).map(str::to_owned);
    let all = nova.desk.own_computers();
    let Some((computer, road, name)) = all.into_iter().find_map(|(at, it)| {
        let road = it.road.filter(|road| Some(*road) == far.as_deref())?;
        Some((at, road.to_owned(), it.name.to_owned()))
    }) else {
        return false;
    };
    let it = nova.my::<Looks>();
    *it = Looks { thing: Some(thing), road, name, computer, asked: it.asked, ..Looks::default() };
    look(nova, "");
    // As long as nobody can answer there is no box, and "Project" stands alone.
    let button =
        if crate::first::minute(nova, thing).is_some() { "new-project".into() } else { format!("project-{thing}") };
    nova.sheet(Under::Node(button), NAME, |_, at, _| Box::new(Sheet { at, shown: String::new() }));
    true
}

fn look(nova: &mut Nova, at: &str) {
    let it = nova.my::<Looks>();
    it.asked += 1;
    let (id, road) = (MINE + it.asked, it.road.clone());
    nova.ask_road(&road, Up::Get { id, get: Get::Folders(at.trim().into()) });
}

pub fn hear(nova: &mut Nova, id: u64, got: Result<Got, No>) {
    let it = nova.my::<Looks>();
    if id != MINE + it.asked {
        return;
    }
    match got {
        Ok(Got::Folders(there)) => (it.there, it.no) = (Some(there), None),
        Ok(_) => {}
        // What was there stays, so one goes on from it.
        Err(no) => it.no = Some(no.words),
    }
}

/// The session works there from now on.
fn takes(nova: &mut Nova) {
    let it = nova.see::<Looks>();
    let (Some(thing), Some(there)) = (it.thing, &it.there) else { return };
    let (computer, folder) = (it.computer, there.at.clone());
    nova.shut();
    let project = nova.act(|d| d.project_for(computer, folder));
    nova.act_then_type(|d| d.choose_project(thing, project));
}

struct Sheet {
    at: NodeId,
    /// The path that the field has.
    shown: String,
}

impl Area for Sheet {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Looks>() {
            return;
        }
        let it = nova.see::<Looks>();
        let there = it.there.as_ref();
        let name = there.map_or("", |there| nova_model::files::names(&there.at).next().unwrap_or(&there.at)).to_owned();
        let below = |folder: &str| {
            let at = there.map_or("", |there| &there.at);
            // As that computer writes its paths, not this one.
            let slash = if at.contains('\\') { '\\' } else { '/' };
            format!("{}{slash}{folder}", at.trim_end_matches(slash))
        };
        ui!(retain doc, self.at =>
            <div class="room-sheet">
                <div class="room-in">
                    <h2 class="room-head">{format!("A folder on {}", it.name)}</h2>
                    <input id={PATH} class="types room-field" type="text" autocomplete="off" placeholder="Its path" aria-label="Its path"
                        on:keydown={|doc: &mut Document, ev: &mut Event| ends(doc, ev, |n, text| if let Some(text) = text { look(n, &text) } else { n.shut() })}/>
                    if let Some(no) = &it.no { <p class="room-words" role="alert">{no}</p> }
                    else if there.is_none() { <p class="room-words" role="status">"One moment."</p> }
                    if let Some(there) = there {
                        <div class="elsewhere scrolls soft-end" role="group" aria-label="Folders">
                            if let Some(up) = &there.up {
                                <button id="elsewhere-up" class="row room-line" on:click={press({ let up = up.clone(); move |n| look(n, &up) })}><i:{Icon::ArrowUp}/><span class="room-called fades">"One up"</span></button>
                            }
                            for folder in there.names.iter(), key = folder.clone() {
                                <button class="row room-line elsewhere-one" on:click={press({ let to = below(folder); move |n| look(n, &to) })}><i:folder/><span class="room-called fades">{folder}</span></button>
                            }
                        </div>
                        if there.names.is_empty() { <p class="room-words">"No folders in it."</p> }
                    }
                    <div class="room-ends">
                        <button id="elsewhere-not" class="act bare" on:click={press(Nova::shut)}>"Cancel"</button>
                        if there.is_some() { <button id="elsewhere-take" class="act main" on:click={press(takes)}>{format!("Work in {name}")}</button> }
                    </div>
                </div>
            </div>
        );
        if let Some(there) = there.filter(|there| there.at != self.shown) {
            self.shown.clone_from(&there.at);
            if let Some(field) = doc.get_element_by_id(PATH) {
                doc.set_input_value(field, &there.at);
            }
        }
    }
}
