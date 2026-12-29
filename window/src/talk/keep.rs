//! "Keep how we did this": a talk becomes a skill of its project. One says when to use it; the name and the messages are
//! there already.

use std::collections::HashSet;

use nova_desk::skills::Piece;
use nova_desk::{Show, words};
use nova_model::{ItemId, SkillId, ThingId, WorkspaceId};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use crate::areas::Area;
use crate::control::{self, List};
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{focus, hand, press, taken, typing};
use crate::start::Icon;

pub const NAME: &str = "Keep how we did this";
const CALLED: &str = "keep-name";
const WHEN: &str = "keep-when";
/// So much of the talk's own name is offered as a name.
const OFFERED: usize = 5;
/// A folder with a longer name is refused.
const LONGEST: usize = 64;

#[derive(Default)]
struct Keeps(Option<Keep>);

/// The messages stay as they were when it was opened, so that nothing moves while the agent goes on.
struct Keep {
    thing: ThingId,
    project: WorkspaceId,
    place: String,
    pieces: Vec<Piece>,
    ticked: HashSet<ItemId>,
    name: String,
    when: String,
    /// It was handed over under this name.
    sent: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stands {
    Writes,
    /// Nobody can keep two under one name.
    Taken,
    Keeping,
    Kept,
}

impl Keep {
    fn stands(&self, nova: &Nova) -> Stands {
        let known = nova.desk.skills(self.project);
        let there = |name: &str| {
            let is = |id: &SkillId| matches!(id, SkillId::Project(folder) if folder.eq_ignore_ascii_case(name));
            matches!(known, Some(Ok(all)) if all.iter().any(|it| is(&it.id)))
        };
        match &self.sent {
            Some(name) if there(name) => Stands::Kept,
            Some(_) if known.is_none() || nova.desk.skill_keeping(self.thing) => Stands::Keeping,
            _ if there(&folder(&self.name)) => Stands::Taken,
            _ => Stands::Writes,
        }
    }

    fn whole(&self) -> bool {
        !folder(&self.name).is_empty() && !self.when.trim().is_empty() && !self.ticked.is_empty()
    }
}

/// The name as its folder has it, on every kind of computer.
fn folder(name: &str) -> String {
    let mut all = String::new();
    for c in name.trim().to_lowercase().chars() {
        let c = if c.is_whitespace() { '-' } else { c };
        let fits =
            c.is_alphanumeric() || !all.is_empty() && matches!(c, '-' | '_' | '.') && !(c == '-' && all.ends_with('-'));
        if fits && all.len() + c.len_utf8() <= LONGEST {
            all.push(c);
        }
    }
    all.trim_end_matches(['-', '.']).to_owned()
}

/// There is a project here to keep it in, and the agent has finished something.
pub fn can(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.project_at(thing).is_some_and(|it| !it.away) && nova.desk.skill_pieces(thing).iter().any(|it| !it.mine)
}

pub fn open(nova: &mut Nova, thing: ThingId, pressed: String) {
    let Some((project, place)) = nova.desk.project_at(thing).map(|it| (it.id, it.name.to_owned())) else { return };
    let pieces = nova.desk.skill_pieces(thing);
    let title = nova.desk.thing(thing).map_or("", |it| &it.name);
    let name = folder(&title.split_whitespace().take(OFFERED).collect::<Vec<_>>().join(" "));
    let ticked = pieces.iter().filter(|it| it.last).map(|it| it.item).collect();
    nova.act(|d| d.ask_skills(project));
    nova.my::<Keeps>().0 = Some(Keep { thing, project, place, pieces, ticked, name, when: String::new(), sent: None });
    nova.sheet(Under::Below(pressed), NAME, |_, at, _| Box::new(Glass { at, kept: false }));
    nova.focus_on(WHEN, None);
}

fn change(nova: &mut Nova, does: impl FnOnce(&mut Keep)) {
    if let Some(keep) = &mut nova.my::<Keeps>().0 {
        does(keep);
    }
}

/// Enter in a field and the button do the same. What is missing gets the keyboard.
fn go(nova: &mut Nova) {
    let Some(keep) = &nova.see::<Keeps>().0 else { return };
    if keep.stands(nova) != Stands::Writes {
        return;
    }
    if !keep.whole() {
        let missing = if folder(&keep.name).is_empty() { CALLED } else { WHEN };
        return nova.focus_on(missing, None);
    }
    let items = keep.pieces.iter().map(|it| it.item).filter(|it| keep.ticked.contains(it)).collect();
    let (thing, name, when) = (keep.thing, folder(&keep.name), keep.when.trim().to_owned());
    change(nova, |keep| keep.sent = Some(name.clone()));
    nova.act(|d| d.keep_skill(thing, items, name, when));
}

struct Glass {
    at: NodeId,
    kept: bool,
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Control | Show::Box(_) | Show::Note(_))) && !news.own::<Keeps>() {
            return;
        }
        let Some(keep) = &nova.see::<Keeps>().0 else { return };
        let stands = keep.stands(nova);
        let kept = stands == Stands::Kept;
        ui!(retain doc, self.at =>
            <div class="keep">
                if kept {
                    <div>{|doc: &mut Document, at| done(doc, at, keep)}</div>
                } else {
                    <div>{|doc: &mut Document, at| write(doc, at, keep, stands)}</div>
                }
            </div>
        );
        // The field that had the keyboard is gone.
        if kept && !self.kept {
            focus(doc, "keep-close");
        }
        self.kept = kept;
    }
}

