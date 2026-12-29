//! Who answers: a sheet of glass over the word that says it. A search, every program with its models, and how hard it
//! thinks. Where there is room a chart stands beside them. What stands in the list, and where, the desk knows.

use nova_desk::{InList, Move, Show, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::{chart, slider};
use crate::areas::Area;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, hand, press, taken, typing};
use crate::reach;
use crate::start::Icon;

const NAME: &str = "Models";
/// As in the sheet of styles: the names alone, and with the chart.
const WIDE: f32 = 476.0;
pub const BOTH: f32 = 662.0;
/// Leave room for the effort and index without taking it from the model name.
const INDEX: f32 = 754.0;
/// Of it the names, their air and the air of the sheet.
pub const ALONE: f32 = 262.0;
/// In a window that is less high there is no room for a chart.
pub const TALL: f32 = 640.0;
/// Five points in a field of 16.
const STAR: &str = "M8 2.2 9.8 5.9 13.8 6.5 10.9 9.3 11.6 13.3 8 11.4 4.4 13.3 5.1 9.3 2.2 6.5 6.2 5.9Z";

pub fn open(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.choose_model(thing));
    // There is one sheet at a time, and Nova's talk is one: there the list stands in it.
    if reach::chooses(nova, thing) {
        return;
    }
    nova.my::<chart::Over>().0 = None;
    let charts = nova.roomy && nova.tall && nova.desk.has_chart();
    let wide = if !charts {
        WIDE
    } else if nova.desk.uses_index() {
        INDEX
    } else {
        BOTH
    };
    let under = Under::Above { place: format!("paper-{thing}"), pressed: format!("model-{thing}"), wide };
    nova.sheet(under, NAME, move |_, at, _| Box::new(Models { charts, ..Models::new(at) }));
}

/// The talk whose message waits for a press in the list.
#[derive(Default)]
struct Asks(Option<ThingId>);

/// Before each picture. When the first agent does not answer, the list comes by itself, and goes once somebody has the
/// message. Whoever closes it before that finds it in the box.
pub fn turn(nova: &mut Nova) {
    let asks = nova.desk.asks_who();
    if nova.see::<Asks>().0 == asks {
        return;
    }
    nova.my::<Asks>().0 = asks;
    match asks {
        Some(thing) if nova.is_open(NAME) || reach::choosing(nova) => nova.act(|d| d.choose_model(thing)),
        Some(thing) => open(nova, thing),
        None if reach::chose(nova) || !nova.is_open(NAME) => {}
        None => nova.shut(),
    }
}

pub struct Models {
    at: NodeId,
    charts: bool,
    field: NodeId,
    list: NodeId,
    /// The one that was brought in sight last, and nothing before the first picture.
    seen: Option<Option<usize>>,
}

impl Models {
    pub fn new(at: NodeId) -> Self {
        Self { at, charts: false, field: NodeId::default(), list: NodeId::default(), seen: None }
    }
}

