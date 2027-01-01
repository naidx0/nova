//! The Inbox beside a session. It is the one Inbox: what shows, what is open and its keys are in `Page`, and `Control` draws
//! it. Here are only the two places for it, the glass over the box of the session and a tab in its side, and what goes along
//! from one to the other.

use std::cell::RefCell;

use nova_desk::came::Id;
use nova_desk::{Over as Lies, View};
use nova_model::{ThingId, wrote::Begins};
use stencil_ui::{Document, Event, NodeId, PointerButton, ScrollBlock, ScrollPhase, SwipeDirection, ui};

use super::{Control, Mine, Page, came, change, hint, row, sifts, table};
use crate::areas::Area;
use crate::gives::{self, Given, To};
use crate::news::News;
use crate::nova::Nova;
use crate::panes;
use crate::press::{hand, press, soon};
use crate::start::Icon;

/// Where it stands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    Over,
    Side,
}

#[derive(Default)]
pub struct Small {
    /// Over the box of this one. At whose side it is the desk knows.
    over: Option<ThingId>,
    /// How it was in the place that it left, for the next one.
    stood: RefCell<Option<Stood>>,
    /// The whole Inbox was in front with the last picture.
    whole: bool,
}

/// What a page that is drawn anew does not know.
#[derive(Clone, Default)]
struct Stood {
    /// How far down the list was, and what was read.
    list: f32,
    letter: f32,
    /// The field in which one writes, what is marked in it, and the caret at the end of that.
    field: Option<(String, usize, usize)>,
    keys: bool,
}

impl Stood {
    fn of(doc: &Document) -> Self {
        let Some(at) = small(doc) else { return Self::default() };
        let down = |what: &str| part(doc, at, what).map_or(0.0, |it| doc.node(it).scroll.y);
        let keys = has_keys(doc);
        let field = doc.focused().filter(|_| keys && writes(doc));
        let field = field.or_else(|| part(doc, at, &format!("#{}", row::WORDS))).and_then(|it| {
            // The kit counts them in bytes, and wants to hear them in letters.
            let (input, words) = (doc.node(it).input(), doc.input_value(it));
            let [from, to] = [input.anchor(), input.caret()].map(|it| words[..it].chars().count());
            Some((doc.attr(it, "id")?.text()?.into_owned(), from, to))
        });
        Self { list: down(".mail-list"), letter: down(".mail-open"), field, keys }
    }

    /// Once all of it is laid out there.
    fn stands(self, doc: &mut Document, at: NodeId) {
        let field = self.field.and_then(|(name, from, to)| Some((part(doc, at, &format!("#{name}"))?, from, to)));
        if self.keys {
            doc.focus(field.map_or(at, |it| it.0));
        }
        if let Some((field, from, to)) = field {
            doc.select_input_range(field, from, to);
        }
        for (what, down) in [(".mail-list", self.list), (".mail-open", self.letter)] {
            if let Some(it) = part(doc, at, what) {
                doc.rect(it);
                doc.set_scroll(it, 0.0, down);
            }
        }
        if let Some((field, ..)) = field {
            doc.scroll_into_view(field, ScrollBlock::Nearest);
            reveals(doc, at);
        }
    }
}

/// The field in which one writes, with what sends it: there is little room, so its buttons would be under the edge.
fn reveals(doc: &mut Document, at: NodeId) {
    if let Some(all) = part(doc, at, ".need-editor") {
        doc.scroll_into_view(all, ScrollBlock::Nearest);
    }
}

fn part(doc: &Document, at: NodeId, what: &str) -> Option<NodeId> {
    doc.query_all_in(at, what).ok()?.first().copied()
}

/// Its page, and not one that fades.
pub fn small(doc: &Document) -> Option<NodeId> {
    let all = doc.query_all(".inbox.small").unwrap_or_default();
    all.into_iter().find(|it| doc.closest(*it, ".bye, .pane-gone").is_none())
}

/// The keyboard is somewhere in it.
pub fn has_keys(doc: &Document) -> bool {
    doc.focused().is_some_and(|it| doc.closest(it, ".inbox.small").is_some())
}

/// One writes, in it or in the box of the session.
fn writes(doc: &Document) -> bool {
    doc.focused().is_some_and(|it| doc.matches(it, "textarea, input"))
}

/// One says there what one looks for. That is no answer, and its word goes along to the other place.
fn looks(doc: &Document) -> bool {
    doc.focused().is_some_and(|it| doc.matches(it, super::came::FIELD))
}

/// What fades has no names any more: a field of the same name is looked for in the new place.
fn forgets(doc: &mut Document, at: NodeId) {
    for it in doc.query_all_in(at, "[id]").unwrap_or_default() {
        doc.remove_attr(it, "id");
    }
}

