//! The one kind of row for all lists but the Inbox: a sign, the thing, a grey word or two, and at the right what one can
//! do. A press on it opens a second line.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::words;
use nova_model::Ms;
use stencil_ui::{Document, Event, ExitTransition, ItemSelection, Key, NodeId, Tag, ui};

use super::{At, Field, Gone, Mine, Page, What, change, connected, links, memory, skills, write, written};
use crate::areas::{LONG, few_spare};
use crate::clock;
use crate::float::Under;
use crate::nova::Nova;
use crate::once::once;
use crate::press::{Press, ends, hand, item, press, typing};
use crate::start::Icon;

/// Of more sentences than this only those near the sight are made. Three hundred that stood there whole were 24 MB.
const MANY: usize = 30;
/// The one field in which something is changed.
pub const WORDS: &str = "centre-words";

/// Something that draws itself there.
pub type Part<'a> = Box<dyn Fn(&mut Document, NodeId) -> NodeId + 'a>;
/// One button in a row's second line.
pub type Way = (&'static str, String, Rc<dyn Fn(&mut Nova)>);

pub fn way(key: &'static str, words: impl Into<String>, does: impl Fn(&mut Nova) + 'static) -> Way {
    (key, words.into(), Rc::new(does))
}

pub fn ways(doc: &mut Document, at: NodeId, all: &[Way]) -> NodeId {
    ui!(retain doc, at =>
        <div class="centre-ways">
            for (key, words, does) in all.iter(), key = *key {
                <span>{|doc: &mut Document, at| { let does = Rc::clone(does); can(doc, at, key, words, move |n| does(n)) }}</span>
            }
        </div>
    )
}

/// Two at most stand there. The rest is behind three dots, each with its picture, or alone in its place.
pub fn ways_more(doc: &mut Document, at: NodeId, id: String, all: &[Way], more: &[(Icon, Way)]) -> NodeId {
    ui!(retain doc, at =>
        <div class="centre-ways">
            for (key, words, does) in all.iter(), key = *key {
                <span>{|doc: &mut Document, at| { let does = Rc::clone(does); can(doc, at, key, words, move |n| does(n)) }}</span>
            }
            if let [(_, (key, words, does))] = more {
                <span>{|doc: &mut Document, at| { let does = Rc::clone(does); can(doc, at, key, words, move |n| does(n)) }}</span>
            } else if !more.is_empty() {
                <button id={id.clone()} class="icon mid" data-does="more" title="More" aria-label="More" aria-haspopup="menu" on:click={{
                    let (under, more) = (id.clone(), more.to_vec());
                    press(move |n| {
                        let line = |(icon, (_, words, does)): &(Icon, Way)| { let does = Rc::clone(does); item(*icon, words.clone(), move |n| does(n)) };
                        n.menu(Under::Node(under.clone()), "More", more.iter().map(line).collect());
                    })
                }}><i:more-horizontal/></button>
            }
        </div>
    )
}

pub fn undo_just(doc: &mut Document, at: NodeId, it: &Gone) -> NodeId {
    let (id, its) = (it.id, matches!(it.what, What::Server(_)));
    let back = move |page: &mut Page, d: &mut nova_desk::Desk| page.undo(d, id);
    just(doc, at, &it.title, it.chose, Some(press(move |n| if its { links(n, back) } else { change(n, back) })))
}

pub fn switch_line(
    doc: &mut Document,
    at: NodeId,
    class: &str,
    (label, about): (&str, Option<&str>),
    (id, heard): (&str, &str),
    on: bool,
    does: impl Fn(&mut Nova) + 'static,
) -> NodeId {
    ui!(retain doc, at =>
        <div class={class}>
            <span>{label}if let Some(about) = about { <span class="settings-about">{about}</span> }</span>
            {|doc: &mut Document, at| switch(doc, at, id, heard, on, does)}
        </div>
    )
}

#[derive(Default)]
pub struct Item<'a> {
    pub sign: Option<Part<'a>>,
    /// No row of this list has a sign, so the words begin at the edge.
    pub bare: bool,
    pub title: String,
    /// It needs nothing, or is off.
    pub dim: bool,
    /// One grey word or two behind it.
    pub about: String,
    /// When it comes next, which is said behind that and goes on by itself. See `Desk::due_next`.
    pub comes: Option<(Ms, Ms)>,
    /// They ask for the person.
    pub calls: bool,
    /// A switch or a button, at the right.
    pub acts: Option<Part<'a>>,
    /// How far it stands in under the one before.
    pub deep: usize,
    pub place: String,
    /// The second line. It is made only when it shows.
    pub more: Option<Part<'a>>,
    /// In place of all that, while it is being changed: what, the name of the field, and what stands in it.
    pub writes: Option<(Field, &'static str, String)>,
}

pub fn id_of(at: At) -> String {
    match at {
        At::Agent(id) => format!("agent-{id}"),
        At::Talk(id) => format!("came-{id}"),
        At::Letter(id) => format!("writes-{id}"),
        At::Same(key) => format!("same-{key:x}"),
        At::Done(id) => format!("done-{id}"),
        At::Sentence(id) => format!("knows-{id}"),
        At::Panel(key) => format!("panel-of-{key:x}"),
        At::Routine(id) => format!("itself-{id}"),
        At::Rule(id) => format!("rule-{id}"),
        At::Connected(row) => connected::id_of(row),
        At::Plugin(id) => format!("plugin-row-{id}"),
        At::Skill(key) => skills::id_of(key),
    }
}

pub fn draw(doc: &mut Document, at: NodeId, page: &Page, row: At, it: &Item) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let (here, open) = (page.at == Some(row), page.open == Some(row));
    let picked = matches!(row, At::Agent(id) if page.picked.contains(&id));
    let heard = if it.about.is_empty() { it.title.clone() } else { format!("{}, {}", it.title, it.about) };
    let (mut all, mut button) = (NodeId::default(), None);
    let node = ui!(retain doc, at =>
        <div ref={&mut all} id={id_of(row)} class="row-of" class:here={here} class:open={open} class:picked={picked} role="group"
            style={format!("margin-left: {}px", it.deep.min(3) * 24)}>
            if let Some((what, name, begins)) = it.writes.as_ref().filter(|it| page.field == Some(it.0)) {
                <div class="entry-writes">{|doc: &mut Document, at| field(*what, name, begins)(doc, at)}</div>
            } else {
                <div class="entry-head">
                    <button ref={&mut button} class="entry" aria-expanded={open.to_string()}
                        on:click={press(move |n| {
                            change(n, |page, _| page.toggle(row));
                        })}>
                        if !it.bare {
                            <span class="entry-sign">if let Some(sign) = &it.sign { <span>{|doc: &mut Document, at| sign(doc, at)}</span> }</span>
                        }
                        <span class="entry-words">
                            <span class="entry-title" class:dim={it.dim} class:fades={!open}>{&it.title}</span>
                            if !it.about.is_empty() || it.comes.is_some() { <span class="entry-about" class:fades={!open} class:asks={it.calls}>{&it.about}{|doc: &mut Document, at| comes(doc, at, it.comes)}</span> }
                        </span>
                    </button>
                    if !it.place.is_empty() { <span class="entry-place fades">{&it.place}</span> }
                    if let Some(acts) = &it.acts { <div class="entry-acts">{|doc: &mut Document, at| acts(doc, at)}</div> }
                </div>
            }
            if let Some(more) = &it.more {
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="entry-more" class:bare={it.bare}>{|doc: &mut Document, at| more(doc, at)}</div>))}
            }
        </div>
    );
    let nodes: Vec<_> = [all].into_iter().chain(button).collect();
    names(doc, &nodes, heard, it.comes);
    node
}

