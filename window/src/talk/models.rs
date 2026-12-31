//! Who answers: a sheet of glass over the word that says it. A search, every program with its models, and how hard it
//! thinks. Where there is room a chart stands beside them. What stands in the list, and where, the desk knows.

use nova_desk::connected::{Does, Row};
use nova_desk::{Choosing, Desk, Did, InList, Move, Show, words};
use nova_model::{Rights, ThingId};
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::{chart, slider};
use crate::areas::Area;
use crate::control::connected;
use crate::first;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, hand, press, taken, typing};
use crate::reach;
use crate::start::Icon;
use crate::unroll::rolls;

const NAME: &str = "Models";
/// As in the sheet of styles: the names alone, and with the chart.
const WIDE: f32 = 560.0;
const BOTH: f32 = 704.0;
/// Leave room for the effort and index without taking it from the model name.
const INDEX: f32 = 796.0;
/// In a window that is less high there is no room for a chart.
pub const TALL: f32 = 640.0;
const LOW: f32 = 860.0;
/// Five points in a field of 16.
const STAR: &str = "M8 2.2 9.8 5.9 13.8 6.5 10.9 9.3 11.6 13.3 8 11.4 4.4 13.3 5.1 9.3 2.2 6.5 6.2 5.9Z";

pub fn open(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.choose_model(thing));
    // There is one sheet at a time, and Nova's talk is one: there the list stands in it.
    if reach::chooses(nova, thing) {
        return;
    }
    // Each provider is to be in sight at once. Where that leaves no room for what one of them offers, and the model in use
    // stands on top anyway, none is open.
    let open = nova.desk.choosing().filter(|c| nova.high < LOW && c.folds()).and_then(|c| {
        c.rows()
            .iter()
            .any(|it| matches!(it, InList::Last(_)))
            .then(|| (0..c.providers.len()).find(|n| c.is_open(*n)))?
    });
    if let Some(open) = open {
        nova.act(|d| {
            d.open_provider(open);
            d.light_model(None);
        });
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
    nova.sheet(under, NAME, move |_, at, _| Box::new(Models { charts, short: false, ..Models::new(at) }));
}

/// The same for the message that is being changed at the box.
pub fn open_waiting(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.choose_model_of(thing, true));
    nova.my::<chart::Over>().0 = None;
    let under = Under::Above { place: format!("paper-{thing}"), pressed: format!("waits-model-{thing}"), wide: WIDE };
    nova.sheet(under, NAME, move |_, at, _| Box::new(Models::new(at)));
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
    /// It stands in the box of Nova's talk, which has little room.
    short: bool,
    field: NodeId,
    list: NodeId,
    /// The one that was brought in sight last, and nothing before the first picture.
    seen: Option<Option<InList>>,
    /// The highest that the list was in a window of this size. It gets no lower, or the field would go away under the hands.
    high: (f32, f32),
    /// The room of the chart's field.
    room: Option<[f32; 2]>,
    dots_in: NodeId,
}

impl Models {
    pub fn new(at: NodeId) -> Self {
        Self {
            at,
            charts: false,
            short: true,
            field: NodeId::default(),
            list: NodeId::default(),
            seen: None,
            high: (0.0, 0.0),
            room: None,
            dots_in: NodeId::default(),
        }
    }
}

impl Models {
    /// What stands there now is measured before anything of it goes.
    fn stays_as_high(&mut self, doc: &mut Document, nova: &Nova) {
        if self.seen.is_none() || self.charts || self.high.0 != doc.viewport.h || !self.is_whole(doc, nova.larger()) {
            return;
        }
        let high = doc.box_size(self.list).h / nova.larger();
        if high > self.high.1 + 0.5 {
            self.high.1 = high;
            doc.set_style(self.list, format!("min-height: {high:.1}px"));
        }
    }

