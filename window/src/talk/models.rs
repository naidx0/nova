//! Who answers: a sheet of glass over the word that says it. A search, every program with its models, and how hard it
//! thinks. Where there is room a chart stands beside them. What stands in the list, and where, the desk knows.

use nova_desk::connected::{Does, Row};
use nova_desk::{Choosing, Desk, Did, InList, Move, Provider, Show, words};
use nova_model::{Rights, ThingId};
use stencil_ui::css::Property;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::{chart, glide, slider};
use crate::areas::Area;
use crate::control::connected;
use crate::first;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, drawn_in, hand, press, taken, typing};
use crate::reach;
use crate::start::Icon;
use crate::unroll::rolls;

pub const NAME: &str = "Models";
/// As in the sheet of styles: the names alone, and with the chart.
const WIDE: f32 = 560.0;
const BOTH: f32 = 704.0;
/// Leave room for the effort and index without taking it from the model name.
const INDEX: f32 = 796.0;
/// In a window that is less high there is no room for a chart.
pub const TALL: f32 = 640.0;
/// As high as the line of a provider and of a model.
const LINE: f32 = 32.0;
const EACH: f32 = 26.0;
/// Five points in a field of 16.
const STAR: &str = "M8 2.2 9.8 5.9 13.8 6.5 10.9 9.3 11.6 13.3 8 11.4 4.4 13.3 5.1 9.3 2.2 6.5 6.2 5.9Z";

pub fn open(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.choose_model(thing));
    // There is one sheet at a time, and Nova's talk is one: there the list stands in it.
    if reach::chooses(nova, thing) {
        return;
    }
    let (charts, wide) = room(nova);
    let under = Under::Above { place: format!("paper-{thing}"), pressed: format!("model-{thing}"), wide };
    nova.sheet(under, NAME, move |_, at, _| Box::new(Models { charts, short: false, ..Models::new(at) }));
}

/// The same list over the settings, from the line with this id: what new sessions begin with.
pub fn open_for_new(nova: &mut Nova, id: &str) {
    open_for_new_in(nova, id, id);
}

/// The same, and it ends where this line ends.
pub fn open_for_new_in(nova: &mut Nova, line: &str, id: &str) {
    nova.act(Desk::choose_model_for_new);
    nova.my::<From>().0 = id.into();
    let (charts, wide) = room(nova);
    let under = Under::Above { place: line.into(), pressed: id.into(), wide };
    nova.sheet_over(under, NAME, move |_, at, _| Box::new(Models { charts, short: false, ..Models::new(at) }));
}

/// Whether the chart stands beside the names, and how wide both are.
fn room(nova: &mut Nova) -> (bool, f32) {
    nova.my::<chart::Over>().0 = None;
    let charts = nova.roomy && nova.tall && nova.desk.has_chart();
    let wide = match (charts, nova.desk.uses_index()) {
        (false, _) => WIDE,
        (true, true) => INDEX,
        (true, false) => BOTH,
    };
    (charts, wide)
}

/// The same for the message that is being changed at the box.
pub fn open_waiting(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.choose_model_of(thing, true));
    nova.my::<chart::Over>().0 = None;
    let under = Under::Above { place: format!("paper-{thing}"), pressed: format!("waits-model-{thing}"), wide: WIDE };
    nova.sheet(under, NAME, move |_, at, _| Box::new(Models::new(at)));
}

/// So much of what a provider offers is under its line.
struct Covers(f32);

/// The line that opened the list for new sessions: in the settings, or in a talk where an agent changed it.
#[derive(Default)]
struct From(String);

/// The talk whose message waits for a press in the list.
#[derive(Default)]
struct Asks(Option<ThingId>);