/// When the day of this moment begins. Its name changes whole days before that.
pub fn begins(then: Ms, ahead: Ms) -> Ms {
    then - (then + ahead).rem_euclid(24 * nova_model::times::HOUR)
}

/// When it comes next. The day is called anew when it is another one.
pub fn comes(doc: &mut Document, at: NodeId, then: Option<(Ms, Ms)>) -> NodeId {
    match then {
        Some((then, ahead)) => {
            let day = begins(then, ahead);
            clock::tells(doc, at, day, move |ms| words::comes(then, day + ms, ahead))
        }
        None => ui!(retain doc, at => <span></span>),
    }
}

/// All of these are heard as that, with the same behind it.
pub fn names(doc: &mut Document, nodes: &[NodeId], heard: String, then: Option<(Ms, Ms)>) {
    for &node in nodes {
        match then {
            Some((then, ahead)) => {
                let (heard, day) = (heard.clone(), begins(then, ahead));
                let says = move |ms| format!("{heard}, {}", words::comes(then, day + ms, ahead));
                clock::names(doc, node, "aria-label", day, says);
            }
            None => clock::forgets(doc, node, "aria-label", &heard),
        }
    }
}

/// One line of a long list: a heading, a row, or where one just stood.
enum Line {
    Head(String),
    Row(At),
    Gone(u64),
}

