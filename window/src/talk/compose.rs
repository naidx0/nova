//! The box: one calm surface with the words and below them what goes with them. Above it only words float.

use nova_desk::went::{Lies, about_of};
use nova_desk::{Computer, Leads, Round, Sign, View, words};
use nova_model::{Along, Answer, AskId, How, Letter, ThingId, begins_large, rooms::May, routines, tools::ROUTINE};
use stencil_kit::MenuItem;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, ExitTransition, Key, NodeId, PointerButton, ui};
use stencil_window::system::OpenDialog;

use super::aside;
use super::ask::{self, Asked};
use super::crew::{self, Crew};
use super::{given, goal, going::Going, helps, left, names, prints, sees, swap, voice, waits};
use crate::control::beside;
use crate::float::Under;
use crate::keys::here;
use crate::left::change::guest;
use crate::nova::{Nova, box_id};
use crate::panes::OVER;
use crate::plans::near;
use crate::press::{drawn, drawn_in, focus, hand, in_a_tab, in_box, item, open, opens, press, soon};
use crate::signs;
use crate::signs::boxed::Of;
use crate::start::Icon;
use crate::{
    clock, control, float, foot, fresh, gives, helpers, marks, over, pages, plans, plugs, reach, rooms, shown, windows,
};

/// The question that stands in the box, and that own words answer now. The keyboard reads it.
struct Answers {
    stands: Option<AskId>,
    own: Option<ask::Give>,
}

/// What others draw at the box: on its upper edge and behind the caret. A question has a place of its own in it.
pub struct Places {
    pub question: NodeId,
    pub edge: NodeId,
    pub field: NodeId,
    pub quiet: NodeId,
}

/// Something of the Inbox in the box. It says what it is and what is missing of it, and leads to it.
fn letter(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, i: usize, it: &Letter) -> NodeId {
    let (state, comes) = (gives::state(nova, it), nova.desk.lies(it) == Lies::Comes);
    let of = about_of(&it.about);
    let heard = [Some(it.says.clone()), state.clone()].into_iter().flatten().collect::<Vec<_>>().join(", ");
    ui!(retain doc, at => <span class="chip-letter" class:chip-comes={comes}>
        <button class="act chip" title={it.says.clone()} aria-label={format!("Open {heard}")} on:click={opens(move |n| if let Some(of) = of { control::reads(n, of) }).or_there(move |n| of.is_some_and(|of| control::table::goes_to(n, of)))}>
            <span>{|doc: &mut Document, at| gives::sign(doc, at, nova, &it.feed, &it.about)}</span><span class="fades">{&it.says}</span>if let Some(state) = &state { <span class="chip-says">{state}</span> }
        </button>
        <button class="icon chip-away" title="Remove" aria-label={format!("Remove {}", it.says)} on:click={press(move |n| { takes_away(n, thing, i); n.focus_box(); })}><i:{Icon::X12} class="small"/></button>
    </span>)
}

