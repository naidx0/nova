//! Nova within reach. Its face stands over the list, and a press opens its own place: the whole talk, and beside it what it
//! does by itself (`control::itself`). By key its talk comes as glass over the list, whatever is in front, or stands in a pane
//! beside it. What is open goes with the words, so that one can say "this one".

use nova_desk::{Command, Over, Show, Sign, View, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, Key, NodeId, Sheet, Tag, sheet, ui};

use crate::areas::Area;
use crate::control::Control;
use crate::float::Under;
use crate::grip::grip;
use crate::left::unsent;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, opens, press, soon, taken};
use crate::start::Icon;
use crate::talk::{Models, Talk};
use crate::{clock, marks, over, pages, signs};

#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("reach.css");

/// The name of the glass.
pub const NAME: &str = "Nova";
const NOT_YET: &str = "Nova is available when its computer responds.";
/// What one could begin with. The words go into the box and nothing is sent.
const FIRST: [&str; 3] = ["What is everyone working on?", EVERY_DAY, "Search the web for me."];
/// Only where something can run by itself.
const EVERY_DAY: &str = "Tell me what's new every morning at 8.";

#[derive(Default)]
pub struct Mine {
    /// The person took this one off, so it does not go along while it is in front.
    off: Option<ThingId>,
    /// The desk knows that the glass is open.
    open: bool,
    /// Who answers is being chosen, in the glass.
    chooses: bool,
    /// Pressed before its computer had answered: it comes as soon as that has.
    soon: Option<fn(&mut Nova)>,
}

fn not_yet(nova: &mut Nova, then: fn(&mut Nova)) {
    nova.my::<Mine>().soon = Some(then);
    nova.tell(NOT_YET);
}

/// Its key or its face: the talk comes, and with the same again it goes.
pub fn come(nova: &mut Nova) {
    let Some(id) = nova.desk.nova() else { return not_yet(nova, come) };
    if nova.is_open(NAME) {
        // The settings can have come over it: then it is there again.
        if nova.desk.over() == Over::Nothing {
            return nova.shut();
        }
        nova.act(|d| d.run(Command::Escape));
        return nova.focus_box();
    }
    let view = View::Thing(id);
    if let Some((pane, alone)) = nova.desk.tab().and_then(|t| Some((t.pane_of(view)?, t.parent() == view))) {
        // It stands there already.
        let has = nova.here() == Some(id) && !alone;
        nova.act(|d| if has { d.close_pane(pane) } else { d.go(view) });
        return nova.focus_box();
    }
    nova.sheet(Under::Face("nova"), NAME, |_, at, _| Box::new(Reach::new(at)));
    nova.focus_box();
}

/// Its own place: the whole talk, and beside it what it does by itself.
pub fn page(nova: &mut Nova) {
    if nova.desk.nova().is_none() {
        return not_yet(nova, page);
    }
    nova.shut();
    nova.act_then_type(|d| d.run(Command::Nova));
}

/// So much room what it does takes beside the talk: at least, at first and at most. And so wide is a window that has it.
const PANEL: [f32; 3] = [272.0, 312.0, 472.0];
const ROOM: f32 = 1000.0;
/// What stands there, for whoever hears it.
pub const DOES: &str = "Nova's activity and results";

/// How much room what it does by itself takes beside its talk now.
pub fn panel(nova: &Nova) -> f32 {
    if nova.wide < ROOM || nova.large() || !nova.desk.at_nova() {
        0.0
    } else {
        nova.desk.panel().map_or(PANEL[1], f32::from)
    }
}

/// It is in sight, there or over the talk.
pub fn sees_does(nova: &Nova) -> bool {
    panel(nova) > 0.0 || nova.is_open(DOES)
}

/// It comes there, or over the talk in a window without that room, and goes again with the same press.
pub fn does(nova: &mut Nova) {
    if nova.wide < ROOM {
        return nova.sheet(Under::Below("itself".into()), DOES, |_, at, _| Box::new(Control::beside_nova(at, true)));
    }
    nova.act(|d| d.make_panel(if d.panel() == Some(0) { None } else { Some(0) }));
    nova.changed(Show::Tabs);
}

