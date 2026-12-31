//! Where a thing works once the person has a second computer, and the same thing at the others. Which of them that is, is
//! `nova_desk::works`.

use nova_desk::connected::{Row, Stands, here};
use nova_desk::works::{self, Place, Where};
use nova_desk::{Absent, Desk};
use stencil_ui::{Document, NodeId, ui};

use super::Page;
use super::connected::{self, act, of_server};
use crate::nova::Nova;
use crate::press::press;

/// The computer that this needs, while it is away.
pub fn away(d: &Desk, place: Place) -> Option<Absent> {
    d.absent(place.needs.filter(|_| place.at == Where::There)?)
}

/// What is wrong here with a thing that works there, and the same thing on the other computers, each under its name with
/// what one can do there.
pub fn others(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row) -> NodeId {
    let d = &nova.desk;
    let wrong = works::wrong_here(&page.connected, d, row);
    let accounts = works::accounts(d, row);
    let stands: Vec<(usize, _, Stands)> = works::others_in(d, row)
        .into_iter()
        .filter_map(|(at, id)| Some((at, d.server(id)?, page.connected.alone(d, Row::Server(id)))))
        .collect();
    if wrong.is_none() && accounts.is_empty() && stands.is_empty() {
        return at;
    }
    ui!(retain doc, at =>
        <div class="centre-says plug-others">
            for (computer, account) in accounts.iter(), key = *computer { <p>{format!("On {}: {account}", d.nick(*computer))}</p> }
            if let Some(it) = &wrong {
                <p>{format!("Here: {}", it.about)}</p>
                if let Some((words, does)) = it.does.clone() {
                    <div class="centre-ways"><button id={format!("mends-{}", connected::id_of(row))} class="act" on:click={press(move |n| act(n, row, &does))}>{words}</button></div>
                }
            }
            for (computer, server, stands) in stands.iter(), key = server.id.to_string() {
                <div class="centre-says" role="group" aria-label={format!("On {}", d.nick(*computer))}>
                    <b>{format!("On {}", d.nick(*computer))}</b>
                    {|doc: &mut Document, at| of_server(doc, at, d, server, stands, true, page.tools == Some(server.id))}
                </div>
            }
        </div>
    )
}

/// It is somewhere else than here, so nothing of this computer is said of it.
pub fn is_here(d: &Desk, place: Place) -> bool {
    place.at != Where::There || here(d).is_none()
}
