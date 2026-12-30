//! More of a number under a box that was pressed.

use nova_desk::{Fact, Meter, Show, load_meters, words};
use nova_model::{Fill, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::Busy;
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::usage::{called, pace};

/// As wide as `.foot-more`.
const WIDE: f32 = 332.0;

/// It hangs from the line and not from the number, which can be switched off there. How full the context is stands at the
/// right end of its line, and so does what fills it.
fn place(fact: Fact, of: Option<ThingId>) -> Under {
    let line = of.map_or("foot-says".into(), |it| format!("under-{it}"));
    if fact == Fact::Talk { Under::Above { place: line.clone(), pressed: line, wide: WIDE } } else { Under::Node(line) }
}

pub fn name(fact: Fact) -> &'static str {
    Fact::UNDER.into_iter().chain(Fact::FOOT).find(|it| it.0 == fact).map_or("", |it| it.2)
}

pub fn is(nova: &Nova, fact: Fact, of: Option<ThingId>) -> bool {
    nova.is_open_at(name(fact), &place(fact, of))
}

pub fn show(nova: &mut Nova, fact: Fact, of: Option<ThingId>) {
    super::card::away(nova);
    nova.sheet(place(fact, of), name(fact), move |_, at, _| Box::new(More { at, fact, of }));
}

struct More {
    at: NodeId,
    fact: Fact,
    of: Option<ThingId>,
}

impl Area for More {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Computers | Show::Tabs | Show::List | Show::Thing(_)))
            && !news.own::<Busy>()
        {
            return;
        }
        let road = self.of.and_then(|it| nova.desk.road_of(it)).unwrap_or(super::front(nova));
        let meters = nova.see::<Busy>().of(road).map_or(vec![], |it| load_meters(it, self.fact));
        let context = self.of.filter(|_| self.fact == Fact::Talk).and_then(|it| Some((it, nova.desk.memory(it)?)));
        ui!(retain doc, self.at =>
            <div class="foot-more digits">
                if let Some((thing, it)) = context { {|doc: &mut Document, at| full(doc, at, nova, thing, &it)} }
                for (n, one) in meters.iter().enumerate(), key = (n, one.name.clone()) { <div>{|doc: &mut Document, at| meter(doc, at, one)}</div> }
            </div>
        );
    }
}

/// How full the context is, with what, and one press that makes room.
fn full(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Fill) -> NodeId {
    let words = format!("{} of {}", words::tokens(it.used), words::tokens(it.all));
    let one = Meter { name: "Context".into(), words, part: Some(it.part()), ..Meter::default() };
    ui!(retain doc, at =>
        <div>
            <div title={format!("{} of {}", words::exact(it.used), words::exact(it.all))}>{|doc: &mut Document, at| meter(doc, at, &one)}</div>
            if let Some(at) = nova.desk.shortened(thing).filter(|_| false) { <p class="foot-fills"><span>"Shortened"</span>{|doc: &mut Document, node| crate::clock::ago(doc, node, at)}</p> }
            for (name, count) in words::fills(it), key = name { <p class="foot-fills"><span>{name}</span><span title={words::exact(count)} aria-label={words::exact(count)}>{|doc: &mut Document, at| crate::count::awake(doc, at, &words::tokens(count))}</span></p> }
            if nova.desk.can_shorten(thing) {
                <button class="act pill memory-now" on:click={press(move |n| {
                    n.act(|d| d.shorten(thing));
                    n.focus_box();
                })}>{words::SHORTEN}</button>
            }
        </div>
    )
}

/// A name, its number at the right, and a line that is as full as it is.
pub fn meter(doc: &mut Document, at: NodeId, it: &Meter) -> NodeId {
    let full =
        it.part.filter(|_| it.limit.is_none()).map(|part| format!("width: {:.1}%", part.clamp(0.012, 1.0) * 100.0));
    ui!(retain doc, at =>
        <div class="foot-meter">
            <p>{|doc: &mut Document, at| called(doc, at, it.parts())}<span>{|doc: &mut Document, at| crate::count::awake(doc, at, &it.words)}</span></p>
            if let Some(full) = full { <div class="foot-line" aria-hidden="true"><div style={full}></div></div> }
            if let Some(limit) = &it.limit { {|doc: &mut Document, at| pace::bar(doc, at, limit, "foot-line", true)} }
            if let Some(under) = it.under.as_ref() { <p class="foot-under fades">{under}</p> }
        </div>
    )
}