pub fn draw(doc: &mut Document, dock: NodeId, nova: &Nova, thing: ThingId, asked: &Asked) -> Places {
    let paper = nova.desk.paper(thing);
    let own_words = asked.own_words(doc);
    let answers = own_words.as_ref().map(|it| it.0);
    let answers_to = asked.says(doc, nova, thing);
    let hint = own_words.as_ref().map_or(paper.hint, |it| &*it.1);
    let new = nova.desk.thing(thing).is_none();
    let over = rooms::shut(nova, thing);
    // It goes on at another computer, and the line over the box leads there.
    let left = nova.desk.is_left(thing);
    // What was typed when it went can still be marked and copied. Nobody takes it.
    let readable = left && !nova.desk.hides_box(thing);
    let reads = over || left || nova.desk.room(thing).is_some_and(|room| room.may() == May::Read);
    let hint = if over { rooms::ENDED } else { hint };
    // In somebody else's room their files and their plan are theirs, and only words go there.
    let page = pages::begins(nova, thing);
    let own = !guest(nova, thing) && !page;
    let with_all = rooms::of(nova, thing).is_some();
    let button = nova.desk.button(thing);
    let next = helps::next(doc, doc.get_element_by_id(&box_id(thing)), nova, thing).filter(|_| !asked.open() && !reads);
    let along = if asked.open() { vec![] } else { along(nova, thing) };
    let kept = plugs::kept(nova, thing, &along).filter(|_| own && !asked.open());
    let plate = said_routine(paper.files);
    let (works, recalled) = (paper.works, nova.desk.recalled(thing).map(str::to_owned));
    let hint = if plate { "What to do, and when" } else { hint };
    let hint =
        if own_words.is_none() && !reads && plans::stands(nova, thing).is_some() { words::CHANGE_PLAN } else { hint };
    let (hint, called) = if page { (pages::HINT, "Address") } else { (hint, "Message") };
    let hint = if voice::listens(nova, thing) {
        "Type a message"
    } else if next.is_some() {
        ""
    } else {
        hint
    };
    let label = next.as_ref().map_or_else(|| called.into(), |(_, says)| format!("{called}. Tab writes: {says}"));
    let (mut field, mut edge, mut quiet, mut names, mut grounds, mut place) = Default::default();
    // What Nova asks is said in its talk. What an agent asks comes out of the box, on a glass of its own.
    let said = nova.desk.nova() == Some(thing);
    let ready = (new && own && !asked.open()).then(|| nova.desk.ready(thing)).flatten();
    // It is known a moment after the first picture. Its line is there from the beginning, so the box moves for nothing.
    let says =
        ready.is_some() || new && own && !asked.open() && nova.desk.is_new() && nova.desk.looks_for_agents(thing);
    let first = crate::first::minute(nova, thing).filter(|_| !asked.open());
    // A session begins with who answers, and that is all there is to choose.
    let begins = nova.desk.pick_of(thing).filter(|_| new).map(|it| it.agent);
    // A helper within a program has a box of its own. In the place of the box stands what it does.
    let inside = nova.desk.thing(thing).is_some_and(|it| it.inside);
    if inside {
        return looks_on(doc, dock, nova, thing, asked);
    }
    let footer = !new && !said;
    // Not where a view was split, for there the open tabs stand over the box, and not while somebody writes.
    let sets_up = new
        && own
        && first.is_none()
        && !asked.open()
        && nova.desk.paper(thing).text.is_empty()
        && nova.desk.side_for(thing).is_none()
        && nova.desk.offered(thing).is_empty();
    let whole = new && !asked.open() && crate::control::whole::on_page(nova, thing);
    ui!(retain doc, dock =>
        <div class="dock-in" class:talk-footer={footer} class:no-agent={first.is_some()} class:writes-on={first.as_ref().is_some_and(|it| it.writes())}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| if !new && !said { float::asks(doc, ev, foot::chooses) }}>
        if first.is_none() && crate::files::kept::of(nova, thing).is_some() { {|doc: &mut Document, at| crate::files::kept::pill(doc, at, nova, thing)} }
        if let Some(it) = &first { if whole { <div class="minute-whole">{|doc: &mut Document, at| crate::control::whole::card(doc, at, nova, it.signs())}</div> }
            <div class="minute-ribbon">{|doc: &mut Document, at| crate::control::cards::ribbon(doc, at, nova)}</div>
            <div class="minute">{|doc: &mut Document, at| crate::first::draw(doc, at, nova, thing, it)}</div>
            <div class="minute-kinds">{|doc: &mut Document, at| fresh::kinds(doc, at, nova, thing)}</div> }
        if sets_up { {|doc: &mut Document, at| crate::control::cards::on_tab(doc, at, nova, thing)} }
        <div class="over-lines">
            {|doc: &mut Document, at| windows::lines(doc, at, nova, thing)}
            if !asked.open() {
                {|doc: &mut Document, at| crate::drafts::line(doc, at, nova, thing)}
                {|doc: &mut Document, at| plugs::line(doc, at, nova, thing)}
                {|doc: &mut Document, at| super::lacks::draw(doc, at, nova, thing)}
                {|doc: &mut Document, at| super::settled::draw(doc, at, nova, thing)}
                {|doc: &mut Document, at| super::relay::draw(doc, at, nova, thing)}
                {|doc: &mut Document, at| super::held::draw(doc, at, nova, thing)}
                {|doc: &mut Document, at| super::retired::draw(doc, at, nova, thing)}
                {|doc: &mut Document, at| crate::over::rights::line(doc, at, nova, thing)}
                {|doc: &mut Document, at| crate::first::wrong(doc, at, nova, thing)}
            }
        </div>
        {|doc: &mut Document, at| above(doc, at, nova, thing, asked)}
        if new && !page && !asked.open() && first.is_none() { <div>{|doc: &mut Document, at| fresh::half::draw(doc, at, nova, thing)}</div> }
        if says { <p class="now-ready" role="status"><span class:comes={ready.is_none()}>{ready.unwrap_or_default()}</span></p> }
        <div ref={&mut place} id={super::place_id(thing)} class:over-box={!said}>
            {|doc: &mut Document, at| asked.draw(doc, at, nova, thing)}
            {|doc: &mut Document, at| asked.card(doc, at)}
        </div>
        <div id={format!("paper-{thing}")} class="box glass" class:box-left={nova.desk.hides_box(thing)} class:box-asks={(asked.is_one() || asked.is_aside() || !asked.open() && plans::stands(nova, thing).is_some()) && !said} on:click={move |doc: &mut Document, _: &mut Event| {
            // Enter on a button in it is no press on the paper: a menu that closes gives the keyboard back to that button.
            let root = doc.root();
            if !doc.has_class(root, "by-key") { focus(doc, &box_id(thing)); }
        }}>
            <div ref={&mut edge} class="edge-place"></div>
            {|doc: &mut Document, at| windows::chips(doc, at, nova, thing)}
            if !paper.files.is_empty() || nova.desk.gives(thing).next().is_some() || !along.is_empty() || kept.is_some() {
                <div class="taken">
                    for (i, path) in paper.files.iter().enumerate(), key = path.clone() {
                        <span class="given" id={gives::lies(thing, path)}>
                            if let Some(it) = Letter::of(path) {
                                {|doc: &mut Document, at| letter(doc, at, nova, thing, i, &it)}
                            } else if path == ROUTINE {
                                <button class="act chip plate" title="Remove" aria-label="Remove routine" on:click={press(move |n| { takes_away(n, thing, i); n.focus_box(); })}>
                                    <i:{Icon::Time}/><span>"Routine"</span>if let Some((when, _)) = routines::read(paper.text) { <span class="plate-when">{words::due(&when)}</span> }<i:{Icon::X12} class="small"/></button>
                            } else if given::is_picture(path) {
                                {|doc: &mut Document, at| given::picture(doc, at, nova, thing, format!("given-{thing}-{path}"), path)}
                                <button class="icon given-away" title="Remove" aria-label={away(nova, path, with_all)} on:click={press(move |n| takes_away(n, thing, i))}><i:{Icon::X12} class="small"/></button>
                            } else {
                                <button class="act chip" title={given::title(nova, path)} aria-label={away(nova, path, with_all)}
                                    on:click={press(move |n| takes_away(n, thing, i))}><i:{if with_all { Icon::Users } else { given::of(nova, path) }}/><span class="fades">{nova.desk.is_called(path)}</span><i:{Icon::X12} class="small"/></button>
                            }
                        </span>
                    }
                    for (i, name) in nova.desk.gives(thing).enumerate(), key = i {
                        <span class="act chip given-goes" title="Sending to the other computer"><i:{Icon::FileText}/><span class="fades">{name}</span></span>
                    }
                    for it in along.iter().cloned(), key = (it.from.0, it.points) {
                        <button id={format!("{}-{thing}-{}", if it.points { "along" } else { "became" }, it.from)} class="act chip" title={it.tells.clone()} aria-label={format!("Remove {}", it.says)} on:click={{
                            let it = it.clone();
                            press(move |n| { plugs::leaves_out(n, thing, &it); n.focus_box(); })
                        }}><i:{given::sign(it.points)}/><span class="fades">{&it.says}</span><i:{Icon::X12} class="small"/></button>
                    }
                    if let Some(it) = kept {
                        <button id={format!("kept-{thing}")} class="act chip" title="The agent can only change this" aria-label={format!("Only {}, remove", it.says)} on:click={{
                            let it = it.clone();
                            press(move |n| { plugs::lifts(n, thing, &it); n.focus_box(); })
                        }}><i:{given::sign(true)}/><span class="fades">{&it.says}</span><i:{Icon::X12} class="small"/></button>
                    }
                </div>
            }
            <div ref={&mut names}></div>
            <div class="writes" retain="fragment">
            <div ref={&mut grounds} class="grounds"></div>
            <textarea ref={&mut field} id={box_id(thing)} class="field" rows="1" placeholder={if hint.is_empty() { String::new() } else { format!(" {hint}") }} aria-label={label} disabled={reads && !readable}
                on:input={move |doc: &mut Document, ev: &mut Event| {
                    helps::typed(doc, ev.current);
                    let text = doc.input_value(ev.current).to_owned();
                    let came = helps::came(doc, ev.current, &text);
                    let caret = doc.node(ev.current).input().caret();
                    // The desk has these words from now on. Else the kit takes the next empty box for the one before them.
                    doc.sync_input_value(ev.current, FieldIdentity::Stable, &text);
                    let open = shown::card::open_over(doc, thing);
                    hand(doc, move |n| {
                        if text.is_empty() { fresh::forget(n); }
                        let was = n.desk.paper(thing).text.to_owned();
                        helps::says(n, thing, &text, came, caret);
                        ask::began(n, thing, open, was.trim().is_empty());
                        ask::shows_lit(n, thing);
                        fresh::typed(n, thing, &was);
                    });
                    names::typed(doc, ev.current, thing);
                }}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    if names::key(doc, ev, thing) {
                        return ev.prevent();
                    }
                    let alone = !ev.mods.shift && !ev.mods.alt && !ev.mods.primary && !ev.mods.secondary;
                    if ev.key == Some(Key::Tab) && alone {
                        // A question over an empty field: its answers are next.
                        let stands = doc.state::<Answers>(ev.current).and_then(|it| it.stands);
                        let empty = doc.input_value(ev.current).is_empty();
                        if stands.filter(|_| empty).is_some_and(|id| ask::enter(doc, id)) || empty && (shown::card::enter(doc, ev.current) || focus(doc, &plans::start_id(thing)) || focus(doc, &aside::line_id(thing))) || helps::take(doc, ev.current, thing) {
                            ev.prevent();
                        } else if new && !page && !empty {
                            // Nothing is offered behind the caret, so it turns between the web and an agent.
                            ev.prevent();
                            hand(doc, move |n| fresh::turn(n, thing));
                        }
                    }
                    if ev.key == Some(Key::Escape) && alone && new && doc.input_value(ev.current).is_empty() && doc.top_layer().is_none() && fresh::to_top(doc, ev.current, thing) {
                        return ev.prevent();
                    }
                    if ev.key == Some(Key::Escape) && alone && page && doc.input_value(ev.current).is_empty() && doc.top_layer().is_none() {
                        ev.prevent();
                        hand(doc, move |n| pages::steps_back(n, thing));
                    }
                    let input = doc.node(ev.current).input();
                    if ev.key == Some(Key::Backspace) && alone && plate && input.caret() == 0 && input.anchor() == 0 {
                        ev.prevent();
                        hand(doc, |n| n.act(|d| d.plate(false)));
                    }
                    if ev.key == Some(Key::Backspace) && alone && helps::takes_back(doc, ev.current) {
                        ev.prevent();
                    }
                    // Out of an empty box it changes what nobody has read yet, the last one first. When all is read it brings what
                    // the person said before, and goes on through that while it stands there untouched.
                    if let Some(Key::Down | Key::Up) = ev.key && alone && !new {
                        let (down, text) = (ev.key == Some(Key::Down), doc.input_value(ev.current));
                        let end = if down { text.len() } else { 0 };
                        let stands = recalled.as_deref() == Some(text) && (!text.contains('\n') || doc.node(ev.current).input().caret() == end);
                        if stands || text.is_empty() && !down {
                            ev.prevent();
                            hand(doc, move |n| waits::from_box(n, thing, down));
                        }
                    }
                    if ev.key == Some(Key::Escape) && alone && !page {
                        crate::keys::escapes(doc, thing);
                    }
                    // In a new tab they go through what Enter could do, and out of an empty box to what is under it.
                    if let Some(Key::Down | Key::Up) = ev.key && alone && new {
                        pages::without(doc, ev.current);
                    }
                    if let Some(Key::Down | Key::Up) = ev.key && alone && new && helps::at_end(doc, ev.current) {
                        let (down, first) = (ev.key == Some(Key::Down), drawn(doc, ".pane.on .fresh .others .goes"));
                        let lit = drawn(doc, ".pane.on .fresh .goes.at");
                        if lit.is_none() {
                            if down && fresh::enters(doc, ev.current) {
                                ev.prevent();
                            }
                            // Over the box stand the tabs that can come into this half.
                            if !down && doc.input_value(ev.current).is_empty() && fresh::half::enters(doc, ev.current) {
                                ev.prevent();
                            }
                        } else if down
                            && drawn(doc, ".pane.on .fresh .ways > :last-child .goes.at").is_some()
                            && let Some(under) = drawn(doc, ".pane.on .fresh .ways ~ .lasts .goes")
                        {
                            // Past the last of them it goes on in the lists below.
                            ev.prevent();
                            doc.focus(under);
                        } else if down || first != lit {
                            // Up from the first of them is the caret's, in words of several lines.
                            ev.prevent();
                            hand(doc, move |n| fresh::step(n, thing, down));
                        }
                    }
                    if ev.key == Some(Key::Enter) && !ev.mods.shift && !ev.mods.alt {
                        ev.prevent();
                        let own = doc.state::<Answers>(ev.current).and_then(|it| it.own);
                        if works && ev.mods.primary {
                            hand(doc, move |n| send_as(n, thing, own, Some(How::Next)));
                        } else if new && ev.mods.primary {
                            hand(doc, move |n| if !fresh::goes_again(n, thing) { in_a_tab(n, Some(false), move |n| send_behind(n, thing)) });
                        } else {
                            open(doc, move |n| send(n, thing, own));
                        }
                    }
                }}></textarea>
                <div ref={&mut quiet}></div>
                if let Some((_, says)) = &next {
                    <div class="next" aria-hidden="true"><span class="fades">{says}</span><span class="tab-key">"Tab"</span></div>
                }
            </div>
            if !reads { <div class="with">
                if own { <button id={format!("plus-{thing}")} class="icon mid with-tool with-plus" title="Add" aria-label="Add" aria-haspopup="menu" on:click={press(move |n| plus(n, thing))}><i:plus/></button> }
                if new && !page {
                    {|doc: &mut Document, at| {
                        let name = super::projects::goes_into(nova, thing);
                        ui!(retain doc, at => <button id={format!("project-{thing}")} class="act bare word" aria-haspopup="dialog" title={name}
                            on:click={press(move |n| super::projects::choose(n, thing, format!("project-{thing}")))}><span class="fades">{name}</span></button>)
                    }}
                    if let Some((name, it)) = computer(nova, thing) {
                        {|doc: &mut Document, at| {
                            let gone = it.road.and_then(|road| nova.desk.absent_at(road)).filter(|it| !it.engine);
                            let button = ui!(retain doc, at =>
                                <button id={format!("computer-{thing}")} class="act bare word-computer" aria-haspopup="menu" title={it.name}
                                    on:click={press(move |n| super::projects::computers(n, thing))}>
                                    if let Some(it) = &gone { {|doc: &mut Document, at| signs::gone(doc, at, it, true)} }
                                    else { <i:{marks::computer(it.made)}/><span class="fades">{&name}</span> }
                                </button>
                            );
                            signs::hears_gone(doc, button, format!("Computer {name}"), gone.as_ref());
                            button
                        }}
                    }
                }
                {|doc: &mut Document, at| reach::along(doc, at, nova, thing)}
                // At the left, where it moves nothing as it comes.
                if let Some(says) = answers_to { <span class="agents-come is-answer fades" role="status">{says}</span> }
                <span class="with-grows"></span>
                if own && nova.desk.looks_for_agents(thing) {
                    <span class="agents-come fades" role="status">{words::LOOKS_FOR_AGENTS}</span>
                } else if let Some(says) = crate::first::waits_for(nova, thing) {
                    <span class="agents-come fades" role="status">{says}</span>
                } else if first.is_none() && own && says_who(nova, thing) {
                    {|doc: &mut Document, at| swap::before(doc, at, nova, thing)}
                    <button id={format!("model-{thing}")} class="act bare model" aria-haspopup="dialog" aria-label={format!("Model {} {}", paper.model, paper.effort)}
                        on:click={press(move |n| super::models::open(n, thing))}>
                        if let Some(it) = &begins { <i:{marks::agent(it)} class="model-sign"/> }
                        <span class="model-name">{&paper.model}</span>
                        if !paper.effort.is_empty() { <span class="effort fades">{&paper.effort}</span> }
                        if begins.is_some() { <i:{Icon::ChevronDown12} class="small model-opens"/> }
                    </button>
                    {|doc: &mut Document, at| swap::now(doc, at, nova, thing)}
                }
                if paper.later && button == Round::Send { <span class="agents-come reads-late fades" role="status">{words::READS_DONE}</span> }
                if voice::can() { {|doc: &mut Document, at| voice::button(doc, at, nova, thing)} }
                // While it works the round button stops it, also with words in the box. Those have a button of their own.
                if paper.works && button == Round::Send {
                    <button class="icon mid with-tool" title={words::SEND} aria-label={words::SEND} on:click={press(move |n| send(n, thing, answers))}><i:arrow-up/></button>
                }
                {|doc: &mut Document, at| round(doc, at, thing, if paper.works && button == Round::Send { Round::Stop } else { button }, answers, asked.card_is_next().unwrap_or(button == Round::Rests && shown::picks::open(nova, thing)) && button != Round::Send)}
            </div>}
        </div>
        if footer { {|doc: &mut Document, at| foot::under(doc, at, nova, thing)} }
        // Also while the agent comes: what one presses then goes as soon as it is there.
        if first.is_some() && paper.text.is_empty() && fresh::ideas::there(nova, thing) { <div>{|doc: &mut Document, at| fresh::ideas::draw(doc, at)}</div> }
        if new && !asked.open() && first.is_none() {
            if nova.desk.nobody(thing) && nova.desk.could(thing).is_none() && !page {
                <p class="nobody-there">"Sign in to an agent on that computer first"</p>
            }
            if whole { <div>{|doc: &mut Document, at| crate::control::whole::card(doc, at, nova, false)}</div> }
            <div id={format!("under-{thing}")}>{|doc: &mut Document, at| fresh::draw(doc, at, nova, thing)}</div>
        }
        </div>
    );
    doc.sync_input_value(field, FieldIdentity::Stable, paper.text);
    if let Some(talk) = doc.closest(dock, ".talk") {
        doc.toggle_class(talk, "box-has-words", !paper.text.trim().is_empty());
    }
    doc.set_state(field, Answers { stands: asked.id(), own: answers });
    helps::keep(doc, field, nova, thing, next);
    names::keep(doc, field, names, grounds);
    Places { question: place, edge, field, quiet }
}

