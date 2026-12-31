//! What the agent thinks or thought, in its own size and grey.

use nova_desk::words;
use nova_model::{ItemId, ThingId};
use stencil_ui::{Document, NodeId};

use super::rows;
use crate::nova::Nova;

/// As an answer is written. `live`: more of it comes.
pub fn says(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, text: &str, live: Option<ItemId>) -> NodeId {
    let text = words::citations(text, live.is_some());
    rows::write(doc, at, &nova.desk.by_name(thing, &text), live.map(|id| nova.flow.waits(id)), false)
}
