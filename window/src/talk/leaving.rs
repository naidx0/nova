//! All of a session goes on at another computer. Under each stands what stays here or what stands in the way there, before
//! anybody presses.

use nova_desk::Show;
use nova_desk::relay::ELSEWHERE;
use nova_model::{HostId, ThingId, computer::Kind};
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use crate::areas::Area;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{item, press};
use crate::start::Icon;

/// The line in the menus of a session, where there is another computer.
pub fn line(nova: &Nova, thing: ThingId, pressed: String) -> Option<MenuItem> {
    nova.desk
        .can_go_elsewhere(thing)
        .then(|| item(marks::computer(Kind::Desktop), ELSEWHERE, move |n| open(n, thing, pressed.clone())))
}

fn open(nova: &mut Nova, thing: ThingId, pressed: String) {
    nova.act(|d| d.look_elsewhere(thing));
    nova.sheet(Under::Below(pressed), ELSEWHERE, move |_, at, _| Box::new(Sheet { at, thing }));
}

fn goes(nova: &mut Nova, thing: ThingId, on: HostId) {
    nova.shut();
    nova.act(|d| d.go_elsewhere(thing, on));
}

struct Sheet {
    at: NodeId,
    thing: ThingId,
}

impl Area for Sheet {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        if !news.any(|show| matches!(show, Show::Box(it) if *it == thing)) {
            return;
        }
        let (all, no) = match nova.desk.ways_elsewhere(thing) {
            Ok(all) => (all, None),
            Err(no) => (vec![], Some(no)),
        };
        let own = nova.desk.own_computers();
        let sign = |host: HostId| {
            let known = own.iter().find(|it| it.1.road.and_then(|road| nova.desk.host_on(road)) == Some(host));
            marks::computer(known.map_or(Kind::Desktop, |it| it.1.made))
        };
        ui!(retain doc, self.at =>
            <div class="room-sheet leaving">
                <div class="room-in">
                    <h2 class="room-head">{ELSEWHERE}</h2>
                    if let Some(no) = no { <p class="room-words" role="alert">{no}</p> }
                    if all.iter().any(|it| it.plan && it.goes) { <p class="room-words">"The plan stays on this computer."</p> }
                    for it in all.iter(), key = it.host {
                        <button class="row room-line leaving-to" title={it.stays.clone()} disabled={!it.goes} on:click={press({ let on = it.host; move |n| goes(n, thing, on) })}>
                            <i:{sign(it.host)}/>
                            <span class="room-who"><span class="room-called fades">{&it.name}</span>if !it.says.is_empty() { <span class="room-more fades">{&it.says}</span> } if !it.along.is_empty() { <span class="room-more leaving-along fades">{&it.along}</span> }</span>
                        </button>
                    }
                </div>
            </div>
        );
    }
}