/// Before each picture. When the first agent does not answer, the list comes by itself, and goes once somebody has the
/// message. Whoever closes it before that finds it in the box.
pub fn turn(nova: &mut Nova) {
    // The person chooses for new sessions just now.
    if nova.is_open_over(NAME) {
        return;
    }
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
    /// All lines of the picture before.
    rows: Vec<InList>,
    /// The keys went on, and the list goes there.
    goes: Option<Goes>,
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
            rows: vec![],
            goes: None,
            high: (0.0, 0.0),
            room: None,
            dots_in: NodeId::default(),
        }
    }
}

impl Models {
    /// While one types, what goes from the list does not move the field. What stands there now is measured before that. Else the
    /// list ends with its last line.
    fn stays_as_high(&mut self, doc: &mut Document, nova: &Nova) {
        if nova.desk.choosing().is_none_or(|c| c.find.is_empty()) {
            if self.high.1 > 0.0 {
                self.high.1 = 0.0;
                doc.set_style(self.list, "");
            }
            return;
        }
        if self.seen.is_none() || self.charts || self.high.0 != tall(doc, nova) || !self.is_whole(doc, nova.larger()) {
            return;
        }
        // "Add or manage agents" goes, too, while one types: its line and the 2 over it, without the 4 that the effort then has more.
        let add = drawn(doc, ".models-adds").map_or(0.0, |it| doc.box_size(it).h / nova.larger() - 2.0);
        let high = doc.box_size(self.list).h / nova.larger() + add;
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

/// How high the window is by the size in which everything is drawn.
fn tall(doc: &Document, nova: &Nova) -> f32 {
    doc.viewport.h / nova.larger()
}

/// In a low window an opened provider has room for its four and the line to the others.
fn is_low(doc: &Document, nova: &Nova) -> bool {
    tall(doc, nova) <= 760.0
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
        let rests = |agent: &str| nova.desk.rests(c.thing, agent);
        // What a provider offers stands in its line and comes and goes with it.
        let mut all: Vec<(InList, Vec<InList>)> = vec![];
        for row in rows {
            match all.last_mut() {
                Some((InList::Provider(_), its))
                    if matches!(row, InList::Model(_) | InList::More(_) | InList::Head(_)) =>
                {
                    its.push(row);
                }
                Some((InList::Add, its)) => its.push(row),
                _ => {
                    all.push((row, vec![]));
                    behind(c, &mut all);
                }
            }
        }
        // "Add or manage agents" does not scroll with them: it stands under the list as soon as that opens.
        let add = all.pop_if(|it| it.0 == InList::Add);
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
        let beside = Beside { over, scores, charts: self.charts, for_new, alike: c.alike() };
        let one =
            |doc: &mut Document, at_: NodeId, row: InList| row_of(doc, at_, c, row, at == Some(row), &beside, &rests);
        // What came over a line of more unrolls there.
        let more = |doc: &mut Document, at: NodeId, its: &[InList]| {
            rolls(doc, at, !its.is_empty(), |doc, at| {
                ui!(retain doc, at =>
                    <div>for row in its.iter(), key = *row { <div>{|doc: &mut Document, at| one(doc, at, *row)}</div> }</div>
                )
            })
        };
        let low = is_low(doc, nova);
        ui!(retain doc, self.at =>
            <div class="models" class:lines={lines || c.waits_for_list} class:waiting={c.waits_for_list} class:both={self.charts} class:ranked={index} class:short={self.short} class:low={low} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <div class="models-names">
                if let Some(asks) = &c.asks { <p class="models-asks" role="status">{asks}</p> }
                <label class="types models-find"><i:search/>
                    <input ref={&mut self.field} class="models-field" placeholder={words::FIND_MODEL} aria-label={words::FIND_MODEL}
                        on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| n.act(|d| d.find_model(&text)))}/>
                </label>
                <div ref={&mut self.list} class="models-all scrolls" role="listbox" aria-label="Models"
                    // Who opens a provider goes on typing.
                    on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}>
                    if all.iter().all(|it| matches!(it.0, InList::Head(_) | InList::Unlisted)) && add.is_none() {
                        <p class="models-none" role="status">{if let Some(lacks) = &c.lacks {
                            lacks.clone()
                        } else if c.waits_for_list || c.find.is_empty() && nova.here().is_some_and(|it| nova.desk.looks_for_agents(it)) {
                            words::LOOKS_FOR_AGENTS.to_owned()
                        } else if c.find.is_empty() {
                            "Sign in to an agent first".to_owned()
                        } else {
                            words::no_model(&c.find)
                        }}</p>
                    }
                    for (row, its) in all.iter(), key = *row {
                        <div class="models-part" class:open={matches!(row, InList::Provider(_)) && !its.is_empty()}>
                            if matches!(row, InList::More(_)) { {|doc: &mut Document, at| more(doc, at, its)} }
                            {|doc: &mut Document, at| one(doc, at, *row)}
                            if matches!(row, InList::Provider(_)) {
                                {|doc: &mut Document, at| rolls(doc, at, !its.is_empty(), |doc, at| ui!(retain doc, at =>
                                    <div class="models-its">
                                        for (row, its) in parts(c, its), key = row {
                                            <div>
                                                if matches!(row, InList::More(_)) { {|doc: &mut Document, at| more(doc, at, &its)} }
                                                {|doc: &mut Document, at| one(doc, at, row)}
                                            </div>
                                        }
                                    </div>
                                ))}
                            }
                        </div>
                    }
                </div>
                if let Some((row, its)) = &add {
                    <div class="models-adds">
                        {|doc: &mut Document, at| one(doc, at, *row)}
                        {|doc: &mut Document, at| rolls(doc, at, !its.is_empty(), |doc, at| ui!(retain doc, at =>
                            <div class="models-others scrolls" class:alone={all.is_empty()} on:pointerdown={|_: &mut Document, ev: &mut Event| ev.prevent()}>
                                for row in its.iter(), key = *row { <div>{|doc: &mut Document, at| one(doc, at, *row)}</div> }
                            </div>
                        ))}
                    </div>
                }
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
        let tall = tall(doc, nova);
        if self.high.0 != tall {
            self.high = (tall, 0.0);
            doc.set_style(self.list, "");
            if let Some(all) = doc.closest(self.list, ".models") {
                let low = is_low(doc, nova);
                doc.toggle_class(all, "low", low);
            }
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
        let (lit, rows) = (c.at(), c.rows());
        let same = std::mem::replace(&mut self.rows, rows) == self.rows;
        if self.seen.is_some_and(|seen| seen != lit) && same {
            // Only the keys went on.
            self.seen = Some(lit);
            doc.remove_class(self.list, "to-top");
            crate::unroll::lets_go(doc);
            let place = if drawn(doc, ".models-others .row.on").is_some() { ".models-others" } else { ".models-all" };
            self.goes = Goes::to(self.goes.take(), doc, place);
        } else if self.seen != Some(lit) {
            self.goes = None;
            doc.remove_class(self.list, "to-top");
            let first = self.seen.replace(lit).is_none();
            if let Some(row) = drawn(doc, ".models-others .row.on") {
                if let Some(place) = doc.closest(row, ".models-others") {
                    doc.scroll_into_view_within(row, place, ScrollBlock::Nearest);
                }
            } else if let Some(row) = drawn(doc, ".models-all .row.on") {
                let block = if first { ScrollBlock::Center } else { ScrollBlock::Nearest };
                // One that was opened comes with what it offers, and is on top when that is more than there is room for.
                let opened = lit.filter(|it| matches!(it, InList::Provider(n) if c.is_open(*n) && c.find.is_empty()));
                if matches!(lit, Some(InList::More(_))) {
                    // What was over it goes, and it stays in sight.
                    crate::unroll::keeps(doc, row);
                } else {
                    crate::unroll::lets_go(doc);
                }
                match doc.closest(row, ".models-part").zip(opened) {
                    Some((part, line)) => {
                        let room = doc.box_size(self.list).h / nova.larger();
                        let its = c.rows().into_iter().skip_while(|it| *it != line).skip(1);
                        let its = its.take_while(|it| !matches!(it, InList::Provider(_) | InList::Add)).count();
                        let fits = LINE + its as f32 * EACH < room - 2.0 * LINE;
                        // Its line is what stays on top, so there it needs no room for one over it.
                        doc.toggle_class(self.list, "to-top", !fits);
                        crate::unroll::keeps_at(
                            doc,
                            part,
                            if fits { ScrollBlock::Nearest } else { ScrollBlock::Start },
                        );
                    }
                    None => doc.scroll_into_view_within(row, self.list, block),
                }
            }
        }
        self.goes = self.goes.take().and_then(|it| it.on(doc));
        // Where more comes under the last line it fades out there.
        let (list, last) = (doc.rect(self.list).raw(), doc.children(self.list).last().copied());
        let more = last.map(|it| doc.rect(it).raw()).is_some_and(|it| it.y + it.h > list.y + list.h + 1.0);
        if doc.has_class(self.list, "models-longer") != more {
            doc.toggle_class(self.list, "models-longer", more);
        }
        // The line of a provider stays on top while one is among its models. It lies on the glass itself, so they fade out
        // before they come under it.
        for part in doc.query_all_in(self.list, ".models-part.open").unwrap_or_default() {
            let its = doc.query_all_in(part, ".models-its").unwrap_or_default();
            let (Some(line), Some(its)) = (doc.children(part).first().copied(), its.first().copied()) else { continue };
            let (line, top) = (doc.rect(line).raw(), doc.rect(its).raw().y);
            let under = ((line.y + line.h - top) / nova.larger()).max(0.0).round();
            if doc.state::<Covers>(its).map_or(0.0, |it| it.0) != under {
                doc.set_state(its, Covers(under));
                doc.toggle_class(its, "covered", under > 0.0);
                doc.style(its).var("--covered", &format!("{under}px"));
            }
        }
    }
}