/// Beside whom it is, and where.
pub fn at(nova: &Nova) -> Option<(ThingId, At)> {
    // Something else that opens over the same box takes its place meanwhile.
    let over = nova.see::<Small>().over.filter(|it| !nova.is_open_in_box(*it)).map(|it| (it, At::Over));
    over.or_else(|| nova.desk.inbox_beside().map(|it| (it, At::Side)))
}

/// The session beside which it is, when that one is in front.
pub fn session(nova: &Nova) -> Option<ThingId> {
    let (of, _) = at(nova)?;
    nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(of)).is_some()).then_some(of)
}

pub fn is_over(nova: &Nova, thing: ThingId) -> bool {
    nova.see::<Small>().over == Some(thing)
}

/// The node over the box in which it stands.
pub fn host(thing: ThingId) -> String {
    format!("inbox-over-{thing}")
}

fn in_sight(nova: &Nova, of: ThingId) -> bool {
    nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|it| it.view == View::Inbox(of)))
}

/// At the side, where one reads and gives with the talk before the eyes. Over the box only where two have no room.
fn wants(nova: &Nova) -> At {
    if panes::has_side(nova) { At::Side } else { At::Over }
}

/// It has the whole side, for its list or for what one reads.
pub fn is_aside(nova: &Nova) -> bool {
    at(nova).is_some_and(|it| it.1 == At::Side)
}

/// The session in front, when the Inbox can stand beside it.
pub fn here(nova: &Nova) -> Option<ThingId> {
    let of = nova.desk.session_here().filter(|it| nova.desk.nova() != Some(*it));
    of.filter(|it| nova.desk.thing(*it).is_some_and(|it| !it.inside))
}

/// The key, and the same again. Where no session is in front it is the whole Inbox.
pub fn come(nova: &mut Nova) {
    let Some(of) = here(nova) else { return super::front(nova) };
    if nova.desk.over() != Lies::Nothing {
        return;
    }
    let is = at(nova).filter(|it| it.0 == of).map(|it| it.1);
    match is {
        // The person hid the side, or something else is in front there or fills the room.
        Some(At::Side) if !in_sight(nova, of) => stands(nova, of, wants(nova), true),
        Some(_) => return shuts(nova),
        None => {
            nova.puts_away();
            begins(nova);
            let to = wants(nova);
            stands(nova, of, to, true);
        }
    }
    nova.later(|doc, _| super::inbox(doc));
}

/// This letter is read at the side of this session, or over its box where there is no room.
pub fn reads(nova: &mut Nova, of: ThingId, id: Id) {
    opens(nova, of, move |n| came::comes_to(n, id));
}

/// It stands there, and then this is done in it.
pub fn opens(nova: &mut Nova, of: ThingId, then: impl FnOnce(&mut Nova) + 'static) {
    begins(nova);
    let to = wants(nova);
    stands(nova, of, to, true);
    nova.later(move |doc, _| {
        super::inbox(doc);
        soon(doc, then);
    });
}

/// It opens with all that is important, whatever one saw in it last.
fn begins(nova: &mut Nova) {
    hint::forgets(nova);
    change(nova, |page, d| {
        page.remembers(d);
        page.leave();
        d.hold_needs(false);
        d.look_for(|it| {
            (it.feed, it.way) = (None, None);
            it.words.clear();
        });
    });
}

/// `keys`: the keyboard is for it. Else it stays where it is, and so does what is in front.
fn stands(nova: &mut Nova, of: ThingId, to: At, keys: bool) {
    let front = nova.desk.front();
    let front = if keys || front == View::Inbox(of) { View::Thing(of) } else { front };
    nova.my::<Small>().over = (to == At::Over).then_some(of);
    nova.act(|d| {
        // One Inbox, beside one session.
        if let Some(was) = d.inbox_beside().filter(|was| to == At::Over || *was != of) {
            d.shut_tool(View::Inbox(was));
        }
        if to == At::Side {
            d.view_beside(of, View::Inbox(of));
        }
        if to == At::Over || !keys {
            d.go(front);
        }
    });
}

/// It goes, and the caret is in the box where it was.
pub fn shuts(nova: &mut Nova) {
    let Some((of, _)) = at(nova) else { return };
    begins(nova);
    nova.my::<Small>().over = None;
    nova.act(|d| {
        d.shut_tool(View::Inbox(of));
        d.go(View::Thing(of));
    });
    nova.focus_box();
}

/// Escape that nothing in it took. True: it closed.
pub fn escape(nova: &mut Nova) -> bool {
    let front = nova.desk.front();
    let is = at(nova).filter(|_| nova.desk.over() == Lies::Nothing);
    let is = is.is_some_and(|(of, at)| front == if at == At::Over { View::Thing(of) } else { View::Inbox(of) });
    if is {
        shuts(nova);
    }
    is
}

