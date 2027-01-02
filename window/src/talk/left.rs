//! One quiet line over the box of a session: something that it left running holds much memory, and for hours nobody asked it
//! for anything. The engine says so once. Nothing calls the person, and nothing stops by itself.

use nova_desk::words;
use nova_model::JobState;
use stencil_ui::{Document, ExitTransition, NodeId, ui};

use crate::clock;
use crate::fresh::runs::AGAIN;
use crate::nova::Nova;
use crate::press::press;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: nova_model::ThingId) -> NodeId {
    let left = nova.desk.left_behind(thing);
    ui!(retain doc, at =>
        <div class="behind-place">
            for it in left.iter(), key = it.job.id {
                <div class="left-behind" role="group" aria-label="Still running" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| line(doc, at, nova, it)}</div>
            }
        </div>
    )
}

fn line(doc: &mut Document, at: NodeId, nova: &Nova, it: &nova_desk::LeftBehind) -> NodeId {
    let (talk, id, since) = (it.job.thing, it.job.id, it.job.since);
    let far = nova.desk.entry(talk).and_then(|it| it.computer).filter(|_| !nova.desk.is_here(talk));
    let name = far.map_or_else(|| it.name.clone(), |far| format!("{} on {far}", it.name));
    let rest = match it.job.state {
        JobState::Runs => format!(" uses {} for ", it.holds),
        JobState::Stopping => format!(": {}", words::STOPPING),
        JobState::Stopped => " stopped".into(),
    };
    let runs = it.job.state == JobState::Runs;
    ui!(retain doc, at =>
        <div class="behind-in">
            <p class="behind-says"><span class="behind-name fades">{name}</span><span class="behind-rest">{rest}</span>if runs { <span class="behind-rest digits">{|doc: &mut Document, at| clock::brief(doc, at, since)}</span> }</p>
            if runs {
                <button class="act bare" on:click={press(move |n| n.act(|d| d.turn_job(talk, id, false)))}>{words::STOP}</button>
                <button class="act bare" on:click={press(move |n| n.act(|d| d.keep_job(talk, id)))}>"Keep"</button>
            } else if it.job.state == JobState::Stopped {
                <button class="act bare" on:click={press(move |n| n.act(|d| d.turn_job(talk, id, true)))}>{AGAIN}</button>
            }
        </div>
    )
}