/// On the way to the line that has the keys: where it goes to, how fast it is, where it stood last and when.
struct Goes {
    list: NodeId,
    to: f32,
    speed: f64,
    stood: f32,
    last: Option<f64>,
}

impl Goes {
    /// The line that has the keys comes in sight in this place. At once the whole list jumped with each line, so it glides
    /// there. While it is on the way the next line counts from where it goes to, and it keeps its speed.
    fn to(was: Option<Self>, doc: &mut Document, place: &str) -> Option<Self> {
        let list = drawn(doc, place)?;
        // The last line of all lies under this place, so what is on its way there goes on to the end.
        let Some(row) = drawn_in(doc, list, ".row.on") else { return was.filter(|it| it.list == list) };
        // The line of the open provider holds on top. Where it belongs its part begins.
        let part = doc.closest(row, ".models-part").filter(|_| doc.has_class(row, "models-provider"));
        let (it, room, at) = (doc.rect(part.unwrap_or(row)).raw(), doc.rect(list).raw(), doc.node(list).scroll.y);
        let zoom = doc.current_zoom(list);
        let (y, h, high) = ((it.y - room.y) / zoom + at, doc.box_size(row).h / zoom, room.h / zoom);
        let style = &doc.node(list).style().computed;
        let [over, under] = [Property::ScrollPaddingTop, Property::ScrollPaddingBottom].map(|it| style.px(it, high));
        let was = was.filter(|it| it.list == list);
        let from = was.as_ref().map_or(at, |it| it.to);
        let to = from.min(y - over).max(y + h + under - high).clamp(0.0, doc.max_scroll(list).y);
        let (speed, last) = was.map_or((0.0, None), |it| (it.speed, it.last));
        // The other way it sets out anew.
        let speed = if (to - at) * (from - at) > 0.0 { speed } else { 0.0 };
        Some(Self { list, to, speed, stood: at, last })
    }