/// Its own place with that in sight.
pub fn shows_does(nova: &mut Nova) {
    nova.act(|d| d.show_library(false));
    page(nova);
    if panel(nova) == 0.0 && nova.desk.at_nova() {
        does(nova);
    }
}

/// In the head of its talk: a press shows what it does and what it made.
pub fn does_button(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let open = sees_does(nova);
    ui!(retain doc, at =>
        <button id="itself" class="act bare" class:on={open} aria-expanded={open.to_string()} title={DOES} on:click={press(does)}>
            "Details"
        </button>
    )
}

/// Between the two.
pub fn between(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let now = (panel(nova), -nova.larger());
    grip(
        doc,
        at,
        ("divider", "Width of Nova's activity", false, 16.0),
        move |_, _| now,
        |doc, _, wide| {
            soon(doc, move |n| {
                n.act(|d| d.make_panel(wide.map(|it| it.clamp(PANEL[0], PANEL[2]) as u16)));
                n.changed(Show::Tabs);
            });
        },
    )
}

/// Over all sessions, and it never scrolls away: Nova as somebody in a list of chats. What it does by itself never stands here.
pub fn tile(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let it = nova.desk.nova().and_then(|id| nova.desk.entry(id));
    let sign = it.as_ref().map_or(Sign::None, |it| it.sign);
    // What it does this second or asks says more than how much it is at, and that more than what it said last.
    let last = it.as_ref().map(|it| it.line.clone()).filter(|it| !it.is_empty());
    let says = match sign {
        Sign::NeedsYou => last,
        // So does that its own message waits for its plan.
        Sign::Works(_) | Sign::Limit if nova.desk.run_that_asks().is_none() => last,
        _ => at_work(nova).or(last),
    };
    // Before the first word there is no time to say.
    let time = it.as_ref().filter(|_| says.is_some());
    let says = says.unwrap_or_else(|| "Type a task".into());
    let gone = who_is_gone(nova).filter(|_| !matches!(sign, Sign::NeedsYou | Sign::Works(_)));
    let lies = nova.desk.nova().and_then(|id| unsent::of(nova, id));
    let node = ui!(retain doc, at =>
        <button id="nova-tile" class="nova-tile" class:on={nova.desk.at_nova()} class:unread={sign == Sign::New} on:click={press(page)}>
            <span class="nova-face">
                {|doc: &mut Document, at| signs::nova(doc, at, nova, if nova.slim() { 28 } else { 36 })}
                if sign == Sign::New { <i class="nova-new"><i:done/></i> }
            </span>
            <span class="nova-words">
                <span class="nova-first"><b>"Nova"</b>
                    if let Some(it) = time { <span class="nova-time digits">
                        if sign == Sign::Limit && it.until.is_some() { {|doc: &mut Document, at| pages::End::of(it).draw(doc, at)} }
                        else if let Some(since) = it.since { {|doc: &mut Document, at| clock::short(doc, at, since)} } else { {|doc: &mut Document, at| clock::brief(doc, at, it.touched)} }
                    </span> }
                </span>
                <span class="nova-second">
                    <span class="nova-says fades">if let Some(who) = &gone { {|doc: &mut Document, at| signs::gone(doc, at, who, true)} } else { {&says} }</span>
                    if let Some(it) = &lies { {|doc: &mut Document, at| unsent::draw(doc, at, it)} }
                </span>
            </span>
        </button>
    );
    let not_sent = lies.as_ref().map_or("", |it| &it.says);
    let before = marks::listed(&["Nova", words::sign(sign), if gone.is_some() { "" } else { &says }, not_sent]);
    signs::hears_gone(doc, node, before, gone.as_ref());
    node
}

/// It comes and does not go again when it is there.
pub fn show(nova: &mut Nova) {
    let has = nova.is_open(NAME) || nova.here().is_some() && nova.here() == nova.desk.nova();
    if !has {
        come(nova);
    }
}

fn beside(nova: &mut Nova) {
    nova.shut();
    nova.act_then_type(nova_desk::Desk::nova_beside);
}

