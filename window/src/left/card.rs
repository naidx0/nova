//! Beside the session that the pointer rests on: all that its line leaves out.

use nova_desk::{Sign, words};
use nova_model::ThingId;
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, NodeId, ui};

use super::edge::{self, Edge};
use super::{Mine, OVER, unsent};
use crate::clock;
use crate::marks;
use crate::moving;
use crate::nova::Nova;
use crate::press::soon;
use crate::signs;
use crate::start::Icon;
use crate::talk::crew;

/// The pointer lies still for so many seconds before it comes: one that goes through the list brings none.
const AFTER: f64 = 0.3;
/// So long after it went from one session it comes at the next at once: the person looks through them.
const NEXT: f64 = 0.4;
/// It stays so far away from the line at the bottom, and from the edge of the window.
const FREE: f32 = 8.0;
/// So far beside the list it stands.
const GAP: f32 = 4.0;
/// As wide as there is room, up to this. With less than the other it does not come: nobody could read it.
const WIDE: f32 = 280.0;
/// With lines for those who help, so that a name and a model have room beside each other.
const HELPED: f32 = 320.0;
const LEAST: f32 = 180.0;
/// So many of those who help have a line. With more it is one less, and how many more there are.
const LINES: usize = 5;
/// Among the facts at its foot the agent stands here, also without a word.
const MAKER: usize = 2;

/// The session that the pointer is on and the id of its line, when its card is due, and whether it is there. On none:
/// since when.
#[derive(Default)]
pub struct Rests {
    on: Option<(ThingId, String)>,
    due: f64,
    said: bool,
    /// The keyboard brought it, so it goes with that.
    keyed: bool,
    /// The person opened this one or put its card away. It has none until they are at another one: a row that is drawn anew is as
    /// if the pointer had just come.
    hushed: Option<ThingId>,
}

/// The pointer moves over this one.
pub fn over(nova: &mut Nova, id: ThingId, line: String) {
    let it = nova.see::<Rests>();
    if !it.keyed && it.on.as_ref().is_some_and(|(on, _)| *on == id) {
        return moved(nova);
    }
    // It would lie under what is held.
    if moving::is_held(nova) {
        return away(nova);
    }
    let clock = nova.clock;
    if nova.see::<Rests>().hushed == Some(id) {
        return;
    }
    let it = nova.my::<Rests>();
    it.hushed = None;
    it.said = it.said && (it.on.is_some() || clock - it.due < NEXT);
    (it.on, it.due, it.keyed) = (Some((id, line)), clock + AFTER, false);
}

/// The keyboard is at this session, on its line or on what one can do with it. Who goes through them by key means each.
pub fn by_key(nova: &mut Nova, id: ThingId, line: String) {
    let it = nova.see::<Rests>();
    if it.hushed != Some(id) && it.on.as_ref().is_none_or(|(on, _)| *on != id) {
        *nova.my::<Rests>() = Rests { on: Some((id, line)), due: 0.0, said: true, keyed: true, hushed: None };
    }
}

/// The keyboard leaves it, maybe only for the next one.
pub fn leaves(nova: &mut Nova) {
    if nova.see::<Rests>().keyed {
        let it = nova.my::<Rests>();
        (it.on, it.said, it.keyed) = (None, false, false);
    }
}

/// The person has seen it: opened, or put away by key.
pub fn hush(nova: &mut Nova) {
    let it = nova.see::<Rests>();
    let hushed = it.on.as_ref().map(|(id, _)| *id).or(it.hushed);
    *nova.my::<Rests>() = Rests { hushed, ..Rests::default() };
}

/// It moves on the same one. That draws nothing.
fn moved(nova: &mut Nova) {
    let due = nova.clock + AFTER;
    if nova.see::<Rests>().on.is_some() && !nova.see::<Rests>().said {
        nova.quiet::<Rests>().due = due;
    }
}

pub fn out(nova: &mut Nova, id: ThingId) {
    // The pointer may be on the next one already.
    if nova.see::<Rests>().on.as_ref().is_some_and(|(on, _)| *on == id) {
        let clock = nova.clock;
        let it = nova.my::<Rests>();
        (it.on, it.due) = (None, clock);
    }
}

/// Something was pressed: it goes, and comes with the next session.
pub fn away(nova: &mut Nova) {
    *nova.my::<Rests>() = Rests::default();
}

/// Brings it when it is due, but not beside a menu.
pub fn beat(doc: &mut Document, nova: &Nova) -> Option<f64> {
    let it = nova.see::<Rests>();
    if it.on.is_none() {
        return None;
    }
    // The list went from under the pointer, or the window got narrow.
    if place(nova).is_none() {
        soon(doc, away);
        return None;
    }
    if it.said {
        return None;
    }
    if nova.clock + 0.001 < it.due {
        return Some(it.due);
    }
    // The list itself can be such a sheet.
    let line = it.on.as_ref().and_then(|(_, line)| doc.get_element_by_id(line));
    let lies = doc.top_layer().is_some_and(|top| !line.is_some_and(|line| doc.ancestors(line).any(|it| it == top)));
    soon(doc, move |n| if lies { away(n) } else { n.my::<Rests>().said = true });
    None
}