/// The lines of the long list as it was drawn last.
struct Lines(Rc<[Line]>);

fn heads(doc: &mut Document, at: NodeId, page: &Page, name: &str) -> NodeId {
    if page.only == Some(super::Only::Memory) {
        return memory::head(doc, at, name);
    }
    ui!(retain doc, at => <h3 class="head centre-head">{name}</h3>)
}

fn goes(doc: &mut Document, at: NodeId, it: &Gone) -> NodeId {
    if let What::Forgot(..) = it.what { memory::gone(doc, at, it) } else { undo_just(doc, at, it) }
}

/// The same as the groups of a short list, but only what is near the sight is made.
fn long(
    doc: &mut Document,
    at: NodeId,
    page: &Page,
    all: &[(String, Vec<Result<At, &Gone>>)],
    one: impl Fn(&mut Document, NodeId, At) -> NodeId,
) -> NodeId {
    let list = ui!(retain doc, at => <div class="centre-list"></div>);
    let mut lines = vec![];
    for (name, rows) in all {
        lines.extend((!name.is_empty()).then(|| Line::Head(name.clone())));
        lines.extend(rows.iter().map(|row| row.map_or_else(|it| Line::Gone(it.id), Line::Row)));
    }
    let open = |line: &Line| matches!(line, Line::Row(row) if page.open == Some(*row));
    let keys = lines.iter().map(|line| {
        let mut key = DefaultHasher::new();
        match line {
            Line::Head(name) => (0, name).hash(&mut key),
            Line::Row(row) => (1, id_of(*row)).hash(&mut key),
            Line::Gone(id) => (2, id).hash(&mut key),
        }
        (key.finish(), u64::from(open(line)))
    });
    // On its panel a sentence stands alone.
    let high = if page.panel.is_some() { 34.0 } else { 62.0 };
    doc.sync_items(list, ItemSelection::Widget, once(keys), |i, _| match &lines[i] {
        Line::Head(_) => 80.0,
        line if open(line) => high + 40.0,
        Line::Row(_) | Line::Gone(_) => high,
    });
    few_spare(doc, list, lines.len());
    // The one that the keys are at is there, wherever one looks.
    let here = page.at.or(page.open);
    doc.pin_item(list, lines.iter().position(|line| matches!(line, Line::Row(row) if here == Some(*row))));
    doc.set_state(list, Lines(lines.into()));
    bind(doc, list, page, true, one);
    list
}

/// `again`: also those that are there. Between two times that the page is drawn they stay as they are.
pub fn bind(
    doc: &mut Document,
    list: NodeId,
    page: &Page,
    again: bool,
    one: impl Fn(&mut Document, NodeId, At) -> NodeId,
) {
    let Some(lines) = doc.state::<Lines>(list).map(|it| Rc::clone(&it.0)) else { return };
    doc.bind_item_rows(list, |doc, i, _, old| {
        if let Some(old) = old.filter(|_| !again) {
            return old;
        }
        let host = old.unwrap_or_else(|| doc.create(Tag::Div));
        let Some(line) = lines.get(i) else { return host };
        doc.add_class(host, if let Line::Head(_) = line { "centre-list-head" } else { "need-place" });
        doc.toggle_class(host, "first", i == 0);
        doc.set_attr(host, "style", pales(page, i, lines.len()));
        match line {
            Line::Head(name) => {
                heads(doc, host, page, name);
            }
            Line::Row(row) => _ = one(doc, host, *row),
            Line::Gone(id) => {
                if let Some(it) = page.gone.iter().find(|it| it.id == *id) {
                    goes(doc, host, it);
                }
            }
        }
        host
    });
}