/// Before each picture: the glass can close in many ways, and the desk has to know.
pub fn turn(nova: &mut Nova) {
    if nova.see::<Mine>().soon.is_some()
        && nova.desk.nova().is_some()
        && let Some(then) = nova.my::<Mine>().soon.take()
    {
        if nova.note() == Some(NOT_YET) {
            nova.untell();
        }
        then(nova);
    }
    let open = nova.is_open(NAME);
    if nova.see::<Mine>().open != open {
        let mine = nova.my::<Mine>();
        mine.open = open;
        if std::mem::take(&mut mine.chooses) {
            nova.act(nova_desk::Desk::close_models);
        }
        nova.act(|d| d.reach(open));
    }
}

/// The list of models stands over Nova's box from now on, or goes again. False: this talk is not the one on the glass.
pub fn chooses(nova: &mut Nova, thing: ThingId) -> bool {
    if !(nova.small || nova.is_open(NAME)) || nova.desk.nova() != Some(thing) {
        return false;
    }
    if !chose(nova) {
        nova.my::<Mine>().chooses = true;
    }
    true
}

pub fn choosing(nova: &Nova) -> bool {
    nova.see::<Mine>().chooses
}

/// It goes, and the keyboard is back in the box. False when it was not there.
pub fn chose(nova: &mut Nova) -> bool {
    if !nova.see::<Mine>().chooses {
        return false;
    }
    nova.my::<Mine>().chooses = false;
    nova.act_then_type(nova_desk::Desk::close_models);
    true
}

/// What is in front beside Nova itself, when it is something that has a name.
fn in_front(nova: &Nova) -> Option<(ThingId, &str)> {
    let mut all = nova.desk.tab().into_iter().flat_map(|t| [t.front(), t.parent()]);
    let id = all.find_map(|view| view.thing().filter(|it| nova.desk.nova() != Some(*it)))?;
    Some((id, &nova.desk.thing(id)?.name))
}

fn goes_along(nova: &Nova) -> Option<(ThingId, &str)> {
    in_front(nova).filter(|(id, _)| nova.see::<Mine>().off != Some(*id))
}

/// In Nova's box: what goes along with the words. A press takes it off, or puts it there again.
pub fn along(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    if nova.small {
        return over::along(doc, at, nova);
    }
    let open = in_front(nova).filter(|_| nova.desk.nova() == Some(thing));
    let on = goes_along(nova).is_some();
    ui!(retain doc, at =>
        <div class="along-place">
            if let Some((id, name)) = open {
                <button class="act bare along" class:off={!on} aria-pressed={on.to_string()}
                    title={if on { "Nova can see this. Click to exclude it" } else { "Nova can't see this" }} aria-label={format!("With {name}")}
                    on:click={press(move |n| {
                        let mine = n.my::<Mine>();
                        mine.off = if mine.off == Some(id) { None } else { Some(id) };
                        n.focus_box();
                    })}>
                    <i:{marks::of(nova, Some(id))}/><span class="fades">{name}</span>
                </button>
            }
        </div>
    )
}

/// Before it is sent. For everybody but Nova nothing happens.
pub fn takes_along(nova: &mut Nova, thing: ThingId) {
    let text = nova.desk.paper(thing).text.to_owned();
    if nova.desk.nova() != Some(thing) || text.trim().is_empty() {
        return;
    }
    if let Some(all) = goes_along(nova).map(|(id, name)| words::with_open(&text, name, id)) {
        nova.act(|d| d.typed(thing, &all));
    }
}

pub fn changed(news: &News) -> bool {
    news.own::<Mine>() || over::changed(news)
}

/// The computer that Nova itself is on, when that is another one and away.
fn who_is_gone(nova: &Nova) -> Option<nova_desk::Absent> {
    nova.desk.absent_from(nova.desk.nova()?).filter(|it| !it.engine)
}