fn goes(doc: &mut Document, stood: Stood, to: impl FnOnce(&mut Nova) -> Option<(ThingId, At)> + 'static) {
    if let Some(at) = small(doc) {
        forgets(doc, at);
    }
    hand(doc, move |n| {
        let Some((of, to)) = to(n) else { return };
        let keys = stood.keys;
        n.my::<Small>().stood.replace(Some(stood));
        stands(n, of, to, keys);
    });
}

/// The whole Inbox, with the letter that one reads.
fn whole(nova: &mut Nova) {
    // What one looks for goes along: the whole one has a field for it.
    change(nova, |page, _| (page.stays, page.finds) = (true, false));
    let of = at(nova).map(|it| it.0);
    nova.my::<Small>().over = None;
    nova.act(|d| {
        of.into_iter().for_each(|of| d.shut_tool(View::Inbox(of)));
        d.go(View::Control);
    });
}

/// After a press in it that drew something anew the keys are for it still, unless one writes there.
pub fn takes_keys(doc: &mut Document, _: &Nova) {
    if !writes(doc)
        && doc.focused().is_none_or(|it| doc.closest(it, ".sheet, .pop").is_none())
        && let Some(at) = small(doc)
    {
        doc.focus(at);
    }
}

/// The field or the line in it is gone, and the keys with it: they are for the rest again.
pub fn keeps_keys(doc: &mut Document, _: &Nova) {
    if doc.focused().is_none()
        && let Some(at) = small(doc)
    {
        doc.focus(at);
    }
}

/// Before each picture. The window got wider or narrower, or its session went. While one writes in it nothing jumps over.
pub fn turn(nova: &mut Nova) {
    let Some((of, is)) = at(nova) else { return };
    let gone = !nova.desk.has_tab(View::Thing(of));
    if is == At::Over && (gone || nova.desk.inbox_beside().is_some()) {
        nova.my::<Small>().over = None;
        return;
    }
    // What one looked for in the whole one has no sign here.
    let whole = nova.desk.front() == View::Control;
    if std::mem::replace(&mut nova.quiet::<Small>().whole, whole) && !whole {
        begins(nova);
    }
    let to = wants(nova);
    // To go would shut what lies over the window. At the side it stays also while it or something else fills the room.
    let waits = nova.desk.over() != Lies::Nothing || is == At::Side && (nova.large() || !in_sight(nova, of));
    if to == is || session(nova).is_none() || waits {
        return;
    }
    nova.later(move |doc, _| {
        if has_keys(doc) && writes(doc) && !looks(doc) {
            return;
        }
        let stood = Stood::of(doc);
        goes(doc, stood, move |n| (at(n) == Some((of, is))).then_some((of, to)));
    });
}

/// Into the box of the session beside it, as if one had pulled it there. Nothing is sent.
pub fn gives(nova: &mut Nova, is: table::Is) {
    let Some(of) = session(nova).filter(|it| gives::takes(nova, *it)) else { return };
    let all = table::pulled(nova, is);
    let Some(given) = Given::new(nova, all) else { return };
    nova.act(|d| d.go(View::Thing(of)));
    gives::lands(nova, &given.into(), To::Box(of));
}

/// From what one reads to the feed, which stands where it stood.
fn goes_back(nova: &mut Nova) {
    change(nova, |page, _| page.closes());
    nova.later(takes_keys);
}

fn is_read(doc: &Document) -> bool {
    small(doc).is_some_and(|at| part(doc, at, ".mail-reads").is_some())
}

/// The button for it at the side of a mouse.
pub fn by_mouse(doc: &mut Document, ev: &mut Event) {
    if ev.button == PointerButton::Back && is_read(doc) {
        ev.prevent();
        hand(doc, goes_back);
    }
}

/// Fingers that go to the right, as with the pages of a browser. Lifted before it was meant they change nothing.
pub fn by_fingers(doc: &mut Document, ev: &mut Event) {
    if ev.swipe == Some(SwipeDirection::Right) && is_read(doc) {
        ev.prevent();
        if ev.phase == ScrollPhase::Ended {
            hand(doc, goes_back);
        }
    }
}

/// The field for that stands in the head.
fn looks_for(nova: &Nova, page: &Page) -> bool {
    page.finds || !nova.desk.came().look.words.is_empty()
}

/// The way back stands there, and not at what one reads.
pub fn has_back(nova: &Nova, page: &Page) -> bool {
    session(nova).is_some() && (is_aside(nova) || !looks_for(nova, page))
}