    /// With each picture. Nothing: it is there, or a hand scrolls the list.
    fn on(mut self, doc: &mut Document) -> Option<Self> {
        if !doc.is_attached(self.list) || (doc.node(self.list).scroll.y - self.stood).abs() > 0.5 {
            return None;
        }
        // One that stood still sets out with a small step, and one that is late catches up.
        let since = self.last.replace(doc.now).map_or(0.008, |last| ((doc.now - last) / 1000.0).clamp(0.0, 0.1));
        let way = self.to - self.stood;
        let left = if crate::pace::at_once(doc) { 0.0 } else { glide(way.abs(), &mut self.speed, since) };
        let there = left <= 0.5;
        self.stood = if there { self.to } else { self.to - left.copysign(way) };
        doc.set_scroll(self.list, 0.0, self.stood);
        self.stood = doc.node(self.list).scroll.y;
        (!there).then(|| {
            doc.wake_at(doc.now);
            self
        })
    }
}

/// The last of them is the line of more: what came over it goes to it.
fn behind(c: &Choosing, all: &mut Vec<(InList, Vec<InList>)>) {
    if let Some((InList::More(group), _)) = all.last()
        && c.is_unfolded(*group)
    {
        let from = (all.len() - 1).saturating_sub(c.rest(*group).len());
        let line = all.len() - 1;
        let its = all.drain(from..line).map(|it| it.0).collect();
        all[from].1 = its;
    }
}

