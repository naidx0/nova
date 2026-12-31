//! All that agents said to each other in one piece of work, in the order of time, beside the session. A press on a line goes
//! to that place in the talk of the one who said it, and Back leads here again.

use std::collections::HashMap;

use nova_desk::{Among, Passed, Show, words};
use nova_model::{ItemId, ThingId};
use stencil_ui::{Document, Event, NodeId, ui};

use super::passed;
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, item, press};
use crate::start::Icon;

/// Of whom one reads, and the message that lies under the pointer: its question and its answer are lit together.
#[derive(Default)]
struct Reads(HashMap<ThingId, ThingId>, Option<ItemId>);

const EVERYBODY: &str = "Everybody";

pub fn page_id(work: ThingId) -> String {
    format!("trace-{work}")
}

pub struct Page {
    work: ThingId,
    at: NodeId,
    scroll: NodeId,
    /// The newest is in sight, so the next one will be, too.
    ends: bool,
    many: usize,
}

impl Page {
    pub fn new(doc: &mut Document, host: NodeId, work: ThingId, _: &Nova) -> Self {
        let at = ui!(retain doc, host => <div class="trace"></div>);
        Self { work, at, scroll: NodeId::default(), ends: true, many: 0 }
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let work = self.work;
        if !news
            .any(|show| matches!(show, Show::Trace(it) if *it == work) || matches!(show, Show::List | Show::Thing(_)))
            && !news.own::<Reads>()
        {
            return;
        }
        let trace = nova.desk.trace(work);
        let Reads(only, lit) = nova.see::<Reads>();
        let among = nova.desk.among(work);
        let (only, lit) = (only.get(&work).copied(), *lit);
        let all: Vec<Passed> = trace
            .into_iter()
            .flat_map(|it| it.letters())
            .filter(|it| among.is_none_or(|of| of.has(it)))
            .filter(|it| only.is_none_or(|one| it.from == one || it.to == one))
            .collect();
        let (loaded, older) =
            trace.map_or((false, false), |it| (it.loaded, among.map_or(it.older, |of| it.many_among(of).1)));
        // Its own are asked for by themselves, page by page.
        let loaded = loaded && !(older && all.is_empty());
        let none = match trace.and_then(|it| it.no.as_deref()) {
            Some(why) if all.is_empty() => why,
            _ if loaded && all.is_empty() => "No agent said anything to another yet",
            _ => "",
        };
        let began = nova.desk.thing(work).map_or(0, |it| it.made);
        let more = if older { "+" } else { "" };
        if self.scroll != NodeId::default() {
            self.ends = doc.max_scroll(self.scroll).y - doc.node(self.scroll).scroll.y < 2.0;
        }
        self.many = all.len();
        ui!(retain doc, self.at =>
            <div class="trace-all">
                if loaded && none.is_empty() {
                    <div class="trace-head">
                        <span class="digits">{format!("{}{more} {}", all.len(), if all.len() == 1 && !older { "message" } else { "messages" })}</span>
                        if among.is_some() { <button class="act bare trace-all-of" on:click={press(move |n| { _ = n.my::<Reads>().0.remove(&work); n.act(|d| d.follow_all(work)); })}>{words::ALL_OF_SESSION}</button> }
                        <button id={format!("trace-who-{work}")} class="act bare trace-who" title="Whose messages to show" on:click={press(move |n| whose(n, work))}>
                            <span class="fades">{only.map_or(EVERYBODY, |it| nova.desk.name_then(it, ""))}</span><i:{Icon::ChevronDown12} class="small"/>
                        </button>
                    </div>
                }
                <div ref={&mut self.scroll} id={page_id(work)} class="trace-rows scrolls" role="log" aria-label="Messages" tabindex="0" on:pointerleave={move |doc: &mut Document, _: &mut Event| hand(doc, |n| lights(n, None))}>
                    if !none.is_empty() { <p class="trace-none">{none}</p> }
                    if older { <button class="work-line more-steps" on:click={press(move |n| n.act(|d| d.older_letters(work)))}>"Show earlier"</button> }
                    for (it, id, place) in all.iter().map(|it| (it, it.id, it.place)), key = (id, it.answer) {
                        <div class="trace-one"><button class="trace-row" class:lit={lit == Some(it.id)} title={&*it.line}
                            on:pointerenter={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| lights(n, Some(id)))}
                            on:click={press(move |n| n.act_then_type(|d| d.go_to_letter(work, place)))}>
                            <span class="trace-at digits">{words::into_it(it.at - began)}</span>
                            {|doc: &mut Document, at| passed::line(doc, at, nova, it, None)}
                        </button>
                        if it.cancels() { {|doc: &mut Document, at| passed::cancel(doc, at, it)} }</div>
                    }
                </div>
            </div>
        );
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        if self.ends && self.many > 0 {
            let most = doc.max_scroll(self.scroll).y;
            if (doc.node(self.scroll).scroll.y - most).abs() > 0.5 {
                doc.set_scroll(self.scroll, 0.0, most);
            }
        }
    }
}

