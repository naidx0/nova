//! Beside Nova's talk, over its routines: who it is for the person, and what they always want of it. Both are written where
//! they stand and kept by themselves.

use nova_desk::Desk;
use nova_model::{MemoryId, ROLE, ROLE_LETTERS, WANTS, WANTS_LETTERS};
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{Page, change};
use crate::nova::Nova;
use crate::press::{hand, holds, press, taken, typing};

/// What stands still for so long, in seconds, is kept.
const STILL: f64 = 0.8;
/// How full it is one sees from here on.
const NEAR: usize = WANTS_LETTERS * 9 / 10;
const FIELD: &str = "own-words";
pub const GIVES: &str = "Give Nova a role";
pub const KEEPS: &str = "What should Nova always keep in mind?";

#[derive(Default)]
pub struct Own {
    /// What is written now, the words, and since when they stand still.
    writes: Option<(MemoryId, String)>,
    since: Option<f64>,
    /// How it was before one wrote there.
    was: Vec<(MemoryId, String)>,
}

impl Own {
    /// When the page goes. What one writes is kept first: the field says so when it loses the keyboard.
    pub fn leave(&mut self) -> Self {
        Self { writes: self.writes.take(), since: self.since.take(), ..Self::default() }
    }

    fn before<'a>(&'a self, d: &Desk, id: MemoryId) -> Option<&'a str> {
        let now = self.writes.as_ref().filter(|it| it.0 == id).map_or_else(|| d.own_words(id), |it| &it.1);
        self.was.iter().find(|it| it.0 == id).map(|it| it.1.as_str()).filter(|was| was.trim() != now.trim())
    }

    fn keep(&mut self, d: &mut Desk) {
        if let (Some((id, text)), Some(_)) = (&self.writes, self.since.take()) {
            d.write_own(*id, text);
        }
    }

    /// Gives at which second it is kept.
    pub fn turn(&self) -> Option<f64> {
        self.since.map(|since| since + STILL)
    }
}

/// The words stand still for long enough.
pub fn keeps(nova: &mut Nova) {
    change(nova, |page, d| page.own.keep(d));
}

fn begins(nova: &mut Nova, id: MemoryId) {
    change(nova, |page, d| {
        page.own.keep(d);
        let words = d.own_words(id).to_owned();
        if !page.own.was.iter().any(|it| it.0 == id) {
            page.own.was.push((id, words.clone()));
        }
        page.own.writes = Some((id, words));
    });
    nova.focus_on(FIELD, None);
}

fn typed(nova: &mut Nova, id: MemoryId, text: &str) {
    let most = if id == ROLE { ROLE_LETTERS } else { WANTS_LETTERS };
    let clock = nova.clock;
    let words: String = text.chars().take(most).collect();
    if words.len() < text.len() {
        nova.tell(format!("{most} characters at most."));
    }
    change(nova, |page, _| (page.own.writes, page.own.since) = (Some((id, words)), Some(clock)));
}

fn ends(nova: &mut Nova, id: MemoryId) {
    change(nova, |page, d| {
        page.own.keep(d);
        page.own.writes.take_if(|it| it.0 == id);
    });
}

fn undo(nova: &mut Nova, id: MemoryId) {
    change(nova, |page, d| {
        let Some(at) = page.own.was.iter().position(|it| it.0 == id) else { return };
        let was = page.own.was.remove(at).1;
        d.write_own(id, &was);
        (page.own.writes, page.own.since) = (None, None);
    });
}

fn undoes(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, id: MemoryId) -> NodeId {
    let what = if id == ROLE { "Undo role change" } else { "Undo instructions change" };
    ui!(retain doc, at => <div>if page.own.before(&nova.desk, id).is_some() {
        // Before the field loses the keyboard, else the button is gone under the press.
        <button id={if id == ROLE { "undo-role" } else { "undo-wants" }} class="act bare" aria-label={what} on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()} on:click={press(move |n| undo(n, id))}>"Undo"</button>
    }</div>)
}

pub fn who(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let role = nova.desk.own_words(ROLE);
    let writes = page.own.writes.as_ref().filter(|it| it.0 == ROLE);
    ui!(retain doc, at =>
        <div class="nova-who">
            {|doc: &mut Document, at| super::looks::face(doc, at, nova)}
            <h2>"Nova"</h2>
            <div class="nova-is">
                if let Some((_, words)) = writes {
                    <div>{|doc: &mut Document, at| field(doc, at, ROLE, words)}</div>
                } else {
                    <button id="nova-role" class="head nova-role" title={(!role.is_empty()).then(|| role.to_owned())} aria-label={if role.is_empty() { GIVES.to_owned() } else { format!("Role: {role}") }} on:click={press(|n| begins(n, ROLE))}><span class="fades">{if role.is_empty() { GIVES } else { role }}</span></button>
                }
                <div class="undo-place">{|doc: &mut Document, at| undoes(doc, at, nova, page, ROLE)}</div>
            </div>
        </div>
    )
}

pub fn wants(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let words = nova.desk.own_words(WANTS);
    let writes = page.own.writes.as_ref().filter(|it| it.0 == WANTS);
    let many = writes.map(|it| it.1.chars().count()).filter(|many| *many >= NEAR);
    ui!(retain doc, at =>
        <section aria-label="Instructions">
            <h3 class="head"><span class="grows">"Instructions"</span>
                if let Some(many) = many { <span id="wants-full" class="digits">{format!("{many} of {WANTS_LETTERS}")}</span> }
                <div>{|doc: &mut Document, at| undoes(doc, at, nova, page, WANTS)}</div>
            </h3>
            <div class="side-plate">if let Some((_, words)) = writes {
                <div>{|doc: &mut Document, at| field(doc, at, WANTS, words)}</div>
            } else {
                <button id="nova-wants" class="row nova-wants" class:none={words.is_empty()} aria-label={if words.is_empty() { KEEPS.to_owned() } else { format!("Instructions: {words}") }} on:click={press(|n| begins(n, WANTS))}><span>{if words.is_empty() { KEEPS } else { words }}</span></button>
            }</div>
        </section>
    )
}

/// One line for the role, and a place to write in for the other.
fn field(doc: &mut Document, at: NodeId, id: MemoryId, words: &str) -> NodeId {
    let name = if id == ROLE { "Nova's role, for example: keeps the shop running" } else { KEEPS };
    let node = ui!(retain doc, at =>
        <textarea id={FIELD} class="types own-field" class:line={id == ROLE} rows="1" placeholder={name} aria-label={if id == ROLE { "Role" } else { "Instructions" }}
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| typed(n, id, &text))}
            on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Escape) || ev.key == Some(Key::Enter) && (id == ROLE || ev.mods.primary) {
                taken(ev);
                doc.blur();
            }}
            on:blur={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| ends(n, id))}></textarea>
    );
    holds(doc, FIELD, words);
    node
}
