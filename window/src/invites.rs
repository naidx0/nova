//! The one card on a page that is still empty: what would stand there, on the ribbon of its kind with its sign over it, and one
//! press that begins it (decided 87). A page has one of them, and never beside rows.

use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::press::press;
use crate::ribbon::{self, Words};
use crate::start::Icon;

/// So far down stands the middle of its sign, and so large is that.
const SIGN: (f32, f32) = (88.0, 72.0);
/// Its words begin so far above the lower edge.
const WORDS: f64 = 76.0;

pub struct Invites {
    /// Whose ribbon, see `ribbon::numbers::MEMBERS`.
    pub member: &'static str,
    pub sign: Icon,
    pub name: &'static str,
    pub says: &'static str,
    pub begins: &'static str,
}

impl Invites {
    pub fn draw(self, doc: &mut Document, at: NodeId, does: impl Fn(&mut Nova) + 'static) -> NodeId {
        let Self { member, sign, name, says, begins } = self;
        ui!(retain doc, at => <section class="invites" aria-label={name}>
            <div class="ribbon" aria-hidden="true">{|doc: &mut Document, at| ribbon::lies(doc, at, member, Words::Below(WORDS))}</div>
            <div>{|doc: &mut Document, at| ribbon::floats(doc, at, sign, SIGN.1, SIGN.0)}</div>
            <div class="invites-words">
                <div><h2>{name}</h2><p>{says}</p></div>
                <button class="act main" on:click={press(does)}>{begins}</button>
            </div>
        </section>)
    }
}