/// On a panel that is open the sentences get paler towards the end, where those stand that are given least.
fn pales(page: &Page, at: usize, many: usize) -> String {
    let on = page.panel.is_some() && page.find.trim().is_empty() && many > 1;
    if on { format!("--pale: {:.1}%", at as f32 * 100.0 / (many - 1) as f32) } else { String::new() }
}

/// The groups of a list with their headings, and where they stood those that just went out of it: no row any longer.
pub fn groups(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    page: &Page,
    one: impl Fn(&mut Document, NodeId, At) -> NodeId,
) -> NodeId {
    let mut all: Vec<(String, Vec<Result<At, &Gone>>)> =
        page.groups(&nova.desk).into_iter().map(|(name, rows)| (name, rows.into_iter().map(Ok).collect())).collect();
    for it in page.gone.iter().filter(|it| it.shows(page) && matches!(it.what, What::Settled(_) | What::Forgot(..))) {
        match all.iter_mut().find(|(name, _)| *name == it.group) {
            Some((_, rows)) => rows.insert(it.above.min(rows.len()), Err(it)),
            // It was the last one there, and its place stays where it was.
            None => all.insert(it.after.min(all.len()), (it.group.clone(), vec![Err(it)])),
        }
    }
    // Only what is remembered grows for years.
    let many = all.iter().map(|it| it.1.len()).sum::<usize>();
    if page.only == Some(super::Only::Memory) && many > MANY {
        return ui!(retain doc, at => <div class="centre-groups"><div>{|doc: &mut Document, at| long(doc, at, page, &all, &one)}</div></div>);
    }
    ui!(retain doc, at =>
        <div class="centre-groups">
            for (name, rows) in all.iter(), key = name.clone() {
                <section>
                    if !name.is_empty() { {|doc: &mut Document, at| heads(doc, at, page, name)} }
                    for (n, line) in rows.iter().enumerate(), key = line.map_or_else(|it| format!("gone-{}", it.id), id_of) {
                        <div class="need-place" class:first={n == 0} style={pales(page, n, many)} exit={ExitTransition::class("need-goes")}>
                            {|doc: &mut Document, at| match line {
                                Ok(row) => one(doc, at, *row),
                                Err(it) => goes(doc, at, it),
                            }}
                        </div>
                    }
                </section>
            }
        </div>
    )
}

/// It was just answered here, and says what was chosen. Then its place closes.
pub fn just(doc: &mut Document, at: NodeId, title: &str, chose: &str, undo: Option<Press>) -> NodeId {
    let back = undo.map(|does| Back { words: words::UNDO, key: true, does });
    was(doc, at, title, (chose, true), back)
}

/// The way back at the end of such a line.
pub struct Back {
    pub words: &'static str,
    /// Z does it, too.
    pub key: bool,
    pub does: Press,
}

/// `chose`: what was done with it, and whether that is over.
pub fn was(doc: &mut Document, at: NodeId, title: &str, (chose, over): (&str, bool), back: Option<Back>) -> NodeId {
    ui!(retain doc, at =>
        <div class="need-just" role="group" aria-label={format!("{title}, {chose}")}>
            <span class="need-was fades">{title}</span>
            <span class="need-chose">if over { <i:check/> }<span class="fades">{chose}</span></span>
            if let Some(Back { words, key, does }) = back {
                <button class="act bare need-undo" aria-label={format!("{words} {title}")} on:click={Press::clone(&does)}>{words}if key { <kbd>"Z"</kbd> }</button>
            }
        </div>
    )
}

/// What one can do at the end of a line: its name for the code, its words, and what they are for whoever hears them.
pub type Act = (String, String, String, Press);