    /// Before it has got its room it is as high as all that it holds. Below the list there is the effort.
    fn is_whole(&self, doc: &mut Document, larger: f32) -> bool {
        let it = doc.rect(self.list).raw();
        it.y >= 0.0 && it.y + it.h + 48.0 * larger <= doc.viewport.h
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
        self.stays_as_high(doc, nova);
        let Some(c) = nova.desk.choosing() else { return };
        let (mut rows, at, lines) = (c.rows(), c.at(), c.folds() && c.find.is_empty());
        // The name of the one program that is here says nothing.
        if rows.iter().filter(|it| matches!(it, InList::Head(_))).count() == 1 && c.find.is_empty() && !c.folds() {
            rows.retain(|it| !matches!(it, InList::Head(_)));
        }
        // An agent that cannot be told what the person lets agents do says so before it is chosen.
        let home = nova.desk.host_for(c.thing);
        let rests = |agent: &str| {
            let agent = nova_model::of_account(agent).0;
            nova.desk.agent_may(home, agent).filter(|_| nova.desk.unheld(home, agent).is_some())
        };
        // What a provider offers stands in its line and comes and goes with it.
        let mut all: Vec<(InList, Vec<InList>)> = vec![];
        let mut inside = false;
        for row in rows {
            match all.last_mut() {
                Some((_, its)) if inside && matches!(row, InList::Model(_) | InList::More(_) | InList::Head(_)) => {
                    its.push(row);
                }
                _ => all.push((row, vec![])),
            }
            inside = matches!(all.last(), Some((InList::Provider(_), _)));
        }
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
        // It can stand there twice, and says so on the first of its lines.
        let for_new = rows_first(&all, c.chosen).filter(|_| nova.desk.for_new().is_some());
        let beside = Beside { over, scores, charts: self.charts, for_new };
        let one =
            |doc: &mut Document, at_: NodeId, row: InList| row_of(doc, at_, c, row, at == Some(row), &beside, &rests);
        ui!(retain doc, self.at =>
            <div class="models" class:lines={lines} class:both={self.charts} class:ranked={index} class:short={self.short} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <div class="models-names">
                if let Some(asks) = &c.asks { <p class="models-asks" role="status">{asks}</p> }
                <label class="types models-find"><i:search/>
                    <input ref={&mut self.field} class="models-field" placeholder={words::FIND_MODEL} aria-label={words::FIND_MODEL}
                        on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| n.act(|d| d.find_model(&text)))}/>
                </label>
                <div ref={&mut self.list} class="models-all scrolls" role="listbox" aria-label="Models"
                    // Who opens a provider goes on typing.
                    on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}>
                    if all.is_empty() {
                        <p class="models-none">{if c.find.is_empty() && nova.here().is_some_and(|it| nova.desk.looks_for_agents(it)) {
                            words::LOOKS_FOR_AGENTS.to_owned()
                        } else if c.find.is_empty() {
                            "Sign in to an agent first".to_owned()
                        } else {
                            words::no_model(&c.find)
                        }}</p>
                    }
                    for (row, its) in all.iter(), key = *row {
                        <div class="models-part" class:open={!its.is_empty()}>
                            {|doc: &mut Document, at| one(doc, at, *row)}
                            if matches!(row, InList::Provider(_)) {
                                {|doc: &mut Document, at| rolls(doc, at, !its.is_empty(), |doc, at| ui!(retain doc, at =>
                                    <div class="models-its scrolls">for row in its.iter(), key = *row { <div>{|doc: &mut Document, at| one(doc, at, *row)}</div> }</div>
                                ))}
                            }
                        </div>
                    }
                </div>
                if c.chosen.is_some() { {|doc: &mut Document, at| slider::draw(doc, at, c.efforts(), c.effort)} }
                </div>
                if self.charts { {|doc: &mut Document, at| chart::draw(doc, at, nova, c, &dots, self.room, &mut self.dots_in)} }
            </div>
        );
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let Some(c) = nova.desk.choosing() else { return };
        if self.seen.is_none() {
            doc.focus(self.field);
        }
        if self.high.0 != doc.viewport.h {
            self.high = (doc.viewport.h, 0.0);
            doc.set_style(self.list, "");
        }
        if self.charts {
            let size = doc.box_size(self.dots_in);
            let room = [size.w, size.h].map(|it| it / nova.larger());
            if self.room.is_none_or(|was| was.iter().zip(room).any(|(was, is)| (was - is).abs() > 0.5)) {
                self.room = Some(room);
                self.draw(doc, nova, &News::first());
            }
        }
        // What one can read has no tip that says it again.
        for one in doc.query_all_in(self.list, ".model-one").unwrap_or_default() {
            let words = doc.query_all_in(one, ".fades").unwrap_or_default();
            let cut = words.iter().any(|it| doc.scroll_size(*it).w > doc.box_size(*it).w + 0.5);
            let name = doc.text_content(one);
            if cut { doc.set_attr(one, "title", name) } else { doc.remove_attr(one, "title") }
        }
        let lit = c.at();
        if self.seen != Some(lit) {
            let first = self.seen.replace(lit).is_none();
            if let Some(row) = drawn(doc, ".models-all .row.on") {
                let block = if first { ScrollBlock::Center } else { ScrollBlock::Nearest };
                // First in what its provider offers, and that in the list.
                if let Some(its) = doc.closest(row, ".models-its") {
                    doc.scroll_into_view_within(row, its, block);
                }
                // One that was opened comes with the first of what it offers.
                let whole = matches!(lit, Some(InList::Provider(n)) if c.is_open(n) && c.find.is_empty());
                match doc.closest(row, ".models-part").filter(|_| whole) {
                    Some(part) => crate::unroll::keeps(doc, part),
                    None => doc.scroll_into_view_within(row, self.list, block),
                }
            }
        }
    }
}