/// What it is at, when that is anything.
pub fn at_work(nova: &Nova) -> Option<String> {
    let away = nova.desk.nova().filter(|id| nova.desk.entry(*id).is_some_and(|it| it.away));
    let errands = nova.desk.errands();
    let open = errands.iter().filter(|it| !it.state.over()).count();
    let waits = errands.iter().any(|it| nova.desk.errand_waits(it));
    Some(match open {
        _ if let Some(id) = away => signs::away(nova, id).into(),
        _ if let Some(run) = nova.desk.run_that_asks() => format!("{} is waiting for you", run.name),
        0 => return None,
        1 if waits => "1 item waiting for you".into(),
        1 => "1 task in progress".into(),
        n => format!("{n} tasks in progress"),
    })
}

/// Nothing was said in its talk yet, and that is known.
fn is_new(nova: &Nova) -> bool {
    nova.desk.nova().is_some_and(|it| nova.desk.rows(it) == 0 && nova.desk.around(it).loaded)
}

/// Its face, its name, and what it is at. The face is there once: before the first word a large one stands under this.
pub fn head(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let says = at_work(nova).unwrap_or_default();
    ui!(retain doc, at =>
        <h2 class="reach-name">
            if !is_new(nova) { {|doc: &mut Document, at| signs::nova(doc, at, nova, 24)} }
            <b>"Nova"</b><span class="fades">if let Some(who) = who_is_gone(nova) { {|doc: &mut Document, at| signs::gone(doc, at, &who, true)} } else { {says} }</span>
        </h2>
    )
}

/// On top of its talk when one comes back: what it did meanwhile, and a press goes to what came of it.
pub fn back(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let (all, more) = if nova.desk.nova() == Some(thing) { nova.desk.back() } else { Default::default() };
    ui!(retain doc, at =>
        <div class="back-place">
            if !all.is_empty() {
                <section class="glass back" aria-label="While you were away">
                    <h3 class="head"><span class="grows">"While you were away"</span><button class="icon" title="Close" aria-label="Close" on:click={press(|n| n.act(nova_desk::Desk::back_read))}><i:{Icon::X12} class="small"/></button></h3>
                    for (i, it) in all.iter().enumerate(), key = i {
                        <button class="row back-line" class:asks={it.waits} disabled={it.to.is_none()} title={it.came.clone()} on:click={{
                            let to = it.to;
                            opens(move |n| if let Some(to) = to { n.act_then_type(|d| d.go(to)) })
                        }}>
                            <span class="back-sign">if it.waits { <i class="needs"><i:{Icon::Asks}/></i> } else { <i:{Icon::Check12} class="small"/> }</span>
                            <span class="back-what fades">{&it.what}</span><span class="back-came fades">{&it.came}</span>
                        </button>
                    }
                    if more > 0 { <p class="back-more">{format!("{more} more in the session")}</p> }
                </section>
            }
        </div>
    )
}

/// Before anything was said.
pub fn first(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let empty = nova.desk.nova() == Some(thing) && is_new(nova);
    ui!(retain doc, at =>
        <div class="reach-place">
            if empty {
                <div class="reach-first">
                    // In its own place its face stands over the list already.
                    if nova.narrow || !nova.desk.at_nova() { {|doc: &mut Document, at| signs::nova(doc, at, nova, 64)} }
                    <p>"What should I do?"</p>
                    for says in FIRST.into_iter().filter(|it| *it != EVERY_DAY || nova.desk.works_alone()), key = says {
                        <button class="act bare large" on:click={press(move |n| {
                            if n.desk.paper(thing).text.trim().is_empty() { n.act(|d| d.typed(thing, says)); }
                            n.focus_box();
                        })}>{says}</button>
                    }
                </div>
            }
        </div>
    )
}

/// As it comes.
const WIDE: f32 = 398.0;

/// Its right edge. The sheet says how far it goes in a small window.
fn edge(doc: &mut Document, at: NodeId, larger: f32) -> NodeId {
    let now = move |doc: &mut Document, grip| {
        (doc.closest(grip, ".reach-in").map_or(WIDE, |it| doc.rect(it).raw().w / larger), larger)
    };
    grip(doc, at, ("reach-grip", "Width of Nova", false, 24.0), now, |doc, _, wide| {
        let wide = wide.filter(|it| *it > WIDE).map(|it| it.round() as u16);
        soon(doc, move |n| {
            n.act(|d| d.make_nova(wide));
            n.my::<Mine>();
        });
    })
}