/// The end of a line: how long, and in the same place under the pointer or the keys what one can do.
pub fn end(doc: &mut Document, at: NodeId, time: impl Fn(&mut Document, NodeId) -> NodeId, acts: &[Act]) -> NodeId {
    ui!(retain doc, at =>
        <div class="now-end">
            <span class="now-since digits">{|doc: &mut Document, at| time(doc, at)}</span>
            if !acts.is_empty() {
                <div class="now-acts">
                    for (key, words, heard, does) in acts.iter(), key = key.clone() {
                        <button class="act bare" data-does={key.clone()} title={words.clone()} aria-label={heard.clone()} on:click={Press::clone(does)}><span class="fades">{words}</span>if key == "settle" { <kbd>"E"</kbd> }</button>
                    }
                </div>
            }
        </div>
    )
}

/// How many are chosen, over the foot of the page so that no line moves for it, and what is done with all of them.
pub fn chosen(
    doc: &mut Document,
    at: NodeId,
    many: usize,
    unseen: usize,
    acts: impl Fn(&mut Document, NodeId) -> NodeId,
    none: Press,
) -> NodeId {
    let mut words = format!("{many} chosen");
    // What one does goes for these too.
    if unseen > 0 {
        words.push_str(&format!(", {unseen} not in sight"));
    }
    ui!(retain doc, at =>
        <div class="glass clear floats centre-picked" role="group" aria-label={words.clone()}>
            <p class="digits">{words}</p>
            <div>{|doc: &mut Document, at| acts(doc, at)}</div>
            <button class="act bare need-quiet" data-does="none" on:click={Press::clone(&none)}>"None"<kbd>"Esc"</kbd></button>
        </div>
    )
}

/// What one can do with it, in its second line.
pub fn can(doc: &mut Document, at: NodeId, key: &str, words: &str, does: impl Fn(&mut Nova) + 'static) -> NodeId {
    ui!(retain doc, at => <button class="act" data-does={key} on:click={press(does)}>{words}</button>)
}

pub fn switch(
    doc: &mut Document,
    at: NodeId,
    id: &str,
    name: &str,
    on: bool,
    does: impl Fn(&mut Nova) + 'static,
) -> NodeId {
    ui!(retain doc, at =>
        <button id={id} class="centre-switch" class:on={on} role="switch" aria-checked={on.to_string()} aria-label={name} on:click={press(does)}><i></i></button>
    )
}

/// A line to write in. Enter hands over what stands there, and `types` hears each letter. Escape leaves one that came for
/// something, and what a line that always stands there is part of.
pub struct Entry<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub begins: &'a str,
    /// Nobody reads it from the screen.
    pub secret: bool,
    pub types: Option<Rc<dyn Fn(&mut Nova, &str)>>,
    pub enter: Rc<dyn Fn(&mut Nova, &str)>,
    pub leave: Option<fn(&mut Nova)>,
}

/// This field in this place, if it stands there already. By its name alone one would find that of the pane that is just left:
/// the new one is drawn before the old one goes.
pub fn stands(doc: &Document, at: NodeId, id: &str) -> Option<NodeId> {
    let is = |it: NodeId| doc.attr(it, "id").and_then(|it| it.text()).is_some_and(|it| it == id);
    doc.children(at).iter().find_map(|it| if is(*it) { Some(*it) } else { stands(doc, *it, id) })
}

impl Entry<'_> {
    pub fn draw(self, doc: &mut Document, at: NodeId) -> NodeId {
        let Self { id, name, begins, secret, types, enter, leave } = self;
        let fresh = stands(doc, at, id).is_none();
        let node = ui!(retain doc, at =>
            <input id={id} class="types centre-entry" type={if secret { "password" } else { "text" }} autocomplete="off" placeholder={name} aria-label={name}
                on:input={move |doc: &mut Document, ev: &mut Event| {
                    let types = types.clone();
                    typing(doc, ev, move |n, text| if let Some(types) = types { types(n, &text) });
                }}
                // With nothing to leave, Escape is for what is around it.
                on:keydown={move |doc: &mut Document, ev: &mut Event| if !super::fills(ev) && (leave.is_some() || ev.key != Some(Key::Escape)) {
                    let enter = Rc::clone(&enter);
                    ends(doc, ev, move |n, text| match (text, leave) {
                        (Some(text), _) => enter(n, &text),
                        (None, Some(leave)) => leave(n),
                        _ => {}
                    });
                }}/>
        );
        if fresh && !begins.is_empty() {
            doc.set_input_value(node, begins);
            doc.select_input(node);
        }
        node
    }
}