/// The first line of the model that answers.
fn rows_first(all: &[(InList, Vec<InList>)], chosen: Option<usize>) -> Option<InList> {
    let mut rows = all.iter().flat_map(|(row, its)| std::iter::once(row).chain(its));
    rows.find(|it| chosen.is_some() && it.model() == chosen).copied()
}

/// What the chart, the index and the choice for new chats say to the lines of the list.
struct Beside<'a> {
    over: Option<usize>,
    /// By the place of the model. Nothing where nobody measured it at its effort.
    scores: Vec<Option<&'a Did>>,
    charts: bool,
    /// New chats begin with another one than this.
    for_new: Option<InList>,
}

/// One line of the list: a head, a provider, a model, or that there are more.
fn row_of(
    doc: &mut Document,
    at: NodeId,
    c: &Choosing,
    row: InList,
    on: bool,
    beside: &Beside,
    rests: &impl Fn(&str) -> Option<Rights>,
) -> NodeId {
    let model = |doc: &mut Document, at: NodeId, i: usize, title: &str, mark: Option<Icon>| {
        ui!(retain doc, at =>
            <div class="row model-row" class:on={on} class:runs={!c.all[i].runs.is_empty()} class:over={beside.over == Some(i)}
                on:pointerenter={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, true)}
                on:pointerleave={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, false)}>
                <button class="model-one" tabindex="-1" role="option" aria-selected={(c.chosen == Some(i)).to_string()}
<<<<<<< the-base
                    on:click={press(move |n| takes(n, i))}>if let Some(mark) = mark { <i:{mark} class="models-mark"/> }<span class="fades models-name">{title}</span>if !c.all[i].retires.is_empty() { <span class="fades models-retires">{&c.all[i].retires}</span> }</button>
                if beside.for_new == Some(row) { <button class="act bare models-new" tabindex="-1" on:click={press(|n| n.act(Desk::use_for_new))}>{words::FOR_NEW}</button> }
||||||| d0ad81d337
                    on:click={press(move |n| takes(n, i))}>if let Some(mark) = mark { <i:{mark} class="models-mark"/> }<span class="fades models-name">{title}</span>if !c.all[i].retires.is_empty() { <span class="fades models-retires">{&c.all[i].retires}</span> }</button>
=======
                    on:click={press(move |n| takes(n, i))}>if let Some(mark) = mark { <i:{mark} class="models-mark"/> }if c.all[i].runs.is_empty() { <span class="fades models-name">{title}</span> } else { <span class="models-two"><span class="fades models-name">{title}</span><span class="fades models-runs">{&c.all[i].runs}</span></span> }if !c.all[i].retires.is_empty() { <span class="fades models-retires">{&c.all[i].retires}</span> }</button>
>>>>>>> as-it-was
                if let Some(did) = beside.scores[i] {
                    <div class="model-result" title={format!("{}{}", c.title(i), did.says)}
                        on:click={press(move |n| takes(n, i))}>
                        if let Some(effort) = did.effort.and_then(|step| c.all[i].efforts.get(step)) {
                            <span>{words::effort(effort)}</span>
                        }
                        <span class="model-index digits">{if beside.charts { did.score.to_string() } else { format!("AA {}", did.score) }}</span>
                    </div>
                }
                <button class="model-star" tabindex="-1" class:on={c.starred(i)} aria-pressed={c.starred(i).to_string()}
                    aria-label={if c.starred(i) { "Take from the favourites" } else { "Make it a favourite" }}
                    on:click={press(move |n| n.act(|d| d.star_model(i)))}>
                    <svg viewBox="0 0 16 16" fill={if c.starred(i) { "currentColor" } else { "none" }} stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"><path d={STAR}/></svg>
                </button>
            </div>
        )
    };
    match row {
        InList::Head(group) => ui!(retain doc, at =>
            <p class="head models-of">if let Some(mark) = c.agent_of(group).filter(|_| !c.folds()).and_then(marks::maker) { <i:{mark}/> }<span class="fades">{c.gateway(group).unwrap_or(c.head(group))}</span>if let Some(it) = c.agent_of(group).filter(|_| !c.folds()).and_then(rests) { <span class="models-rests">{words::cannot_hold(it)}</span> }</p>
        ),
        InList::Computer(at_) => {
            ui!(retain doc, at => <p class="head models-of models-computer"><i:{marks::computer(c.computer_made(at_))}/><span class="fades">{c.computer(at_)}</span></p>)
        }
        InList::Provider(n) => {
            let it = &c.providers[n];
            let (open, many) = (c.is_open(n) && it.usable, c.offers(n));
            let says = if !it.says.is_empty() {
                it.says.clone()
            } else if let Some(it) = rests(&it.agent) {
                words::cannot_hold(it).into()
            } else {
                String::new()
            };
            let does = it.does.clone();
            let (place, agent, thing) = (it.at, it.agent.clone(), c.thing);
            ui!(retain doc, at =>
                <div class="row models-provider" class:on={on} class:open={open}>
                    <button class="models-opens" tabindex="-1" aria-expanded={open.to_string()} on:click={press(move |n_| n_.act(|d| d.open_provider(n)))}>
                        <i:{marks::agent(&it.agent)} class="models-mark"/>
                        <b>{&it.label}</b>
                        <span class="fades models-whose">{if says.is_empty() { &it.whose } else { &says }}</span>
                        if it.usable { <span class="models-many digits">{many.to_string()}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span> }
                    </button>
                    if let Some((words, does)) = does { <button class="act bare models-does" on:click={press(move |n| {
                        n.shut();
                        match &does {
                            // This list has gone, so the next one hangs from where it did.
                            Does::Uses(_) => first::offers(n, &agent, Under::Node(format!("model-{thing}"))),
                            it => connected::act(n, Row::Agent(place), it),
                        }
                    })}>{words}</button> }
                </div>
            )
        }
        InList::Last(i) => model(doc, at, i, &c.title_alone(i), Some(marks::agent(&c.all[i].agent))),
        InList::Model(i) => model(doc, at, i, c.title(i), None),
        InList::More(group) => ui!(retain doc, at =>
            <button class="row models-more" class:open={c.is_unfolded(group)} aria-expanded={c.is_unfolded(group).to_string()}
                on:click={press(move |n| n.act(|d| d.unfold_models(group)))}>
                <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>{c.more(group)}
            </button>
        ),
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