pub fn said_routine(files: &[String]) -> bool {
    files.iter().any(|it| it == ROUTINE)
}

/// The computer that a new one would be on, with its word. With one of them there is nothing to say.
fn computer(nova: &Nova, thing: ThingId) -> Option<(String, Computer<'_>)> {
    let own = nova.desk.own_computers();
    let now = nova.desk.computer_for(thing).filter(|_| own.len() > 1)?;
    let at = own.iter().find(|it| it.1.road == now.road)?.0;
    Some((nova.desk.nick(at), now))
}

/// It sends, and from then on it stops. The line over the box says that somebody is at work, and the button what a press does. It
/// never moves. `below`: another button is the white one while the box is empty.
fn round(doc: &mut Document, at: NodeId, thing: ThingId, button: Round, own: Option<ask::Give>, below: bool) -> NodeId {
    let name = match button {
        Round::Rests | Round::Send => words::SEND,
        Round::Waits | Round::Stop => words::STOP,
        Round::Stopping => words::STOPPING,
    };
    ui!(retain doc, at =>
        <button class="send" class:stops={matches!(button, Round::Waits | Round::Stop)} class:send-ends={button == Round::Stopping} class:send-below={below}
            title={name} aria-label={name}
            on:click={press(move |n| match button {
                // The first of two quick presses sent it, and nobody means to stop that with the second.
                Round::Waits | Round::Stop if n.presses > 1 => {}
                Round::Waits | Round::Stop => n.act_then_type(|d| d.stop(thing)),
                Round::Send => send(n, thing, own),
                Round::Rests | Round::Stopping => {}
            })}>
            match button {
                Round::Waits | Round::Stop | Round::Stopping => <i:stop/>,
                Round::Rests | Round::Send => <i:arrow-up/>,
            }
        </button>
    )
}