fn done(doc: &mut Document, at: NodeId, keep: &Keep) -> NodeId {
    let name = keep.sent.as_deref().unwrap_or_default();
    ui!(retain doc, at =>
        <div class="keep-all" role="status">
            <h2 class="keep-head keep-kept"><i:check/>{format!("Kept as {name}")}</h2>
            <p class="keep-says">{format!("{}, agents can use it from their next message on.", words::in_project(&keep.place))}</p>
            <div class="keep-acts">
                <button class="act bare plug-no" on:click={press(|n| { n.shut(); control::open(n, List::Connected); })}>"Show in Connections"</button>
                <button id="keep-close" class="act main" on:click={press(Nova::shut)}>"Done"</button>
            </div>
        </div>
    )
}

fn write(doc: &mut Document, at: NodeId, keep: &Keep, stands: Stands) -> NodeId {
    let name = folder(&keep.name);
    let (says, wrong) = match stands {
        Stands::Taken => (format!("There is already a skill called {name}. Choose another name."), true),
        _ if name.is_empty() => ("Give it a short name.".into(), false),
        _ => (format!("{}, as {name}", words::in_project(&keep.place)), false),
    };
    let ready = stands == Stands::Writes && keep.whole();
    ui!(retain doc, at =>
        <div class="keep-all">
            <h2 class="keep-head">{NAME}</h2>
            <label class="keep-label" for={WHEN}>"When should they use it?"</label>
            <div>{|doc: &mut Document, at| line(doc, at, WHEN, "When I ask for the numbers of the week", &keep.when, |keep, text| keep.when = text)}</div>
            <label class="keep-label" for={CALLED}>"Name"</label>
            <div>{|doc: &mut Document, at| line(doc, at, CALLED, "weekly-numbers", &keep.name, |keep, text| keep.name = text)}</div>
            <p id="keep-place" class="keep-place" class:wrong={wrong} role="status">{says}</p>
            <p class="keep-label">"What it keeps"</p>
            <div class="keep-pieces scrolls" role="group" aria-label="What it keeps">
                for it in keep.pieces.iter(), key = it.item {
                    <div>{|doc: &mut Document, at| piece(doc, at, it, keep.ticked.contains(&it.item))}</div>
                }
            </div>
            <div class="keep-acts">
                <button class="act bare plug-no" on:click={press(Nova::shut)}>"Not now"</button>
                <button id="keep-go" class="act main" disabled={!ready} on:click={press(go)}>{if stands == Stands::Keeping { "Keeping" } else { "Keep it" }}</button>
            </div>
        </div>
    )
}

fn piece(doc: &mut Document, at: NodeId, it: &Piece, on: bool) -> NodeId {
    let id = it.item;
    let who = if it.mine { "You" } else { "Agent" };
    ui!(retain doc, at =>
        <button class="row keep-piece" class:on={on} role="checkbox" aria-checked={on.to_string()} title={it.line.clone()} on:click={press(move |n| change(n, |keep| {
            if !keep.ticked.remove(&id) { keep.ticked.insert(id); }
        }))}>
            <span class="keep-tick">if on { <i:{Icon::Check12} class="small"/> }</span>
            <span class="keep-who">{who}</span>
            <span class="fades">{&it.line}</span>
        </button>
    )
}

fn line(
    doc: &mut Document,
    at: NodeId,
    id: &'static str,
    hint: &str,
    begins: &str,
    types: fn(&mut Keep, String),
) -> NodeId {
    let fresh = doc.get_element_by_id(id).is_none();
    let node = ui!(retain doc, at =>
        <input id={id} class="types keep-line" type="text" autocomplete="off" placeholder={hint}
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| change(n, |keep| types(keep, text)))}
            on:keydown={|doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) {
                taken(ev);
                hand(doc, go);
            }}/>
    );
    if fresh {
        doc.sync_input_value(node, FieldIdentity::Stable, begins);
    }
    node
}