/// A line for words about what one reads, which stands there as long as that does. What one began is there again until it is
/// said, wherever one was meanwhile. Escape leads out of it.
pub fn begun(
    doc: &mut Document,
    at: NodeId,
    page: &Page,
    (id, name, about): (&str, &str, String),
    says: impl Fn(&mut Nova, &str) + 'static,
) -> NodeId {
    let begins = page.begun.get(&about).map_or("", |it| it);
    let fresh = stands(doc, at, id).is_none();
    let of = about.clone();
    let some = |it: &str| !it.trim().is_empty();
    let types = move |n: &mut Nova, text: &str| {
        let was = n.quiet::<Mine>().0.get_mut().begun.insert(of.clone(), text.into());
        // From the first word on what they are about stays there.
        if was.is_some_and(|it| some(&it)) != some(text) {
            change(n, |_, _| ());
        }
    };
    let late = |n: &Nova| n.see::<Mine>().0.borrow().through.own_too_late(&n.desk).is_some();
    let enter = move |n: &mut Nova, text: &str| {
        if !late(n) {
            n.quiet::<Mine>().0.get_mut().begun.remove(&about);
            says(n, text);
        }
    };
    let leave = |n: &mut Nova| {
        if n.see::<Mine>().0.borrow().through.own_too_late(&n.desk).is_some() {
            return super::inbox::leave(n);
        }
        n.later(|doc, _| super::inbox(doc));
    };
    let (types, leave) = (Some(Rc::new(types) as Rc<dyn Fn(&mut Nova, &str)>), Some(leave as fn(&mut Nova)));
    let node = Entry { id, name, begins, secret: false, types, enter: Rc::new(enter), leave }.draw(doc, at);
    if fresh {
        // None of them is marked, so the next letter goes on with them.
        doc.select_input_range(node, usize::MAX, usize::MAX);
    }
    node
}

/// The same for words to an agent, with the arrow of the box of a talk, which is dim while there is nothing to send.
pub fn says_to(doc: &mut Document, at: NodeId, page: &Page, what: Field, name: &str) -> NodeId {
    let types = |n: &mut Nova, text: &str| {
        let some = !text.trim().is_empty();
        change(n, |page, _| page.typed = some)
    };
    let enter = Rc::new(move |n: &mut Nova, text: &str| written(n, what, text));
    let leave = |n: &mut Nova| change(n, |page, _| page.unwrite());
    let fresh = stands(doc, at, WORDS).is_none();
    let node = ui!(retain doc, at =>
        <div class="says-to">
            <div>{|doc: &mut Document, at| Entry { id: WORDS, name, begins: "", secret: false, types: Some(Rc::new(types)), enter: enter.clone(), leave: Some(leave) }.draw(doc, at)}</div>
            <button class="send" title={words::SEND} aria-label={words::SEND} disabled={!page.typed} on:click={move |doc: &mut Document, _: &mut Event| {
                let text = doc.get_element_by_id(WORDS).map(|it| doc.input_value(it).to_owned()).unwrap_or_default();
                hand(doc, move |n| written(n, what, &text));
            }}><i:arrow-up/></button>
        </div>
    );
    if let Some(it) = stands(doc, node, WORDS).filter(|_| fresh) {
        doc.focus(it);
    }
    node
}

/// The field in place of what it changes.
pub fn field<'a>(what: Field, name: &'a str, begins: &'a str) -> impl Fn(&mut Document, NodeId) -> NodeId + 'a {
    move |doc, at| {
        let enter = Rc::new(move |n: &mut Nova, text: &str| written(n, what, text));
        let leave: fn(&mut Nova) = match what {
            Field::Nick(_) => |n| links(n, |page, _| page.unwrite()),
            _ => |n| change(n, |page, _| page.unwrite()),
        };
        let fresh = stands(doc, at, WORDS).is_none();
        let node =
            Entry { id: WORDS, name, begins, secret: false, types: None, enter, leave: Some(leave) }.draw(doc, at);
        if fresh {
            doc.focus(node);
        }
        node
    }
}
