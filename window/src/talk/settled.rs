//! The session is settled: one line over the box says so, with the way back. One that reads it later would not know it, because
//! all else looks as it did.

use nova_desk::words;
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    // Of one whose work went on elsewhere another line says more.
    let over = nova.desk.thing(thing).is_some_and(|it| it.relay.to.is_some());
    let line = nova.desk.settled_by(thing).filter(|_| !over).map(|(whose, name)| (whose, words::put_away(name)));
    let again = nova.desk.can_start_again(thing);
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some((whose, says)) = line {
                <div class="lacks talk-settled" role="status">
                    <i:{Icon::Settle}/>
                    <b>{words::SETTLED}</b>
                    <span class="fades lacks-says">{says}</span>
                    <div class="lacks-acts">
                        if again { <button class="act bare" data-does="again" title={nova_desk::then(nova_desk::START_AGAIN)} on:click={press(move |n| n.act_then_type(|d| d.again(thing)))}>{nova_desk::START_AGAIN}</button> }
                        <button class="act lacks-yes" data-does="back" on:click={press(move |n| n.act_then_type(|d| d.settle(whose, false)))}>"Bring back"</button>
                    </div>
                </div>
            }
        </div>
    )
}