/// It is one of the sheet beside the slim list, which has what is settled: also a terminal that was only closed.
fn in_sheet(nova: &Nova) -> bool {
    let on = nova.see::<Rests>().on.as_ref().map(|(id, _)| *id);
    nova.slim() && nova.is_open(words::SETTLED) && on.is_some_and(|id| nova.desk.put_by().contains(&id))
}

/// Where it stands beside the list, and how wide it is. None: there is no room for it, or no list.
fn place(nova: &Nova) -> Option<(f32, f32)> {
    let lies_over = nova.is_open(OVER) || edge::is_out(nova, Edge::List);
    let list = match lies_over {
        true => nova.see::<Mine>().ends.unwrap_or(FREE + nova.list_wide()),
        false if in_sheet(nova) => nova.left_wide() + GAP + nova.list_wide(),
        false => nova.left_wide(),
    };
    let left = list + GAP;
    let helped = nova.see::<Rests>().on.as_ref().is_some_and(|(id, _)| !nova.desk.crew(*id).is_empty());
    let wide = (nova.wide - left - FREE).min(if helped { HELPED } else { WIDE });
    // Of a list that went from under the pointer nothing says so.
    let is_there = lies_over || !nova.narrow;
    (is_there && wide >= LEAST).then_some((left, wide))
}

/// The session it is about, and the id of its line.
fn now(nova: &Nova) -> Option<&(ThingId, String)> {
    let it = nova.see::<Rests>();
    it.on.as_ref().filter(|_| it.said && place(nova).is_some() && nova.see::<Mine>().naming.is_none())
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) {
    let entry = now(nova).and_then(|(id, _)| nova.desk.entry(*id));
    let (left, wide) = place(nova).unwrap_or_default();
    let comes = entry.is_some();
    ui!(retain doc, at =>
        <div class="abouts" aria-hidden="true" style={format!("left: {left}px; width: {wide}px")}>
            if let Some(it) = entry {
                <div id="about" class="glass deep about">
                    {|doc: &mut Document, at| {
                        let waits = nova.desk.waits_for(it.id);
                        let gone = it.absent.as_ref().filter(|it| !it.engine);
                        let sign = marks::stands(nova, it.id, it.sign);
                        let thing = nova.desk.thing(it.id);
                        let settled = thing.is_some_and(|it| it.settled);
                        let word = match (it.stands(sign), settled) {
                            (_, true) => words::SETTLED,
                            // The dot says that it rests, and the time since when.
                            ("", _) if matches!(sign, Sign::Seen | Sign::None) => "",
                            ("", _) => words::sign(sign),
                            (says, _) => says,
                        };
                        let (light, picture) = marks::looks(sign);
                        let crew = if settled { vec![] } else { nova.desk.crew(it.id) };
                        // When it does nothing itself its line only counts who helps, and each of them has one here.
                        let counts = !crew.is_empty() && it.line.starts_with(&words::at_work(nova.desk.helpers(it.id) as usize));
                        // What it waits for and until when says the word already.
                        let does = if settled || counts || matches!(sign, Sign::Waits | Sign::Limit) { "" } else { waits.map_or(&*it.line, |it| it.text) };
                        let does = if does == word || gone.is_some_and(|it| it.word() == does) { "" } else { does };
                        let wants = waits.map_or("", |it| it.wants);
                        let then = if settled { thing.map(|it| it.put_away()) } else { it.seen };
                        // Until one knows the model the sign of its agent stands there alone.
                        let (agent, model) = nova.desk.agent_and_model(it.id).unwrap_or_default();
                        let model = model.map_or(String::new(), |model| {
                            let effort = nova.desk.pick_words(it.id).1;
                            marks::listed(&[&model, &effort, nova.desk.account_of(it.id).unwrap_or_default()])
                        });
                        let shown = if crew.len() > LINES { LINES - 1 } else { crew.len() };
                        let more = crew.len() - shown;
                        let wrote = nova.desk.wrote(it.id).map_or(String::new(), |(files, added, removed)| {
                            format!("{} in {}", words::lines(added, removed).replace('-', "\u{2212}"), words::many(files, "file", "files"))
                        });
                        let asked = thing.and_then(|it| it.asked.clone());
                        let maker = marks::agent(&agent);
                        let unsent = unsent::of(nova, it.id);
                        // Its sign says what a fact is, so none has a word for that. A computer that is away has its own line.
                        let on = if gone.is_some() { "" } else { it.on };
                        let unsent = unsent.as_ref().map_or((Icon::Pencil, ""), |it| (it.sign, &*it.says));
                        let facts = [(Icon::Folder, it.reads), (marks::computer(it.made), on), (maker, &*model), (Icon::Diff, &*wrote), unsent];
                        ui!(retain doc, at =>
                            <div class="about-in">
                                <p class="about-name">{it.name}</p>
                                if let Some(asked) = asked { <p class="about-asked">{asked}</p> }
                                <p class={format!("about-stands {light}")}>
                                    if let Some(it) = picture.filter(|_| !settled) { <span class="about-mark">{|doc: &mut Document, at| marks::picture(doc, at, it)}</span> }
                                    else if !settled { <span class="about-mark"><i:rests class="idle"/></span> }
                                    if !word.is_empty() { <span class="about-word">{word}</span> }
                                    if sign != Sign::Limit { <span class="about-time digits">{|doc: &mut Document, at| match it.since {
                                        Some(since) => clock::short(doc, at, since),
                                        None => clock::ago(doc, at, then.unwrap_or(it.touched)),
                                    }}</span> }
                                </p>
                                if !does.is_empty() { <p class={match sign { Sign::NeedsYou => "about-asks", Sign::Stopped => "about-does broke", _ => "about-does" }}>{does}</p> }
                                if !wants.is_empty() && wants != does { <p class="about-does about-wants">{wants}</p> }
                                if !crew.is_empty() { <div class="about-crew">
                                    for (id, fares) in crew.iter().copied().take(shown), key = id {
                                        <p>
                                            {|doc: &mut Document, at| signs::named(doc, at, nova.desk.provider(id), super::helper(fares, gone), &crew::named_of(nova, id))}
                                            {|doc: &mut Document, at| helps(doc, at, nova, id, &it.nick)}
                                        </p>
                                    }
                                    if more > 0 { <p class="about-more">{format!("{more} more")}</p> }
                                </div> }
                                <div class="about-facts">
                                    for (at, (sign, says)) in facts.into_iter().enumerate().filter(|(n, it)| !it.1.is_empty() || *n == MAKER && !agent.is_empty()), key = at {
                                        <p><span class="about-sign"><i:{sign}/></span><span class="about-says">{says}</span></p>
                                    }
                                    if let Some(it) = gone { <p class="about-gone"><span class="about-sign">{|doc: &mut Document, at| signs::asleep(doc, at, it.made, it.silent)}</span><span class="about-says">{|doc: &mut Document, at| { let it = it.clone(); clock::tells(doc, at, it.seen, move |ms| it.tells(ms)) }}</span></p> }
                                </div>
                            </div>
                        )
                    }}
                </div>
            }
        </div>
    );
    // Over the sheet that the list is in a narrow window, or that has what is settled.
    if comes
        && (nova.is_open(OVER) || in_sheet(nova))
        && let Some(card) = doc.get_element_by_id("about")
    {
        doc.show_top_layer(card, LayerTier::Tooltip, InputTrap::None);
    }
}