/// The key that goes through what waits for the person.
const WAITING: nova_desk::Key = nova_desk::Key { ctrl: true, cmd: false, shift: true, alt: false, name: "a" };

const WAITS_FOR_YOU: &str = "1 waiting for you";

/// Where that key leads, said only over the box that one writes in. A new tab has those that wait under its box.
pub(super) fn leads(nova: &Nova, thing: ThingId) -> Option<Leads> {
    if asks_behind(nova, thing).is_some() {
        return Some(Leads::On(1));
    }
    (nova.desk.front() == View::Thing(thing)).then(|| nova.desk.key_leads()).flatten()
}

/// In a small window the page of a helper covers its session. That one, while it asks the person something.
fn asks_behind(nova: &Nova, helper: ThingId) -> Option<ThingId> {
    let of = nova.desk.thing(helper).filter(|it| it.inside)?.from?;
    let covers = nova.wide < OVER && nova.desk.tab().is_some_and(|it| it.pane_of(View::Helpers(of)).is_some());
    (covers && !nova.desk.questions(of).is_empty()).then_some(of)
}

/// The line over the box.
pub fn line_of(thing: ThingId) -> String {
    format!("talk-now-{thing}")
}

/// What leaves that line when the words of what runs now do not fit whole beside it, one after the other: the words of the plan,
/// whose strokes stay, and the keys beside who waits.
const GIVES: [&str; 2] = ["no-step", "no-keys"];

