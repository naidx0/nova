//! A service would help here. Show the destination before the person presses Connect.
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
    button: &'static str,
}

fn line(nova: &Nova, thing: ThingId) -> Option<Line> {
    if let Some((service, how, says)) = connect::how(nova, thing) {
        return Some(Line { service, how, says, button: "Connect" });
    }
    let it = nova.desk.lacks(thing)?;
    let (why, button) = match it.server {
        Some(id) => {
            let (why, button, _) = connect::trouble(nova, id);
            (why, button)
        }
        None => (None, "Connect"),
    };
    let says = match why {
        Some(why) => why,
        None if it.service.listed() => String::new(),
        None => it.why,
    };
    Some(Line { service: it.service, how: How::Offers, says, button })
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let line = line(nova, thing);
    let title = |service: &Service, how| match how {
        How::Offers => format!("{} would help here", service.name),
        How::Waits => service.name.to_owned(),
        How::There => format!("{} is connected", service.name),
    };
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some(Line { service, how, says, button }) = line {
                <div class="lacks" class:listed={service.listed()} class:there={how == How::There} role="status">
                    if how == How::Waits { <span>{|doc: &mut Document, at| signs::waits(doc, at)}</span> } else { <i:{connect::mark(service)}/> }
                    if service.listed() {
                        <div class="lacks-for">
                            <b>{title(service, how)}</b>
                            if how == How::Offers {
                                <span class="lacks-says">{service.address().unwrap_or(service.name)}</span>
                            }
                            if !says.is_empty() { <span class="fades lacks-detail">{says}</span> }
                        </div>
                    } else {
                        <b>{title(service, how)}</b>
                        <span class="fades lacks-says">{says}</span>
                    }
                    if how == How::Offers {
                        <div class="lacks-acts">
                            <button class="act main lacks-yes" on:click={press(move |n| connect::connect_in(n, thing, service))}>{button}</button>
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