impl Area for Models {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::Models | Show::Control))
            && !news.own::<chart::Over>()
            && !news.own::<chart::Held>()
        {
            return;
        }
        let Some(c) = nova.desk.choosing() else { return };
        let mut rows = c.rows();
        // The name of the one program that is here says nothing.
        if rows.iter().filter(|it| matches!(it, InList::Head(_))).count() == 1 && c.find.is_empty() {
            rows.retain(|it| !matches!(it, InList::Head(_)));
        }
        // An agent that cannot be told what the person lets agents do says so before it is chosen.
        let at = nova.desk.host_for(c.thing);
        let rights = nova.desk.rights_at(at);
        let rests = |agent: &str| rights.filter(|_| nova.desk.unheld(at, nova_model::of_account(agent).0).is_some());
        let index = nova.desk.uses_index();
        let dots = if index || self.charts { nova.desk.chart() } else { vec![] };
        let mut scores = vec![None; c.all.len()];
        if index {
            let step = nova.see::<chart::Held>().0.unwrap_or(c.effort);
            for dot in &dots {
                let mine = c.chosen.is_some_and(|i| dot.ways.contains(&i));
                let (did, exact) = dot.at(if mine { step } else { dot.usual });
                if exact {
                    for &i in &dot.ways {
                        // Providers can expose different steps for the same model.
                        if c.all[i].efforts == c.all[dot.model].efforts {
                            scores[i] = Some(did);
                        }
                    }
                }
            }
        }
        let over = nova.see::<chart::Over>().0.filter(|_| self.charts);
        ui!(retain doc, self.at =>
            <div class="models" class:both={self.charts} class:ranked={index} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <div class="models-names">
                if let Some(asks) = &c.asks { <p class="models-asks" role="status">{asks}</p> }
                <label class="types models-find"><i:search/>
                    <input ref={&mut self.field} class="models-field" placeholder={words::FIND_MODEL} aria-label={words::FIND_MODEL}
                        on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| n.act(|d| d.find_model(&text)))}/>
                </label>
                <div ref={&mut self.list} class="models-all scrolls" role="listbox" aria-label="Models">
                    if rows.is_empty() {
                        <p class="models-none">{if c.find.is_empty() && nova.here().is_some_and(|it| nova.desk.looks_for_agents(it)) {
                            words::LOOKS_FOR_AGENTS.to_owned()
                        } else if c.find.is_empty() {
                            "No program here is signed in, so no model can answer yet.".to_owned()
                        } else {
                            words::no_model(&c.find)
                        }}</p>
                    }
                    for row in rows, key = row {
                        <div>match row {
                            InList::Head(group) => <p class="head models-of">if let Some(mark) = c.agent_of(group).and_then(marks::maker) { <i:{mark}/> }<span class="fades">{c.head(group)}</span>if let Some(it) = c.agent_of(group).and_then(rests) { <span class="models-rests">{words::cannot_hold(it)}</span> }</p>,
                            InList::Model(i) => <div class="row model-row" class:on={c.lit.or(c.chosen) == Some(i)} class:over={over == Some(i)}
                                on:pointerenter={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, true)}
                                on:pointerleave={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, false)}>
                                <button class="model-one" tabindex="-1" role="option" aria-selected={(c.chosen == Some(i)).to_string()}
                                    on:click={press(move |n| takes(n, i))}><span class="fades">{c.title(i)}</span></button>
                                if let Some(did) = scores[i] {
                                    <div class="model-result" title={format!("{}{}", c.title(i), did.says)}
                                        on:click={press(move |n| takes(n, i))}>
                                        if let Some(effort) = did.effort.and_then(|step| c.all[i].efforts.get(step)) {
                                            <span>{words::effort(effort)}</span>
                                        }
                                        <span class="model-index digits">{if self.charts { did.score.to_string() } else { format!("AA {}", did.score) }}</span>
                                    </div>
                                }
                                <button class="model-star" tabindex="-1" class:on={c.starred(i)} aria-pressed={c.starred(i).to_string()}
                                    aria-label={if c.starred(i) { "Take from the favourites" } else { "Make it a favourite" }}
                                    on:click={press(move |n| n.act(|d| d.star_model(i)))}>
                                    <svg viewBox="0 0 16 16" fill={if c.starred(i) { "currentColor" } else { "none" }} stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"><path d={STAR}/></svg>
                                </button>
                            </div>,
                            InList::More(group) => <button class="row models-more" class:open={c.is_unfolded(group)} aria-expanded={c.is_unfolded(group).to_string()}
                                on:click={press(move |n| n.act(|d| d.unfold_models(group)))}>
                                <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>{c.more(group)}
                            </button>,
                        }</div>
                    }
                </div>
                if c.chosen.is_some() { {|doc: &mut Document, at| slider::draw(doc, at, c.efforts(), c.effort)} }
                </div>
                if self.charts { {|doc: &mut Document, at| chart::draw(doc, at, nova, c, &dots)} }
            </div>
        );
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let Some(c) = nova.desk.choosing() else { return };
        if self.seen.is_none() {
            doc.focus(self.field);
        }
        // What one can read has no tip that says it again.
        for one in doc.query_all_in(self.list, ".model-one").unwrap_or_default() {
            let cut =
                doc.children(one).first().is_some_and(|name| doc.scroll_size(*name).w > doc.box_size(*name).w + 0.5);
            let name = doc.text_content(one);
            if cut { doc.set_attr(one, "title", name) } else { doc.remove_attr(one, "title") }
        }
        let lit = c.lit.or(c.chosen);
        if self.seen != Some(lit) {
            let first = self.seen.replace(lit).is_none();
            if let Some(row) = drawn(doc, ".model-row.on") {
                let block = if first { ScrollBlock::Center } else { ScrollBlock::Nearest };
                doc.scroll_into_view_within(row, self.list, block);
            }
        }
    }
}

/// Up and down move, left and right turn the effort while nothing is typed, Enter picks and closes, S with the command key
/// gives a star.
fn keys(doc: &mut Document, ev: &mut Event) {
    if ev.key == Some(Key::Char('s')) && ev.mods.primary {
        ev.prevent();
        return hand(doc, |n| {
            if let Some(i) = n.desk.choosing().and_then(|c| c.lit.or(c.chosen)) {
                n.act(|d| d.star_model(i));
            }
        });
    }
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt {
        return;
    }
    let typed = !doc.input_value(ev.target).is_empty();
    let does = match ev.key {
        Some(Key::Up) => Move::Up,
        Some(Key::Down) => Move::Down,
        Some(Key::Left) if !typed => Move::Left,
        Some(Key::Right) if !typed => Move::Right,
        Some(Key::Enter) => Move::Enter,
        _ => return,
    };
    taken(ev);
    hand(doc, move |n| {
        n.act(|d| d.move_model(does));
        goes(n);
    });
}

/// Nothing is chosen here any more, so the sheet goes, too.
fn goes(nova: &mut Nova) {
    if nova.desk.choosing().is_none() && !reach::chose(nova) {
        nova.shut();
    }
}

pub(super) fn takes(nova: &mut Nova, i: usize) {
    nova.act(|d| d.take_model(i));
    goes(nova);
}