/// How much of that went, in which turn and in how much room. While both are the same nothing of it comes back: the next step
/// can have shorter words, and what comes and goes with each step is worse than what is not there.
struct Gave(Option<nova_model::Ms>, f32, usize);

/// The words of what runs now, in that line, and those of the step of the plan when somebody waits beside it. Who pulls an edge
/// asks for them in every picture.
struct Now(Option<NodeId>, Option<NodeId>);

/// Once it is laid out: the words of what runs now get the room of the line.
pub(super) fn fits(doc: &mut Document, nova: &Nova, thing: ThingId) {
    let Some(line) = doc.get_element_by_id(&line_of(thing)) else { return };
    let (began, room) = (nova.desk.began(thing), doc.rect(line).raw().w);
    let had = doc.state::<Gave>(line).filter(|it| it.0 == began && (it.1 - room).abs() < 0.5).map(|it| it.2);
    let mut gave = had.unwrap_or(0);
    let wears = |doc: &mut Document, gave: usize| {
        for (n, class) in GIVES.into_iter().enumerate() {
            if n < gave { doc.add_class(line, class) } else { doc.remove_class(line, class) }
        }
    };
    wears(doc, gave);
    let Some(&Now(Some(says), step)) = doc.state::<Now>(line) else { return };
    let cut = |doc: &mut Document, it: NodeId| doc.rect(it).raw().w < doc.scroll_size(it).w - 0.5;
    // Beside who waits half a word of the plan says nothing either.
    while gave < GIVES.len() && (cut(doc, says) || gave == 0 && step.is_some_and(|it| cut(doc, it))) {
        gave += 1;
        wears(doc, gave);
    }
    if had != Some(gave) {
        doc.set_state(line, Gave(began, room, gave));
    }
}