pub struct Reach {
    at: NodeId,
    talk: Option<(ThingId, NodeId, Talk)>,
    models: Option<Models>,
}

impl Reach {
    pub fn new(at: NodeId) -> Self {
        Self { at, talk: None, models: None }
    }
}

impl Area for Reach {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let (mut place, mut models) = (NodeId::default(), NodeId::default());
        let id = nova.desk.nova();
        let chooses = nova.see::<Mine>().chooses;
        let words = if over::is_open(nova) { "Hide messages" } else { "Show messages" };
        ui!(retain doc, self.at =>
            <div class="reach-in" style:--wide={f32::from(nova.desk.nova_wide().unwrap_or(0))}
                // A press beside the list puts it away, and the glass stays. The one on the name of the model does so itself.
                on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                    if chooses && doc.closest(ev.target, ".reach-models, .model").is_none() {
                        hand(doc, |n| _ = chose(n));
                    }
                }}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    if chooses && ev.key == Some(Key::Escape) {
                        taken(ev);
                        hand(doc, |n| _ = chose(n));
                    }
                }}><div class="reach-bar">
                {|doc: &mut Document, at| head(doc, at, nova)}
                if nova.small {
                    <button id="over-words" class="icon" title={words} aria-label={words} aria-expanded={over::is_open(nova).to_string()}
                        on:click={press(over::turn_over)}><i:chevron-down/></button>
                    <button id="over-into" class="icon" title="Move into Nova's window" aria-label="Move into Nova's window" on:click={press(over::into)}><i:layout/></button>
                    <button id="over-close" class="icon" title="Close" aria-label="Close" on:click={press(over::shut)}><i:{Icon::X}/></button>
                } else {
                    if over::is_there() { <button id="reach-over" class="icon" title="Keep on top of other apps" aria-label="Keep on top of other apps" on:click={press(over::out)}><i:monitor/></button> }
                    <button id="reach-beside" class="icon" title="Show side by side" aria-label="Show side by side" on:click={press(beside)}><i:split/></button>
                    <button id="reach-close" class="icon" title="Close" aria-label="Close" on:click={press(Nova::shut)}><i:{Icon::X}/></button>
                }
            </div>
            <div ref={&mut place} class="reach-place-of talk-on-glass"></div>
            if chooses { <div ref={&mut models} class="glass opens-over reach-models" role="dialog" aria-label="Models"></div> }
            if !nova.small { <div>{|doc: &mut Document, at| edge(doc, at, nova.larger())}</div> }</div>
        );
        // Another computer's can have become the one that answers.
        if self.talk.as_ref().map(|it| it.0) != id {
            if let Some((_, old, _)) = self.talk.take() {
                doc.remove(old);
            }
            if let Some(id) = id {
                let inside = doc.create(Tag::Div);
                doc.add_class(inside, "reach-inside");
                doc.append(place, inside);
                let mut talk = Talk::new(doc, inside, id, nova);
                talk.draw(doc, nova, &News::first());
                self.talk = Some((id, inside, talk));
            }
        }
        if let Some((_, _, talk)) = &mut self.talk {
            talk.draw(doc, nova, news);
        }
        match &mut self.models {
            Some(it) if chooses => it.draw(doc, nova, news),
            _ if chooses => self.models.insert(Models::new(models)).draw(doc, nova, &News::first()),
            it => *it = None,
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some((_, _, talk)) = &mut self.talk {
            talk.fit(doc, nova);
        }
        if let Some(it) = &mut self.models {
            it.fit(doc, nova);
        }
    }
}

/// In sight, on the glass or in a pane.
pub fn is_here(nova: &Nova) -> bool {
    let view = nova.desk.nova().map(View::Thing);
    nova.is_open(NAME) || view.is_some_and(|it| nova.desk.tab().is_some_and(|t| t.pane_of(it).is_some()))
}
