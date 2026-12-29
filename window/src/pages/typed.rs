//! The address of a page while it is typed: what it could be stands under it as in a new tab, and what is sure is written
//! behind the caret already.

use nova_desk::View;
use nova_model::ThingId;
use stencil_ui::{Document, Event, NodeId, ui};

use super::hits::{Hit, Is, hits};
use super::known::rest;
use super::{fresh, go_to, goes, near, page, page_mut, seen, types_no_more, view};
use crate::nova::{Nova, now};
use crate::press::opens;

/// So many stand under it.
const OFFERS: usize = 8;

/// Where what the person typed ends and what was written for them begins.
struct Written(usize);

/// The person types what this begins with: the rest stands there, marked, so that the next letter goes over it. `was`:
/// what was typed before, for somebody who takes letters away wants them gone.
pub fn completes(nova: &mut Nova, field: String, was: &str, typed: &str, first: Option<&Hit>) {
    let grows = typed.len() > was.len() && typed.starts_with(was);
    let sure = first.filter(|hit| grows && !matches!(hit.is, Is::Typed | Is::Look));
    let Some(rest) = sure.and_then(|hit| rest(typed, &hit.address)) else { return };
    let (typed, whole) = (typed.to_owned(), format!("{typed}{rest}"));
    nova.later(move |doc, _| {
        let Some(field) = doc.get_element_by_id(&field) else { return };
        let input = doc.node(field).input();
        // They may be further by now, or in the middle of a letter of several keys.
        if input.value() != typed || input.caret() != typed.len() || input.preedit().is_some() {
            return;
        }
        let (from, to) = (typed.chars().count(), whole.chars().count());
        doc.set_input_value(field, &whole);
        doc.select_input_range(field, from, to);
        doc.set_state(field, Written(typed.len()));
    });
}

/// The person took one letter away, or what was written for them. `first` is there only because it completes what is left, so
/// it is not what they mean.
pub fn turns_down(was: &str, typed: &str, first: Option<&Hit>) -> bool {
    let less = was.strip_prefix(typed).is_some_and(|gone| gone.chars().count() < 2);
    less && first.is_some_and(|hit| !matches!(hit.is, Is::Typed | Is::Look) && rest(typed, &hit.address).is_some())
}

/// What was written for the person goes again, when it still stands there as it came.
pub fn without(doc: &mut Document, field: NodeId) {
    let Some(at) = doc.state::<Written>(field).map(|it| it.0) else { return };
    let input = doc.node(field).input();
    if input.anchor() == at && input.caret() == input.value().len() && input.caret() > at {
        let typed = input.value()[..at].to_owned();
        doc.set_input_value(field, &typed);
    }
}

fn all(nova: &Nova, thing: ThingId) -> Vec<Hit> {
    let Some((text, _)) = page(nova, thing).and_then(|it| it.line.as_ref()) else { return vec![] };
    let web = seen(nova);
    let mut all = hits(text, &web.known, &web.here.all, &nova.desk, now(), Some(thing));
    all.truncate(OFFERS);
    all
}

/// Whether something stands under the line.
pub fn any(nova: &Nova, thing: ThingId) -> bool {
    !all(nova, thing).is_empty()
}

/// After each letter.
pub fn letter(nova: &mut Nova, thing: ThingId, text: String) {
    let Some(page) = page_mut(nova, thing) else { return };
    let (mine, address) = (page.mine, page.address.clone());
    let was = page.line.replace((text.clone(), (!text.trim().is_empty()).then_some(0)));
    // The first letter goes over the whole address.
    let was = was
        .map_or_else(|| if address.starts_with(&text) && text.len() > 1 { address } else { String::new() }, |it| it.0);
    let offers = all(nova, thing);
    let first = offers.first().cloned();
    if turns_down(&was, &text, first.as_ref())
        && let Some(look) = offers.iter().position(|it| it.is == Is::Look)
        && let Some((_, at)) = page_mut(nova, thing).and_then(|it| it.line.as_mut())
    {
        *at = Some(look);
    }
    completes(nova, view::address_id(thing), &was, &text, first.as_ref());
    if mine {
        match first.filter(|it| it.is == Is::Known) {
            Some(hit) => near::near(nova, &hit.address),
            None => near::typed(nova, &text),
        }
    }
}

/// Down and Up.
pub fn step(nova: &mut Nova, thing: ThingId, down: bool) {
    let most = all(nova, thing).len();
    let Some((_, at)) = page_mut(nova, thing).and_then(|it| it.line.as_mut()) else { return };
    let to = match *at {
        None => 0,
        Some(at) if down => at + 1,
        Some(at) => at.saturating_sub(1),
    };
    if to < most {
        *at = Some(to);
    }
}

/// `typed`: what stands in the line.
pub fn enter(nova: &mut Nova, thing: ThingId, typed: &str) {
    let at = page(nova, thing).and_then(|it| it.line.as_ref()?.1);
    match at.and_then(|at| all(nova, thing).into_iter().nth(at)) {
        // As it was typed: a file is said by its path, and one that is not there by its name.
        Some(hit) if hit.is != Is::Typed => takes(nova, thing, hit),
        _ => go_to(nova, thing, typed),
    }
}

fn takes(nova: &mut Nova, thing: ThingId, hit: Hit) {
    types_no_more(nova, thing);
    match hit.is {
        Is::Open(page) | Is::Closed(page) if nova.desk.in_a_tab().is_none() => {
            nova.act(|d| d.go(View::Thing(page)));
            nova.focus_box();
        }
        _ => goes(nova, thing, hit.address, hit.name),
    }
}

/// Under the line, over the page.
pub fn offers(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let meant = page(nova, thing).and_then(|it| it.line.as_ref()?.1);
    let all = all(nova, thing);
    let key = |i| {
        if meant == Some(i) {
            "Enter"
        } else if i == meant.map_or(0, |it| it + 1) {
            "Down"
        } else {
            ""
        }
    };
    // A press on it leaves the keyboard in the line: without it the line would be gone before the press came.
    ui!(retain doc, at =>
        <div class="glass page-offers" role="group" aria-label="What Enter does" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}>
            for (i, hit) in all.iter().enumerate(), key = i {
                <div>{|doc: &mut Document, at| {
                    let to = hit.clone();
                    fresh::row(doc, at, nova, hit, meant == Some(i), key(i), opens(move |n| takes(n, thing, to.clone())))
                }}</div>
            }
        </div>
    )
}