/// One line without a ground: what it does this moment, the step of the plan it is at, and at the right end a sign for who
/// helps, for pages and for commands that run on. Nothing to say: nothing there.
fn above(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, asked: &Asked) -> NodeId {
    // The Inbox, unless something else was opened in the same place meanwhile.
    let inbox = beside::is_over(nova, thing) && !nova.is_open_in_box(thing);
    let asks = asked.open() || plans::stands(nova, thing).is_some();
    if asks && !inbox {
        // What stands there says enough of its own, but not what a second Escape does.
        return ui!(retain doc, at =>
            <div class="box-above">
                if nova.desk.asks_stop(thing) {
                    <div class="talk-now"><div class="talk-does" role="status"><span class="fades">{words::STOPS_NEXT}</span></div></div>
                }
            </div>
        );
    }
    // Something wants the person here already, or a line says why nothing goes on: a computer that is away, a plan that is used
    // up, no room. That is enough.
    let stands = nova.desk.stands_at(thing).is_some()
        || nova.desk.no_plan_at(thing).is_some()
        || nova.desk.thing(thing).is_some_and(|it| it.waits);
    let card = asked.card_is_next().is_some();
    let wants = asks
        || card
        || asked.is_aside()
        || stands
        || nova.desk.waits_for(thing).is_some()
        || !nova.desk.said_waiting(thing).is_empty();
    // Nova says it in its talk.
    let now = nova.desk.at_work(thing).filter(|_| nova.desk.nova() != Some(thing));
    let plan = nova.desk.waits_for_plan(thing).filter(|_| now.is_some());
    let past = plan.and_then(|_| control::accounts::Past::of(nova, thing));
    let now = now.map(|(since, says)| match sees::doing(nova, thing) {
        _ if plan.is_some() => (since, says),
        Some(does) if !words::is_its_own(&says) => (since, does.to_owned()),
        _ => (since, says),
    });
    let heard = nova.desk.heard(thing);
    let goal = nova.desk.thing(thing).and_then(|it| it.goal.as_ref()).filter(|it| !it.over());
    // Of a goal that goes on the list of its agent is only a part.
    let doing = nova.desk.doing(thing).filter(|_| goal.is_none());
    // A plan that was put aside has its line under this one.
    let aside = plans::aside(nova, thing).is_some();
    let doing = doing.filter(|it| !(it.page && aside));
    let offer = nova.desk.plan(thing).filter(|it| it.waits() && !nova.desk.is_left(thing) && !aside);
    // At the side it is all there, and only the person starts it.
    let doing = doing
        .filter(|it| !plans::says(nova, thing, it.page) && (!it.page || offer.is_none() || !nova.desk.is_guest(thing)));
    let off = offer.filter(|it| plans::put_off(nova, it) && !plans::beside(nova, thing) && !nova.desk.is_guest(thing));
    let (crew, going) = (Crew::of(nova, thing), Going::of(doc, nova, thing));
    let page = doing.as_ref().is_some_and(|it| it.page);
    let waits = page && offer.is_some();
    // Who helps stands at the end of the line already.
    let who =
        doing.as_ref().filter(|_| page && !waits && crew.is_none()).and_then(|it| plans::who_does(nova, thing, it.at));
    let line = format!("doing-{thing}");
    let runs = nova.desk.commands(thing);
    // Several share the line. It opens into all of them, each with its own stop.
    let printed = runs.len() > 1
        || nova.desk.prints(thing).is_some()
        || runs.iter().any(|it| prints::into(nova, thing, it.is).is_some());
    let one = if let [it] = &runs[..] { Some((it.id, it.is, it.stops, it.stays)) } else { None };
    // Its program waits before it asks the model again. A reader hears that it does so, and not each second.
    let until = nova
        .desk
        .thing(thing)
        .and_then(|it| it.again)
        .filter(|_| now.as_ref().is_some_and(|(_, says)| words::tries(says)));
    // It says so for the moment in which a second one stops it, also where else no line stands.
    let now = if nova.desk.asks_stop(thing) {
        Some((now.map_or(crate::nova::now(), |it| it.0), words::STOPS_NEXT.to_owned()))
    } else {
        now
    };
    // What runs at this moment, and never the heading that stands over it in the talk. The time is that of the turn: a clock that
    // began again with each step would jump.
    let now = now.map(|(since, says)| (nova.desk.began(thing).unwrap_or(since), says));
    // That a computer is away says the line over this one (`relay`), and that the engine is gone the foot.
    let away =
        nova.desk.absent_from(thing).filter(|it| !it.engine || nova.desk.thing(thing).is_some_and(|it| it.busy()));
    let leads = leads(nova, thing);
    // It waits for room, and that a person can change.
    let starts = nova.desk.starts_now(thing).and_then(|_| nova.desk.helper(thing));
    // Nobody works meanwhile, so it stands still with the sign that it has in every list.
    let room = nova.desk.thing(thing).is_some_and(|it| it.waits && it.lacks.is_some());
    let does = away.as_ref().map_or(now.is_some(), |it| it.engine);
    let there = leads.is_some() || does || doing.is_some() || goal.is_some() || crew.is_some() || !going.is_empty();
    // What asks stands under the Inbox, and says enough of its own.
    let there = if asks { nova.desk.asks_stop(thing) } else { there };
    let watched = crew.as_ref().filter(|_| crew::shown(nova, thing) && !inbox);
    // While it only waits for who helps the line is about them, and their sign does not say it a second time.
    let helps = crew
        .as_ref()
        .filter(|_| away.is_none() && now.is_some())
        .map_or_else(Vec::new, |_| nova.desk.waits_for_help(thing));
    let alone = crew.as_ref().is_some_and(|it| !it.says_more());
    // At Nova nothing may stand there but the signs, and then the talk goes on beside them.
    let bare =
        nova.desk.nova() == Some(thing) && away.is_none() && doing.is_none() && goal.is_none() && leads.is_none();
    let near = doing.as_ref().filter(|_| !inbox && near::is_there(nova, thing));
    let mut shining = None;
    // Keep the keyboard with the switch when it moves between the line and the sign.
    let held = doc.focused().filter(|it| doc.get_element_by_id(&crew::switch(thing)) == Some(*it));
    let row = ui!(retain doc, at =>
        <div class="box-above" on:pointerenter={move |doc: &mut Document, ev: &mut Event| crew::pointed(doc, ev, thing, None)} on:pointerleave={move |doc: &mut Document, ev: &mut Event| {
                crew::pointed(doc, ev, thing, Some(false));
                soon(doc, move |n| near::out(n, thing));
            }} on:pointermove={move |doc: &mut Document, ev: &mut Event| near::moves(doc, ev, thing)} on:wheel={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| near::hush(n, thing))}>
            if let Some(it) = near { {|doc: &mut Document, at| near::draw(doc, at, nova, thing, it, does)} }
            if !wants { {|doc: &mut Document, at| left::draw(doc, at, nova, thing)} }
            if there || inbox {
                <div class="over-view glass" class:over-alone={!there} class:open={inbox || watched.is_some() || nova.is_open_in_box(thing)}>
                    <div class="over-in">
                        for it in watched.into_iter(), key = 0 { <div class="over-crew" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| it.glass(doc, at, nova, thing)}</div> }
                        // The right button is for its lines. Else the box asks too, at the same place, and that closes their menu.
                        for _ in inbox.then_some(()), key = 1 { <div id={beside::host(thing)} class="over-crew over-inbox" exit={ExitTransition::class("bye")}
                            on:pointerdown={|_: &mut Document, ev: &mut Event| if ev.button == PointerButton::Secondary { ev.stop() }}></div> }
                        <div class="over-slot"></div>
                    </div>
                </div>
            }
            if there {
                <div id={line_of(thing)} class="talk-now" class:only-signs={bare}>
                    if let Some(it) = away.as_ref().filter(|it| it.engine) {
                        <div class="talk-does talk-gone" role="status">{|doc: &mut Document, at| signs::still(doc, at)}<span class="talk-since">{|doc: &mut Document, at| clock::short(doc, at, it.seen)}</span><span class="fades">{it.says()}</span></div>
                    } else if let Some((since, says)) = now.as_ref().filter(|_| !helps.is_empty()) {
                        {|doc: &mut Document, at| crew::waits(doc, at, nova, thing, &helps, (*since, says), alone)}
                    } else if let Some((since, says)) = now.filter(|_| away.is_none()) {
                        <div class="talk-does" role="status" aria-label={says.clone()}>
                            <button id={prints::button(thing)} class="talk-runs" disabled={!printed}
                                aria-label={if printed { format!("{says}. {}", prints::NAME) } else { says.clone() }}
                                on:click={press(move |n| prints::open(n, thing, None))}>
                                if plan.is_some() {
                                    {|doc: &mut Document, at| marks::draw(doc, at, Sign::Limit, Icon::Limit)}
                                } else if room {
                                    {|doc: &mut Document, at| marks::draw(doc, at, Sign::Waits, Icon::Waits)}
                                } else {
                                    {|doc: &mut Document, at| signs::over_box(doc, at)}
                                    <span class="talk-since">{|doc: &mut Document, at| clock::draw(doc, at, since)}</span>
                                }
                                // Nobody works at a limit, and that can be so for hours: no second is counted for it.
                                if let Some(plan) = plan.filter(|_| !nova.desk.asks_stop(thing)) {
                                    <span class="talk-says rests fades">{|doc: &mut Document, at| clock::plan_opens(doc, at, plan)}</span>
                                } else {
                                    <span ref={&mut shining} class="talk-says fades" class:rests={room} class:brief={words::is_its_own(&says)} class:told-command={nova.desk.is_command(thing, &says)}>
                                        if let Some(until) = until {
                                            {|doc: &mut Document, at| { let says = says.clone(); clock::until(doc, at, until, move |ms| words::tries_in(&says, ms)) }}
                                        } else { {says} }
                                    </span>
                                }
                                if let Some(heard) = heard { <span class="talk-quiet">{|doc: &mut Document, at| clock::quiet(doc, at, heard, false)}</span> }
                                if printed { <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span> }
                            </button>
                            if let Some((call, is, false, stays)) = one {
                                {|doc: &mut Document, at| prints::stop(doc, at, thing, call, is, true)}
                                if stays { {|doc: &mut Document, at| prints::stays(doc, at, thing)} }
                            }
                            // It goes by itself, and at once with another account or another agent.
                            if let Some(past) = past { {|doc: &mut Document, at| past.draw(doc, at, thing, "act bare goes-over", Under::Node)} }
                        </div>
                    }
                    <span class="with-grows"></span>
                    if let Some(it) = &starts { {|doc: &mut Document, at| crew::starts(doc, at, thing, it, "own")} }
                    if let Some(it) = goal { {|doc: &mut Document, at| goal::line(doc, at, thing, it)} }
                    if let Some(it) = off {
                        {|doc: &mut Document, at| plans::way(doc, at, it, line.clone())}
                    } else if let Some(it) = &doing {
                        <button id={line.clone()} class="step-now" aria-label={it.heard()} on:click={press({
                            let line = line.clone();
                            move |n| plans::show(n, thing, line.clone())
                        })}>
                            if let Some((agent, stands)) = who { <span>{|doc: &mut Document, at| signs::helps(doc, at, agent, stands)}</span> }
                            {|doc: &mut Document, at| plans::strokes::draw(doc, at, &it.each().collect::<Vec<_>>())}<span class="fades">{near::says(nova, thing, it)}</span>
                        </button>
                        if page && offer.is_none() && !nova.desk.is_guest(thing) {
                            <button id={format!("remove-plan-{thing}")} class="icon small step-gone" title="Remove the plan" aria-label="Remove the plan"
                                on:click={press(move |n| plans::remove(n, thing))}><i:x/></button>
                        }
                        if let Some(plan) = offer.filter(|_| page) { {|doc: &mut Document, at| plans::actions(doc, at, plan, false)} }
                    }
                    if let Some(leads) = &leads {
                        <button class="key-leads" class:calls-you={matches!(leads, Leads::On(_))} on:click={press(|n| crate::keys::does(n, WAITING))}>
                            <span class="fades">{match leads { Leads::On(1) => WAITS_FOR_YOU.into(), Leads::On(many) => format!("{many} waiting for you"), Leads::Back(to) => format!("Back to {to}") }}</span>
                            <span class="tab-key">{crate::keys::here("Ctrl+Shift+A")}</span>
                        </button>
                    }
                    if crew.is_some() && (helps.is_empty() || !alone) || !going.is_empty() {
                        <div class="over-signs" class:glass={bare} class:clear={bare}>
                            if let Some(it) = crew.as_ref().filter(|_| helps.is_empty() || !alone) { {|doc: &mut Document, at| it.sign(doc, at, nova, thing, helps.is_empty())} }
                            {|doc: &mut Document, at| going.signs(doc, at, nova, thing)}
                        </div>
                    }
                </div>
            }
        </div>
    );
    clock::shine(doc, shining, clock::Light::Words);
    if let Some(line) = doc.get_element_by_id(&line_of(thing)) {
        let says = drawn_in(doc, line, ".talk-does .talk-says");
        let waits = drawn_in(doc, line, ".key-leads").is_some();
        let step = if waits { drawn_in(doc, line, ".step-now .fades") } else { None };
        doc.set_state(line, Now(says, step));
    }
    if held.is_some() && doc.get_element_by_id(&crew::switch(thing)) != held {
        focus(doc, &crew::switch(thing));
    }
    row
}

