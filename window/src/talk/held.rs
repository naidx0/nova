//! The agent here cannot be told what the person lets agents do, so it would not answer. Over the box it says so before
//! one writes, with both ways out: another model, or to let agents do more.

use nova_desk::words;
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use crate::marks;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = nova.desk.held_back(thing);
    let forbidden = nova.desk.forbidden(thing).filter(|_| line.is_none());
    let newer = nova.desk.newer(thing).filter(|_| line.is_none());
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some((it, rights, next)) = line {
                <div class="lacks talk-held" role="status">
                    if let Some(mark) = marks::maker(&it.name) { <i:{mark}/> }
                    <div class="held-says">
                        <b>{format!("{} can't reply", it.label)}</b>
                        <span>{words::held_back(rights)}</span>
                    </div>
                    <div class="lacks-acts">
                        <button class="act lacks-yes" data-does="other" on:click={press(move |n| super::models::open(n, thing))}>"Choose another model"</button>
                        if let Some(next) = next {
                            <button class="act bare" data-does="lets" on:click={press(move |n| lets(n, thing, next))}>{words::lets(next).0}</button>
                        }
                    </div>
                </div>
            }
            if let Some(says) = forbidden { <div class="lacks talk-forbidden" role="status"><span>{says}</span></div> }
            if let Some((says, agent)) = newer {
                <div class="lacks talk-newer" role="status"><span class="lacks-says fades">{says}</span>
                    if let Some(agent) = agent {
                        <button class="act" data-does="update" on:click={press(move |n| renews(n, thing, &agent))}>"Update"</button>
                    }
                </div>
            }
        </div>
    )
}

fn renews(nova: &mut Nova, thing: ThingId, agent: &str) {
    let at = nova.desk.host_for(thing);
    nova.act(|d| d.renew(at, agent));
}

/// It counts for all agents on that computer, so it says that and can be taken back.
fn lets(nova: &mut Nova, thing: ThingId, next: nova_model::Rights) {
    let at = nova.desk.host_for(thing);
    let Some(was) = nova.desk.rights_at(at) else { return };
    nova.act_then_type(|d| d.let_agents(at, next));
    nova.tell_with(words::lets(next).1, words::UNDO, move |n| n.act(|d| d.let_agents(at, was)));
}