fn lights(nova: &mut Nova, id: Option<ItemId>) {
    if nova.see::<Reads>().1 != id {
        nova.my::<Reads>().1 = id;
    }
}

/// Everybody, or one of those who said or heard something.
fn whose(nova: &mut Nova, work: ThingId) {
    let mut who: Vec<ThingId> = vec![];
    let among = nova.desk.among(work);
    for it in
        nova.desk.trace(work).into_iter().flat_map(|it| it.letters()).filter(|it| among.is_none_or(|of| of.has(it)))
    {
        for id in [it.from, it.to] {
            if !who.contains(&id) {
                who.push(id);
            }
        }
    }
    let now = nova.see::<Reads>().0.get(&work).copied();
    let sign = |on| if on { Icon::Check } else { Icon::MessageSquare };
    let one = |id: ThingId, nova: &Nova| {
        item(sign(now == Some(id)), nova.desk.name_then(id, "").to_owned(), move |n: &mut Nova| {
            _ = n.my::<Reads>().0.insert(work, id)
        })
    };
    let all = item(sign(now.is_none()), EVERYBODY, move |n: &mut Nova| _ = n.my::<Reads>().0.remove(&work));
    let items = [all].into_iter().chain(who.into_iter().map(|id| one(id, nova))).collect();
    nova.menu(Under::Node(format!("trace-who-{work}")), "Whose messages", items);
}

/// Those of one block, beside the session whose talk has it.
pub fn of_job(nova: &mut Nova, of: Among) {
    let work = nova.desk.work_of(of.session);
    nova.my::<Reads>().0.remove(&work);
    nova.act(|d| d.follow_job(of));
}

<<<<<<< the-base
||||||| 993d694b1b
/// The messages that this one wrote or heard, beside the session that it helps.
pub fn of(nova: &mut Nova, session: ThingId, id: ThingId) {
    let work = nova.desk.work_of(session);
    nova.my::<Reads>().0.insert(work, id);
    nova.act(|d| d.follow_all(session));
}

=======
/// All messages of this work, beside the session.
pub fn of_all(nova: &mut Nova, session: ThingId) {
    let work = nova.desk.work_of(session);
    nova.my::<Reads>().0.remove(&work);
    nova.act(|d| d.follow_all(session));
}

>>>>>>> as-it-was
/// Over the talk that one went to from here, until one goes elsewhere.
pub fn back(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let came = nova.desk.came_by(thing).is_some();
    ui!(retain doc, at =>
        <div class="came-place">
            if came { <button class="glass act came-back" on:click={press(|n| n.act(|d| d.back_to_letters()))}><i:{Icon::ArrowLeft}/>"Back to the messages"</button> }
        </div>
    )
}