/// The box of a helper within a program: over it what it does now and how long, in it words for it, which go through its
/// session, unless its program lets it hear them itself. Under them whose it is, and Stop where its program can end it alone.
fn looks_on(doc: &mut Document, dock: NodeId, nova: &Nova, thing: ThingId, asked: &Asked) -> Places {
    let mut places = Places {
        question: NodeId::default(),
        edge: NodeId::default(),
        field: NodeId::default(),
        quiet: NodeId::default(),
    };
    let Some(mut it) = nova.desk.helper(thing) else { return places };
    let from = nova.desk.thing(thing).and_then(|it| it.from).filter(|of| nova.desk.thing(*of).is_some());
    let of = from.and_then(|of| nova.desk.thing(of)).map(|it| it.name.clone()).unwrap_or_default();
    let works = it.took.is_none();
    if !works {
        it.line = nova.desk.word_of(&it).into();
    }
    let steps = if it.steps > 0 { words::many(it.steps as usize, "step", "steps") } else { String::new() };
    let about = marks::listed(&[&it.role, &it.by, &steps]);
    let stops = nova.desk.stops_helper(thing).zip(from);
    let paper = nova.desk.paper(thing);
    let written = !paper.text.trim().is_empty();
    let itself = nova.desk.hears_itself(thing, &paper.text);
    let waits = nova.desk.waits_to_be_told(thing);
    let within = helpers::within(doc, dock);
    // Nothing else on its page says what one can do: over the box of its session it stands no more.
    let next = nova.desk.next_of(thing);
    let own = asked.own_words(doc).map(|it| it.0);
    let mut place = NodeId::default();
    let called = if works { format!("Message {}", it.does) } else { format!("Ask about {}", it.does) };
    ui!(retain doc, dock =>
        <div class="dock-in">
        <div class="box-above"><div class="looks-now">{|doc: &mut Document, at| crew::line(doc, at, nova, thing, &it)}
                if !next.is_empty() { {|doc: &mut Document, at| crew::ways(doc, at, thing, from, next)} }
                if let Some(of) = asks_behind(nova, thing) {
                    <button class="key-leads calls-you" on:click={press(move |n| n.act_then_type(|d| d.goes_home(of)))}><span class="fades">{WAITS_FOR_YOU}</span></button>
                }</div>
            for (item, says) in waits.iter(), key = item.0 {
                <div class="looks-waits"><span class="looks-says fades">{says}</span><span class="looks-when">{if works { "Sends when it's done" } else { "Queued" }}</span>
                    <button class="act bare" on:click={press({ let item = *item; move |n| n.act_then_type(|d| if let Some(from) = from { d.take_back(from, item) }) })}>{words::TAKE_BACK}</button></div>
            }
        </div>
        <div ref={&mut place} id={super::place_id(thing)} class="over-box">{|doc: &mut Document, at| asked.draw(doc, at, nova, thing)}{|doc: &mut Document, at| asked.card(doc, at)}</div>
        <div id={format!("paper-{thing}")} class="box glass looks-on" class:box-asks={asked.is_one() || asked.is_aside()}>
            <div ref={&mut places.edge} class="edge-place"></div>
            <div class="writes">
                <textarea ref={&mut places.field} id={box_id(thing)} class="field" rows="1" placeholder={format!(" {}", words::ADD_TO_IT)} aria-label={called} disabled={from.is_none()}
                    on:input={move |doc: &mut Document, ev: &mut Event| {
                        let text = doc.input_value(ev.current).to_owned();
                        let caret = doc.node(ev.current).input().caret();
                        doc.sync_input_value(ev.current, FieldIdentity::Stable, &text);
                        let came = helps::came(doc, ev.current, &text);
                        hand(doc, move |n| helps::says(n, thing, &text, came, caret));
                    }}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Enter) && !ev.mods.shift && !ev.mods.alt {
                        ev.prevent();
                        hand(doc, move |n| tells(n, thing, own));
                    }}></textarea>
                <div ref={&mut places.quiet}></div>
            </div>
            <div class="with">
                if within {
                    if !itself { <span class="helpers-passed fades">{helpers::PASSED_ON}</span> }
                } else if let Some(from) = from {
                    <button class="act looks-tell" title={format!("Open {of}")} on:click={opens(move |n| n.act_then_type(|d| d.go(View::Thing(from))))}><i:arrow-left/><span class="fades">{&of}</span></button>
                }
                <span class="grows"></span>
                <span class="looks-about digits fades">{about}</span>
                if written && stops.is_some() {
                    <button class="icon mid with-tool" title={words::SEND} aria-label={words::SEND} on:click={press(move |n| tells(n, thing, own))}><i:arrow-up/></button>
                }
                if let Some((call, from)) = stops {
                    <button class="send stops" title={words::STOP} aria-label={format!("Stop {}", it.does)} on:click={press(move |n| n.act(|d| d.stop_call(from, call)))}><i:stop/></button>
                } else {
                    <button class="send" title={words::SEND} aria-label={words::SEND} on:click={press(move |n| tells(n, thing, own))}><i:arrow-up/></button>
                }
            </div>
        </div>
        </div>
    );
    places.question = place;
    doc.sync_input_value(places.field, FieldIdentity::Stable, paper.text);
    places
}