/// Who helps, behind their sign: the name, with which model, on which computer when that is another one, and since when.
fn helps(doc: &mut Document, at: NodeId, nova: &Nova, id: ThingId, home: &str) -> NodeId {
    let (agent, model) = nova.desk.agent_and_model(id).unwrap_or_default();
    let on = nova.desk.where_it_ran(id).map(|it| it.nick).filter(|it| !it.is_empty() && it != home);
    let it = nova.desk.helper(id);
    ui!(retain doc, at => <span class="about-helps">
        <span class="about-who fades">{nova.desk.thing(id).map_or("", |it| &*it.name)}</span>
        <span class="about-with">
            if !agent.is_empty() { <i:{marks::agent(&agent)} style={marks::colour(&agent)}/> }
            if let Some(model) = model { <span class="about-model">{model}</span> }
            if let Some(on) = on { <span class="about-on">{on}</span> }
        </span>
        if let Some(it) = it { <span class="about-since digits">{|doc: &mut Document, at| match it.took {
            Some(took) => clock::brief(doc, at, it.since + took),
            None => crew::time(doc, at, &it),
        }}</span> }
    </span>)
}

/// Beside which row the card stood, how high that one was, and how high the card.
#[derive(Default, PartialEq)]
pub struct Stood(Option<(NodeId, f32)>, f32);

/// As high as its session, unless there is no room for it down there. Its words change with each step and take one line or two.
/// So it goes up once to have room, and does not come down again while it stands beside the same row.
pub fn fit(doc: &mut Document, nova: &Nova, was: &mut Stood) {
    let on = now(nova);
    let line = on.and_then(|(_, line)| doc.get_element_by_id(line));
    // Its row went, and of a row that is taken out nobody hears that the pointer or the keyboard left it.
    if on.is_some() && line.is_none() {
        soon(doc, away);
    }
    let (Some(card), Some(line)) = (doc.get_element_by_id("about"), line) else { return *was = Stood::default() };
    let part = nova.larger();
    let foot = doc.get_element_by_id("foot").map_or(doc.viewport.h, |foot| doc.rect(foot).raw().y);
    let most = foot / part - FREE - doc.rect(card).raw().h / part;
    let row = doc.rect(line).raw().y / part;
    let top = row.min(most).max(FREE);
    let top = if was.0 == Some((line, row)) { top.min(was.1) } else { top };
    if *was != Stood(Some((line, row)), top) {
        *was = Stood(Some((line, row)), top);
        doc.set_style(card, format!("top: {top}px"));
    }
}