/// The first line of the model that answers.
fn rows_first(all: &[(InList, Vec<InList>)], chosen: Option<usize>) -> Option<InList> {
    let mut rows = all.iter().flat_map(|(row, its)| std::iter::once(row).chain(its));
    rows.find(|it| chosen.is_some() && it.model() == chosen).copied()
}

/// Each of these lines, with what came over it.
fn parts(c: &Choosing, rows: &[InList]) -> Vec<(InList, Vec<InList>)> {
    let mut all = vec![];
    for row in rows {
        all.push((*row, vec![]));
        behind(c, &mut all);
    }
    all
}

/// What the chart, the index and the choice for new chats say to the lines of the list.
struct Beside<'a> {
    over: Option<usize>,
    /// By the place of the model. Nothing where nobody measured it at its effort.
    scores: Vec<Option<&'a Did>>,
    charts: bool,
    /// New chats begin with another one than this.
    for_new: Option<InList>,
    /// Those that say their gateway themselves.
    alike: Vec<usize>,
}

/// What was measured of it, on its line.
fn result(
    doc: &mut Document,
    at: NodeId,
    c: &Choosing,
    i: usize,
    did: &Did,
    charts: bool,
    goes: impl Fn(&mut Nova) + Copy + 'static,
) -> NodeId {
    ui!(retain doc, at =>
        <div class="model-result" title={format!("{}{}", c.title(i), did.says)} on:click={press(goes)}>
            <span class="model-index digits">{if charts { did.score.to_string() } else { format!("AA {}", did.score) }}</span>
        </div>
    )
}