/// Whether the box can say who answers there, with the button that opens the models.
pub fn says_who(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.pick_of(thing).is_some() || nova.desk.who_should(thing).is_some()
}

/// The words are seen in the talk of its session, which may not be in sight. Those that wait stand over the box.
fn tells(nova: &mut Nova, thing: ThingId, own: Option<ask::Give>) {
    let words = nova.desk.paper(thing).text.trim().to_owned();
    if let Some(give) = own.filter(|it| !words.is_empty() && it.takes_words(nova)) {
        return give.answer(nova, Answer::Words(words));
    }
    let d = &nova.desk;
    let itself = d.hears_itself(thing, &d.paper(thing).text);
    let of = d.thing(thing).and_then(|it| if itself { Some(it) } else { d.thing(it.from?) }).map(|it| it.name.clone());
    if nova.act(|d| d.tell_helper(thing))
        && let Some(of) = of
    {
        nova.tell(format!("Sent to {of}"));
    }
}

/// What can come into this talk.
fn plus(nova: &mut Nova, thing: ThingId) {
    let mut all = vec![
        in_box(Some(Of::Files), item(Icon::Paperclip, "Add files", move |n| add(n, thing))),
        in_box(
            Some(Of::Agents),
            item(
                Icon::Plan,
                if nova.desk.plan(thing).is_some() { "Open the plan" } else { "Write a plan" },
                move |n| plans::open(n, thing),
            ),
        ),
        in_box(Some(Of::Web), item(Icon::Plug, control::plus::NAME, move |n| control::plus::open(n, thing))),
    ];
    // Nova's own talk stands on glass or in the small window, where nothing stands beside it.
    if !nova.small && nova.desk.nova() != Some(thing) && nova.desk.has_room_beside() {
        let begins = |n: &mut Nova| n.act_then_type(|d| d.begin_beside(None));
        all.push(in_box(Some(Of::Agents), item(Icon::Split, crate::panes::BESIDE_IT, begins).keys(&here("Ctrl+D"))));
    }
    if windows::offers(nova) {
        let shows = item(Icon::Monitor, windows::NAME, move |n| windows::choose(n, thing, None));
        all.insert(1, in_box(Some(Of::Computers), shows));
    }
    let paper = nova.desk.paper(thing);
    let said = !paper.text.trim().is_empty() || !paper.files.is_empty();
    if paper.works && said && nova.desk.takes_at_work(thing) && nova.desk.questions(thing).is_empty() {
        let waits = item(Icon::Clock, words::SEND_LATER, move |n| send_as(n, thing, None, Some(How::Next)));
        all.insert(0, waits.keys(&here("Ctrl+Enter")));
        all.insert(1, MenuItem::separator());
    }
    let able = names::lines(nova, thing);
    if !able.is_empty() {
        all.push(MenuItem::separator());
        all.extend(able);
    }
    nova.menu(Under::Node(format!("plus-{thing}")), "Add", all);
}

fn add(nova: &mut Nova, thing: ThingId) {
    let dialog = OpenDialog { multiple: true, ..OpenDialog::default() };
    nova.choose(dialog, move |n, all| given::put(n, thing, all));
}

fn away(nova: &Nova, path: &str, with_all: bool) -> String {
    format!("Remove {}{}", nova.desk.is_called(path), if with_all { ", for everyone here" } else { "" })
}

fn takes_away(nova: &mut Nova, thing: ThingId, i: usize) {
    let mut files = nova.desk.paper(thing).files.to_vec();
    if i < files.len() {
        files.remove(i);
    }
    nova.act(|d| d.attach(thing, files));
}

/// Files were on their way when one pressed Enter, and now they are there.
pub fn turn(nova: &mut Nova) {
    if let Some((thing, how)) = given::turn(nova) {
        send_as(nova, thing, None, how);
    }
}

/// Sends what is typed, or gives it as the answer to the question that stands there.
pub fn send(nova: &mut Nova, thing: ThingId, own: Option<ask::Give>) {
    nova.act(|d| d.begins_behind(thing, false));
    send_as(nova, thing, own, None);
}

/// Out of a new tab, which stays as an empty one.
fn send_behind(nova: &mut Nova, thing: ThingId) {
    nova.act(|d| d.begins_behind(thing, true));
    send_as(nova, thing, None, None);
}

/// `how`: with Enter into the work, and with Ctrl for when it is done.
pub fn send_as(nova: &mut Nova, thing: ThingId, own: Option<ask::Give>, how: Option<How>) {
    voice::leaves(nova);
    if own.is_none() && names::acts(nova, thing) {
        return;
    }
    let paper = nova.desk.paper(thing);
    if paper.text.trim().is_empty() && said_routine(paper.files) {
        return nova.tell("Add what to do, and when.");
    }
    if let Some(give) = own
        && !paper.text.trim().is_empty()
    {
        return give.answer(nova, Answer::Words(paper.text.trim().into()));
    }
    if !paper.text.trim().is_empty() && fresh::link(nova, thing).is_none() && crate::first::holds(nova, thing) {
        return;
    }
    if fresh::goes(nova, thing) || over::takes_along(nova, thing, how) || !given::are_there(nova, thing, how) {
        return;
    }
    if gives::holds(nova, thing, how) {
        return;
    }
    rooms::share_files(nova, thing);
    reach::takes_along(nova, thing);
    let all = along(nova, thing);
    if !all.is_empty() {
        plugs::takes_along(nova, thing, &all);
    }
    nova.act(|d| d.send(thing, how));
    sent(nova, thing);
}

/// What the person points at beside this talk, and what became of what it proposed. In the room of others only words go,
/// and a command is only itself.
fn along(nova: &Nova, thing: ThingId) -> Vec<Along> {
    let paper = nova.desk.paper(thing);
    let other = guest(nova, thing) || pages::begins(nova, thing) || said_routine(paper.files);
    if other || paper.text.trim_start().starts_with('/') { vec![] } else { plugs::along(nova, thing) }
}

pub fn sent(nova: &mut Nova, thing: ThingId) {
    super::looks(nova, thing, None);
    plans::sent(nova, thing);
    nova.focus_box();
    over::sent(nova);
}
