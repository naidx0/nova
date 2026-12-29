//! The field of the page Connections from the plus of a box: glass over the talk, so that one stays where one is. What a
//! press does is said by the line over that box. What needs more than one press goes on on the page.

use nova_desk::services::{Service, Way};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::connect::{self, typed};
use super::{Mine, change};
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{focus, hand};

pub const NAME: &str = "Connect a service";
pub const FIELD: &str = "plus-connect";

pub fn open(nova: &mut Nova, thing: ThingId) {
    typed(nova, "");
    nova.sheet(Under::Node(format!("plus-{thing}")), NAME, move |_, at, _| Box::new(Glass { at, thing, first: true }));
}

struct Glass {
    at: NodeId,
    thing: ThingId,
    first: bool,
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let list = |show: &nova_desk::Show| matches!(show, nova_desk::Show::List | nova_desk::Show::Computers);
        if !self.first && !news.own::<Mine>() && !news.any(list) {
            return;
        }
        let page = nova.see::<Mine>().0.borrow();
        let thing = self.thing;
        ui!(retain doc, self.at => <div class="plug-glass">{|doc: &mut Document, at| connect::draw(doc, at, nova, &page, Some(thing))}</div>);
        if std::mem::take(&mut self.first) {
            focus(doc, FIELD);
        }
    }
}

/// One press on its name.
pub fn one(nova: &mut Nova, thing: ThingId, it: &'static Service) {
    if let Way::At(_) = it.way {
        nova.shut();
        typed(nova, "");
        return connect::chosen_in(nova, thing, it, None);
    }
    if it.no().is_some() {
        // The line under the field says why.
        return connect::one(nova, it);
    }
    on_page(nova, move |n| connect::one(n, it));
}

/// Goes on on the page, as soon as that is there: it begins empty.
fn on_page(nova: &mut Nova, does: impl FnOnce(&mut Nova) + 'static) {
    nova.shut();
    connect::begin(nova);
    nova.later(move |doc, _| hand(doc, does));
}

/// Enter, or the button beside the field.
pub fn enter(nova: &mut Nova, thing: ThingId) {
    let words = nova.see::<Mine>().0.borrow().plugs.words.clone();
    if let Some(it) = connect::meant(&nova.desk, &words) {
        return one(nova, thing, it);
    }
    if words.trim().is_empty() {
        return;
    }
    on_page(nova, move |n| {
        change(n, |page, _| page.plugs.words = words);
        connect::enter(n);
    });
}