fn star(doc: &mut Document, at: NodeId, c: &Choosing, i: usize) -> NodeId {
    ui!(retain doc, at =>
        <button class="model-star" tabindex="-1" class:on={c.starred(i)} aria-pressed={c.starred(i).to_string()}
            aria-label={if c.starred(i) { "Remove from favorites" } else { "Add to favorites" }}
            on:click={press(move |n| n.act(|d| d.star_model(i)))}>
            <svg viewBox="0 0 16 16" fill={if c.starred(i) { "currentColor" } else { "none" }} stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"><path d={STAR}/></svg>
        </button>
    )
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
        let last = matches!(row, InList::Last(_));
        // One used last comes back with the effort that it had, which the slider says.
        let goes = move |n: &mut Nova| if last { takes_last(n, i) } else { takes(n, i) };
        ui!(retain doc, at =>
            <div class="row model-row" class:on={on} class:over={beside.over == Some(i)}
                on:pointerenter={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, true)}
                on:pointerleave={move |doc: &mut Document, _: &mut Event| chart::over(doc, i, false)}>
                <button class="model-one" tabindex="-1" role="option" aria-selected={(c.chosen == Some(i)).to_string()}
                    on:click={press(goes)}>if let Some(mark) = mark { <i:{mark} class="models-mark"/> }<span class="fades models-name">{title}</span>if !c.note(i).is_empty() { <span class="fades models-retires">{c.note(i)}</span> }</button>
                if beside.for_new == Some(row) { <button class="act bare models-new" tabindex="-1" on:click={press(|n| n.act(Desk::use_for_new))}>{words::FOR_NEW}</button> }
                if let Some(did) = beside.scores[i] { {|doc: &mut Document, at| result(doc, at, c, i, did, beside.charts, goes)} }
                {|doc: &mut Document, at| star(doc, at, c, i)}
            </div>
        )
    };
    match row {
        InList::Head(group) => ui!(retain doc, at =>
            <p class="head models-of">if let Some(mark) = c.agent_of(group).filter(|_| !c.folds()).and_then(marks::maker) { <i:{mark}/> }<span class="fades">{c.gateway(group).unwrap_or(c.head(group))}</span>if let Some(it) = c.agent_of(group).filter(|_| !c.folds()).and_then(rests) { <span class="models-rests">{words::cannot_hold(it)}</span> }</p>
        ),
        InList::Provider(n) => {
            let it = &c.providers[n];
            let (open, many) = (c.is_open(n), c.offers(n));
            let says = if !it.says.is_empty() {
                it.says.clone()
            } else if let Some(it) = rests(&it.agent) {
                words::cannot_hold(it).into()
            } else {
                String::new()
            };
            // One without a model has nothing to open, only its press.
            let (thing, none) = (c.thing, (many == 0).then(|| it.clone()));
            let opens = move |nova: &mut Nova| match &none {
                Some(it) => goes_on(nova, thing, it),
                None => nova.act(|d| d.open_provider(n)),
            };
            ui!(retain doc, at =>
                <div class="row models-provider" class:on={on} class:open={open}>
                    <button class="models-opens" tabindex="-1" aria-expanded={(many > 0).then(|| open.to_string())} on:click={press(opens)}>
                        <i:{marks::agent(&it.agent)} class="models-mark"/>
                        <b>{&it.label}</b>
                        <span class="fades models-whose">{if says.is_empty() { &it.whose } else { &says }}</span>
                    </button>
                    {|doc: &mut Document, at| does(doc, at, c.thing, it)}
                    // Behind the press for more plans, so that all numbers and arrows stand in their columns. It opens as well.
                    if many > 0 { <button class="models-ends" tabindex="-1" aria-hidden="true" on:click={press(move |n_| n_.act(|d| d.open_provider(n)))}>
                        <span class="models-many digits">{many.to_string()}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
                    </button> }
                </div>
            )
        }
        // It cannot be pressed: the box says what to do about it.
        InList::Unlisted => {
            let empty = Default::default();
            let it = c.unlisted.as_ref().unwrap_or(&empty);
            ui!(retain doc, at =>
                <div class="row models-unlisted" class:on={on || c.at().is_none()} role="option" aria-selected="true">
                    <i:{marks::agent(&it.agent)} class="models-mark"/><span class="fades models-name">{&it.name}</span>
                    if !it.says.is_empty() { <span class="fades models-retires">{&it.says}</span> }
                </div>
            )
        }
        InList::Add => ui!(retain doc, at =>
            <button class="row models-add" class:on={on} tabindex="-1" aria-expanded={c.providers.is_empty().then(|| c.adds.to_string())} on:click={press(manages)}><i:plus/><span class="fades">{connected::ALL_AGENTS}</span></button>
        ),
        InList::Other(n) => {
            let it = &c.others[n];
            ui!(retain doc, at =>
                <div class="row models-other" class:on={on}>
                    <i:{marks::agent(&it.agent)} class="models-mark"/><b>{&it.label}</b><span class="fades models-whose">{&it.says}</span>
                    {|doc: &mut Document, at| does(doc, at, c.thing, it)}
                </div>
            )
        }
        InList::Last(i) => model(doc, at, i, &c.title_alone(i), Some(marks::agent(&c.all[i].agent))),
        InList::Model(i) => {
            model(doc, at, i, if beside.alike.contains(&i) { &c.all[i].name } else { c.title(i) }, None)
        }
        InList::More(group) => ui!(retain doc, at =>
            <button class="row models-more" class:on={on} class:open={c.is_unfolded(group)} tabindex="-1" aria-expanded={c.is_unfolded(group).to_string()}
                on:click={press(move |n| n.act(|d| d.unfold_models(group)))}>
                <span class="arrow"><i:{Icon::ChevronDown12} class="small"/></span><span class="models-more-says">{c.more(group)}</span>
            </button>
        ),
    }
}

