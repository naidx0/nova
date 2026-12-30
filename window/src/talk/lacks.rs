//! A service would help here and is not connected: one line over the box that says which and what for, Connect and Not now.
//! After the press it says how far that is, in the same place, and the work goes on with what is there then.

use nova_desk::services::Service;
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use crate::control::connect::{self, How};
use crate::nova::Nova;
use crate::press::press;
use crate::signs;
use crate::start::Icon;

struct Line {
    service: &'static Service,
    how: How,
    says: String,
    /// It was connected before.
    again: bool,
}

fn line(nova: &Nova, thing: ThingId) -> Option<Line> {
    if let Some((service, how, says)) = connect::how(nova, thing) {
        return Some(Line { service, how, says, again: false });
    }
    let it = nova.desk.lacks(thing)?;
    let says = it.server.and_then(|id| connect::trouble(nova, id)).unwrap_or(it.why);
    Some(Line { service: it.service, how: How::Offers, says, again: it.server.is_some() })
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = line(nova, thing);
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some(Line { service, how, says, again }) = line {
                <div class="lacks" class:there={how == How::There} role="status">
                    if how == How::Waits { <span>{|doc: &mut Document, at| signs::waits(doc, at)}</span> } else { <i:{connect::mark(service)}/> }
                    <b>{match how {
                        How::Offers => format!("{} would help here", service.name),
                        How::Waits => service.name.to_owned(),
                        How::There => format!("{} is connected", service.name),
                    }}</b>
                    <span class="fades lacks-says">{says}</span>
                    if how == How::Offers {
                        <div class="lacks-acts">
                            <button class="act main lacks-yes" on:click={press(move |n| connect::connect_in(n, thing, service))}>{if again { "Sign in again" } else { "Connect" }}</button>
                            <button class="act bare lacks-no" on:click={press(move |n| n.act(|d| d.not_now(thing, service)))}>"Not now"</button>
                        </div>
                    }
                    if how == How::Waits {
                        <div class="lacks-acts"><button class="act bare lacks-no" on:click={press(move |n| connect::cancel_in(n, thing))}>"Cancel"</button></div>
                    }
                </div>
            }
        </div>
    )
}
