//! The model of this talk is one that its maker has taken away. One line over the box says so and since when, and one press
//! takes the one that the maker names for it.

use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use crate::marks;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = nova.desk.retired(thing);
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some((says, next, pick)) = line {
                <div class="lacks talk-held" role="status">
                    if let Some(mark) = marks::maker(&pick.agent) { <i:{mark}/> }
                    <div class="held-says"><b>{says}</b></div>
                    <div class="lacks-acts">
                        <button class="act lacks-yes" data-does="next" on:click={press(move |n| n.act_then_type(|d| d.pick(thing, pick.clone())))}>{format!("Use {next}")}</button>
                    </div>
                </div>
            }
        </div>
    )
}