/// What stands on the line of an agent: the one thing to do about it.
fn does(doc: &mut Document, at: NodeId, thing: ThingId, it: &Provider) -> NodeId {
    let all = [&it.also, &it.does].into_iter().flatten().cloned().collect::<Vec<_>>();
    ui!(retain doc, at =>
        <div class="models-press">
            for (says, does) in all.into_iter(), key = says {
                <button class="act bare models-does" tabindex="-1" on:click={press({
                    let agent = it.agent.clone();
                    let at = it.at;
                    move |n| acts(n, thing, (at, &agent), &does)
                })}>{says}</button>
            }
        </div>
    )
}

/// To the page for agents. Whoever has none yet gets them right here.
fn manages(nova: &mut Nova) {
    if nova.desk.choosing().is_none_or(|c| c.providers.is_empty()) {
        return nova.act(Desk::open_others);
    }
    shuts(nova);
    connected::all_agents(nova);
}

/// The press on it.
fn goes_on(nova: &mut Nova, thing: ThingId, it: &Provider) {
    if let Some((_, does)) = &it.does {
        acts(nova, thing, (it.at, &it.agent), does);
    }
}

fn acts(nova: &mut Nova, thing: ThingId, (at, agent): (usize, &str), does: &Does) {
    let for_new = thing == ThingId::default();
    shuts(nova);
    match does {
        // This list has gone, so the next one hangs from where it did.
        Does::Uses(_) => {
            let from = if for_new { nova.see::<From>().0.clone() } else { format!("model-{thing}") };
            first::offers(nova, agent, Under::Node(from))
        }
        does => connected::act(nova, Row::Agent(at), does),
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
    // Held, it stops at the first line and at the last one.
    let held = ev.repeat;
    taken(ev);
    hand(doc, move |n| {
        if held && n.desk.choosing().is_some_and(|c| c.ends(does)) {
            return;
        }
        let other = |c: &Choosing| match c.at()? {
            InList::Other(i) => Some((c.thing, c.others[i].clone())),
            // It has nothing to open.
            InList::Provider(i) if c.offers(i) == 0 => Some((c.thing, c.providers[i].clone())),
            _ => None,
        };
        if let Some((thing, it)) = n.desk.choosing().and_then(other).filter(|_| does == Move::Enter) {
            return goes_on(n, thing, &it);
        }
        if does == Move::Enter && n.desk.choosing().is_some_and(|c| c.at() == Some(InList::Add)) {
            return manages(n);
        }
        n.act(|d| d.move_model(does));
        goes(n);
    });
}

/// Nothing is chosen here any more, so the sheet goes, too.
fn goes(nova: &mut Nova) {
    if nova.desk.choosing().is_none() && !reach::chose(nova) {
        shuts(nova);
    }
}

/// Over the settings it goes alone.
fn shuts(nova: &mut Nova) {
    if nova.is_open_over(NAME) { nova.shut_over() } else { nova.shut() }
}

fn takes_last(nova: &mut Nova, i: usize) {
    nova.act(|d| d.take_last(i));
    goes(nova);
}

pub(super) fn takes(nova: &mut Nova, i: usize) {
    nova.act(|d| d.take_model(i));
    goes(nova);
}