/// What stands over its lines: what it is, how many, and the ways to its other places. While one reads it is
/// the way back.
pub fn head(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let over = at(nova).is_none_or(|it| it.1 == At::Over);
    let lines = table::lines(&nova.desk, page);
    // Its tab says already that it is the Inbox.
    let name = match nova.desk.came().look.worth {
        _ if over => nova_desk::words::CONTROL,
        true => came::IMPORTANT,
        false => came::EVERYTHING,
    };
    let key = crate::keys::here("Ctrl+0");
    // Over the box one reads on while one looks for something, and its field stays.
    let finds = looks_for(nova, page) && (over || !page.reading());
    let reads = page.reading() && !finds;
    let lists = !reads && !finds;
    ui!(retain doc, host => <div class="small-head">
        if finds { <div class="small-find">{|doc: &mut Document, at| came::field(doc, at, nova, page)}</div> }
        else if reads { <button id="inbox-back" class="act bare" title="Back, Escape" on:click={press(goes_back)}><i:{Icon::ArrowLeft}/><span>"Back"</span></button><span class="with-grows"></span> }
        else { <span class="small-name">{name}</span><span class="small-many digits">{lines.many().to_string()}</span> }
        if lines.new > 0 && !reads { <button id="came-new" class="act bare" role="status" on:click={press(|n| change(n, |page, _| page.held = None))}>{format!("{} new", lines.new)}</button> }
        if finds { <button class="icon" title="Leave the search, Escape" aria-label="Leave the search" on:click={press(came::leaves)}><i:x/></button> }
        if lists {
            <span class="with-grows"></span>
            <button id="inbox-find" class="icon" title="Search, /" aria-label="Search" on:click={press(came::searches)}><i:{Icon::Search}/></button>
        }
        if !reads { <div>{|doc: &mut Document, at| sifts::sign(doc, at, nova)}</div> }
        <button id="inbox-whole" class="icon" title={format!("Open the whole Inbox, {key}")} aria-label="Open the whole Inbox" on:click={press(whole)}><i:{Icon::Larger}/></button>
        if over { <button id="inbox-shut" class="icon" title="Close, Escape" aria-label="Close" on:click={press(shuts)}><i:x/></button> }
    </div>)
}

/// Something is laid out: what goes along from the other place, and whether one writes. While one does no line comes in.
pub fn fit(doc: &mut Document, nova: &Nova, host: NodeId) {
    if let Some(stood) = nova.see::<Small>().stood.take()
        && let Some(at) = part(doc, host, ".small")
    {
        stood.stands(doc, at);
    }
    let mut page = nova.see::<Mine>().0.borrow_mut();
    // What is still on its way there is not new.
    let looks = doc.focused().is_some_and(|it| doc.matches(it, came::FIELD));
    let writes = writes(doc) && !looks && (page.held.is_some() || nova.desk.is_all_looked());
    if page.held.is_some() != writes {
        if writes && has_keys(doc) {
            reveals(doc, host);
        }
        page.held = if writes { table::holds(&page) } else { None };
        if !writes {
            soon(doc, |n| n.changed(nova_desk::Show::Control));
        }
    }
}

/// What the keys and the pointer mean by the line that is chosen: the words to somebody that can be written here.
pub fn answers(nova: &mut Nova, is: table::Is) {
    if let of @ Some(_) = super::letter::of_line(&nova.desk, is) {
        super::letter::begins(nova, Begins::Answer, of);
    } else if let Some(id) = table::answered_here(&nova.desk, is) {
        table::shows_beside(nova, is);
        super::inbox::pressed(nova, &nova_desk::Press::Write(id));
    }
}

/// The glass over the box, which the talk has ready for it.
#[derive(Default)]
pub struct Over(Option<(NodeId, Control)>);

impl Area for Over {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let of = nova.see::<Small>().over.filter(|_| session(nova).is_some());
        let host = of.and_then(|of| doc.get_element_by_id(&host(of)));
        if let Some((was, _)) = self.0.take_if(|it| Some(it.0) != host)
            && doc.contains(was)
        {
            forgets(doc, was);
        }
        match (&mut self.0, host) {
            (Some((_, inside)), _) => inside.draw(doc, nova, news),
            (None, Some(at)) => {
                let mut inside = Control::small(at);
                inside.draw(doc, nova, &News::first());
                self.0 = Some((at, inside));
            }
            (None, None) => {}
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        self.0.as_mut().and_then(|it| it.1.beat(doc, nova))
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some((_, inside)) = self.0.as_mut().filter(|it| doc.is_attached(it.0)) {
            inside.fit(doc, nova);
        }
    }
}

/// Whether this row is with the session beside it.
pub fn has(nova: &Nova, of: nova_desk::notice::About) -> bool {
    nova.desk.is_with(of).is_some_and(|it| session(nova) == Some(it))
}

/// What it says then.
pub const HERE: &str = "In this session";
