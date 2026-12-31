//! What reaches the person while they are at something else in Nova: an agent asks, one is done, somebody waits for a word
//! of theirs. Each is a `Notice` on a card at the right with what one can do about it. It goes by itself, stays in the
//! Inbox, and never takes the keyboard. What is in front already calls nobody, and outside of Nova the system says it
//! (`alerts`).

use std::cell::{Cell, RefCell};

use nova_desk::notice::{About, Act, Notice, Reply};
use nova_desk::{Desk, Press, Show, View};
use nova_model::{DecisionId, Ms};
use stencil_ui::css::Property;
use stencil_ui::gfx::Rect;
use stencil_ui::input::{FieldIdentity, ScrollPhase};
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, Event, EventKind, ExitTransition, Flip, Key, NodeId, PointerButton, Sheet, sheet, ui};

use crate::areas::Area;
use crate::clock;
use crate::control::{came, inbox, table};
use crate::fresh;
use crate::marks;
use crate::moving;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{self, hand, press, soon, taken, typing};
use crate::rove::{LANDS, SLIDES};
use crate::start::Icon;

#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("calls.css");

/// Who had the pointer on it has so long to come back, in seconds.
const AFTER: f64 = 3.0;
/// So many at once. The others are a line under them.
const MOST: usize = 3;
/// Between two of them, and between them and a box that one writes in.
const GAP: f32 = 8.0;
const AIR: f32 = 12.0;
/// Where they stand from the top and from the right while no button of a pane is there.
const PLACE: [f32; 2] = [64.0, 20.0];
/// A button so near below their top moves them down. One further down ends them.
const NEAR: f32 = 48.0;
/// Nobody has read what came under the pointer this moment. And from one card to the next the pointer is gone so long.
const BLINK: f64 = 0.3;
/// Pushed so far to the right it goes.
const FAR: f32 = 72.0;

/// With when it came to be, so that the next question of a session is another one.
pub type What = (About, Ms);

#[derive(Clone, PartialEq)]
struct One {
    what: What,
    until: f64,
    /// It is over, and keeps its place while the pointer is on them: nothing moves under it.
    gone: bool,
}

#[derive(Default)]
pub struct Calls {
    /// What was there before calls nobody.
    begun: Option<Ms>,
    known: Vec<What>,
    all: Vec<One>,
    /// The pointer is on them.
    held: bool,
    /// When it left them.
    left: Option<f64>,
    /// The letter that is answered on its card, and the words so far. The card stays as long.
    writes: Option<(What, DecisionId, String)>,
    /// Something that one opened stands where they would be, so they wait for their time.
    covered: Cell<bool>,
    /// Since when each stands where it is. Nothing: the line under them.
    still: RefCell<Vec<(Option<What>, f64)>>,
}

/// Where a press on it leads.
fn leads(nova: &Nova, what: What) -> View {
    match what.0 {
        About::Need(need) => nova.desk.session_of(need).map_or(View::Control, |it| View::Thing(it.id)),
        About::Done(id) => View::Thing(id),
        About::Talk(_) => View::Control,
    }
}

fn in_front(nova: &Nova, what: What) -> bool {
    let to = leads(nova, what);
    let seen = |view: &View| match (view, to) {
        // A new tab lists what waits and what is done by itself.
        (View::New(new), View::Thing(id)) => fresh::shows(nova, *new, id),
<<<<<<< the-base
        // So does the list of those who help. While the talk of one of them covers it only that one is seen.
        (View::Helpers(of), View::Thing(id)) => {
            nova.desk.thing(id).is_some_and(|it| it.from == Some(*of))
                && nova.desk.looked_at(*of).is_none_or(|it| it == id)
        }
||||||| 993d694b1b
=======
        // So does the list of those who help, with its question in the line of who asks.
        (View::Helpers(of), View::Thing(id)) => nova.desk.thing(id).is_some_and(|it| it.from == Some(*of)),
>>>>>>> as-it-was
        _ => *view == to,
    };
    // The Inbox has all of it.
    nova.desk.front() == View::Control || nova.desk.tab().is_some_and(|tab| tab.views().iter().any(seen))
}

/// Before each picture. Gives when one of them goes by itself.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    if nova.small {
        return None;
    }
    let (now, clock, there) = (nova.desk.now(), nova.clock, nova.desk.tells());
    if nova.see::<Calls>().left.is_some_and(|left| clock >= left + BLINK) {
        let calls = nova.quiet::<Calls>();
        (calls.held, calls.left) = (false, None);
        calls.all.iter_mut().for_each(|it| it.until = it.until.max(clock + AFTER));
    }
    let calls = nova.see::<Calls>();
    let begun = calls.begun.unwrap_or(now);
    // One who is in another program finds them when they come back.
    let here = nova.desk.focused();
    let is_in = |all: &[What], it: What| all.iter().any(|one| Desk::is_same(*one, it));
    let new = |it: &&What| it.1 >= begun && !is_in(&calls.known, **it);
    let mut all: Vec<One> = calls.all.clone();
    if calls.covered.get() {
        all.iter_mut().for_each(|it| it.until = it.until.max(clock + AFTER));
    }
    // It stays as long as it is in the hand.
    all.iter_mut()
        .filter(|it| moving::has_in_hand(nova, it.what.0))
        .for_each(|it| it.until = it.until.max(clock + AFTER));
    let over = |it: &One| it.gone || !is_in(&there, it.what) || in_front(nova, it.what);
    let writes = calls.writes.clone().filter(|it| all.iter().any(|one| one.what == it.0 && !over(one)));
    if calls.held || writes.is_some() {
        all.iter_mut().for_each(|it| it.gone = over(it));
    } else {
        all.retain(|it| !over(it) && it.until > clock);
    }
    if all.iter().all(|it| it.gone) {
        all.clear();
    }
    let held = (calls.held || writes.is_some()) && !all.is_empty();
    // One that comes while the pointer is on them comes when it has gone.
    let waits: Vec<What> = if held { there.iter().filter(new).copied().collect() } else { vec![] };
    if here && !held && nova.desk.calls() {
        all.extend(
            there
                .iter()
                .filter(new)
                .filter(|it| nova.desk.comes_over(it.0, false) && !in_front(nova, **it))
                .filter_map(|it| Some(One { what: *it, until: clock + nova.desk.notice(it.0)?.stays(), gone: false })),
        );
    }
    let was = calls.all != all;
    let mut known =
        if here { there } else { calls.known.iter().copied().filter(|it| is_in(&there, *it)).collect::<Vec<_>>() };
    known.retain(|it| !waits.contains(it));
    // Only the pointer comes and goes. A card on which one writes waits for its words.
    let pointer = calls.held && held;
    let left = calls.left.filter(|_| pointer);
    let next = if held { left.map(|it| it + BLINK) } else { all.iter().map(|it| it.until).reduce(f64::min) };
    let still = calls.still.clone();
    let covered = calls.covered.clone();
    let calls = Calls { begun: Some(begun), known, all, held: pointer, left, writes, covered, still };
    // Only what changes a card is drawn.
    *(if was { nova.my::<Calls>() } else { nova.quiet::<Calls>() }) = calls;
    next
}

fn holds(nova: &mut Nova, held: bool) {
    let clock = nova.clock;
    let calls = nova.quiet::<Calls>();
    calls.held |= held;
    calls.left = (!held).then_some(clock);
}

/// Escape, while the keys are among them: the newest goes, and one types on where one was.
fn closes(nova: &mut Nova) {
    if let Some(what) = nova.see::<Calls>().all.iter().rfind(|it| !it.gone).map(|it| it.what) {
        goes(nova, what);
    }
    nova.focus_box();
}

fn goes(nova: &mut Nova, what: What) {
    nova.my::<Calls>().all.iter_mut().filter(|it| it.what == what).for_each(|it| (it.gone, it.until) = (true, 0.0));
}

/// A press counts only for what could be read: it stood still so long, whatever moved it.
fn read(nova: &Nova, what: Option<What>) -> bool {
    let calls = nova.see::<Calls>();
    what.is_none_or(|what| calls.all.iter().any(|it| it.what == what && !it.gone))
        && calls.still.borrow().iter().any(|it| it.0 == what && nova.clock - it.1 >= BLINK)
}

fn opens(nova: &mut Nova, what: What) {
    if read(nova, Some(what)) {
        let to = leads(nova, what);
        goes(nova, what);
        inbox::opens(nova, what.0, to);
    }
}

fn answers(nova: &mut Nova, what: What, it: &Reply) {
    if !read(nova, Some(what)) {
        return;
    }
    if let Act::Press(Press::Write(id)) = it.does {
        let (begins, _) = inbox::begins(nova, id);
        nova.my::<Calls>().writes = Some((what, id, begins));
        nova.focus_on(WORDS, None);
        return;
    }
    let to = leads(nova, what);
    if it.does == Act::Goes || !nova.desk.is_given_there(it) {
        goes(nova, what);
    }
    inbox::replies(nova, what.0, to, it);
}

/// What was written on the card goes out.
fn sends(nova: &mut Nova) {
    let Some((what, id, text)) = nova.see::<Calls>().writes.clone().filter(|it| !it.2.trim().is_empty()) else {
        return;
    };
    leaves(nova);
    if !inbox::sends_words(nova, id, &text) {
        // The Inbox says what is missing, or asks what it asks before the first one.
        goes(nova, what);
        inbox::opens(nova, what.0, View::Control);
    }
}

fn leaves(nova: &mut Nova) {
    nova.my::<Calls>().writes = None;
    nova.focus_box();
}

const WORDS: &str = "call-words";

fn key_of(it: &Reply, n: usize) -> String {
    match &it.does {
        Act::Press(does) => inbox::key_of(does, n),
        Act::Talk(_, nova_model::brain::DoTalk::Done) => "settle".into(),
        Act::Talk(..) | Act::Goes => "later".into(),
        Act::Open => "open".into(),
    }
}

fn sign(doc: &mut Document, at: NodeId, it: &Notice) -> NodeId {
    match it.came {
        Some(kind) => ui!(retain doc, at => <span><i:{came::picture(kind)}/></span>),
        None => marks::draw(doc, at, it.sign, Icon::Cell),
    }
}

fn draw(doc: &mut Document, at: NodeId, nova: &Nova, what: What, it: &Notice) -> NodeId {
    let heard = format!("Open: {}, {}", it.who, it.what);
    if it.answers.is_empty() {
        return ui!(retain doc, at => <button class="call-in call-open call-thin" aria-label={heard} on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |_| vec![what.0]) }} on:click={press::opens(move |n| opens(n, what)).or_there(move |n| table::goes_to(n, what.0))}>
            <span class="call-sign">{|doc: &mut Document, at| sign(doc, at, it)}</span><b class="call-who fades">{&it.who}</b><span class="call-line fades">{it.line()}</span>
        </button>);
    }
    let calls = nova.see::<Calls>();
    let writes = calls.writes.as_ref().filter(|one| one.0 == what);
    ui!(retain doc, at => <div class="call-in">
        <button class="call-in call-open" aria-label={heard} on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |_| vec![what.0]) }} on:click={press::opens(move |n| opens(n, what)).or_there(move |n| table::goes_to(n, what.0))}>
            <span class="call-head">
                <span class="call-sign">{|doc: &mut Document, at| sign(doc, at, it)}</span>
                <span class="call-who fades">{&it.who}</span>
                if !it.place.is_empty() { <span class="call-place fades">{&it.place}</span> }
                <span class="call-when digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span>
            </span>
            <span class="call-title">{&it.what}</span>
            if !it.more.is_empty() { <span class="call-about" class:runs={it.runs}>{&it.more}</span> }
            if !it.note.is_empty() { <span class="call-note">{&it.note}</span> }
        </button>
        if let Some((_, id, begins)) = writes {
            <div>{|doc: &mut Document, at| field(doc, at, nova, *id, begins)}</div>
        } else {
            <div class="call-acts">
                for (n, one) in it.answers.iter().enumerate(), key = key_of(one, n) {
                    <button class="act" class:main={one.main} class:call-later={n + 1 == it.answers.len()} data-does={key_of(one, n)} aria-label={format!("{}: {}", one.words, it.what)} on:click={{
                        let one = one.clone();
                        press(move |n| answers(n, what, &one))
                    }}>{&one.words}</button>
                }
            </div>
        }
    </div>)
}

/// The answer to a letter, on its card. Enter makes a new line, as in every letter.
fn field(doc: &mut Document, at: NodeId, nova: &Nova, id: DecisionId, begins: &str) -> NodeId {
    let fresh = doc.get_element_by_id(WORDS).is_none();
    let mut field = NodeId::default();
    let node = ui!(retain doc, at => <div class="call-field">
        <textarea ref={&mut field} id={WORDS} rows="2" placeholder="Your answer" aria-label="Your answer"
            on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| {
                if let Some(it) = &mut n.quiet::<Calls>().writes { it.2 = text; }
            })}
            on:keydown={|doc: &mut Document, ev: &mut Event| {
                match ev.key {
                    Some(Key::Enter) if ev.mods.primary => hand(doc, sends),
                    Some(Key::Escape) => hand(doc, leaves),
                    _ => return,
                }
                taken(ev);
            }}></textarea>
        <div class="call-acts">
            <button class="act main" data-does="send" on:click={press(sends)}>{inbox::begins(nova, id).1}</button>
            <button class="act call-later" data-does="not-now" on:click={press(leaves)}>"Not now"</button>
        </div>
    </div>);
    if fresh {
        doc.sync_input_value(field, FieldIdentity::Stable, begins);
    }
    node
}

/// How far a card is pushed to the right. Without an end: it was let go there, and nothing brings it back.
#[derive(Default)]
struct Pushed(f32);

fn pushes(doc: &mut Document, ev: &mut Event, card: NodeId, what: What) {
    let far = doc.state_mut::<Pushed>(card).map_or(0.0, |it| it.0);
    if far == 0.0 && ev.delta.x.abs() <= ev.delta.y.abs() {
        return;
    }
    taken(ev);
    if far.is_infinite() {
        return;
    }
    // One typed until now, and what goes by key does not move. This is a hand.
    let root = doc.root();
    doc.toggle_class(root, "by-key", false);
    let far = (far - ev.delta.x).max(0.0);
    let ends = matches!(ev.phase, ScrollPhase::Ended | ScrollPhase::Canceled) || ev.momentum != ScrollPhase::None;
    // A wheel without phases never says that it is let go.
    let lets = ends || ev.phase == ScrollPhase::None;
    if lets && far >= FAR {
        // It goes on to where it was pushed while it fades.
        lies(doc, card, far + FAR, false);
        doc.set_state(card, Pushed(f32::INFINITY));
        soon(doc, move |n| goes(n, what));
    } else {
        stands(doc, card, if ends { 0.0 } else { far });
    }
}

fn stands(doc: &mut Document, card: NodeId, far: f32) {
    if doc.state_mut::<Pushed>(card).is_some_and(|it| it.0.is_infinite()) {
        return;
    }
    doc.set_state(card, Pushed(far));
    lies(doc, card, far, far > 0.0);
}

/// `held`: it is where the fingers are, without a way there.
fn lies(doc: &mut Document, card: NodeId, far: f32, held: bool) {
    doc.toggle_class(card, "call-pushed", held);
    let to = format!("{}px 0", far / doc.current_zoom(card));
    let mut style = doc.style(card);
    _ = if far == 0.0 { style.clear(Property::Translate) } else { style.text(Property::Translate, &to) };
}

pub struct Cards {
    window: NodeId,
    at: Option<NodeId>,
    /// What each says, also of one that is over and keeps its place.
    says: Vec<(What, Notice)>,
    /// The nodes of those that are seen, and where they stood. Nothing: the line under them.
    nodes: Vec<(Option<What>, NodeId, [f32; 4])>,
    /// Every one that was told to whoever only hears it.
    heard: Vec<What>,
}

/// The key that leads to the Inbox, where each of them can be answered by key.
const KEY: &str = if cfg!(target_os = "macos") { "Cmd+0" } else { "Ctrl+0" };

/// What one has just opened, and with it every box that one writes in.
const OPENED: &str = ".sheet:not(.bye), .pop:not(.closing)";
/// In a window that is too low for a box the foot is what lies under them.
const BOXES: &str = ".box, .foot, textarea, .sheet:not(.bye), .pop:not(.closing)";
/// What one presses at the top of a pane.
const BUTTONS: &str = ".pane-head button, .page-bar button";
/// The row that says what the side of Nova shows. It stands further down, and they begin under it all the same.
const TABS: &str = ".side-tabs button";

impl Cards {
    pub fn new(window: NodeId) -> Self {
        Self { window, at: None, says: vec![], nodes: vec![], heard: vec![] }
    }

    /// They cover no button of a pane: they begin under those at its top, at the same right edge. Gives where the next ones
    /// begin, which are those of a pane below.
    fn stands_under_buttons(&self, doc: &mut Document, at: NodeId) -> f32 {
        let zoom = doc.current_zoom(at);
        let (wide, room) = (doc.rect(at).raw().w, doc.viewport.w);
        let mut there = |what: &str| -> Vec<_> {
            let all = doc.query_all(what).unwrap_or_default().into_iter().map(|it| doc.rect(it).raw());
            all.filter(|b| b.w > 0.0 && b.x < room && b.x + b.w > room - PLACE[1] * zoom - wide - GAP).collect()
        };
        let (tabs, mut all) = (there(TABS), there(BUTTONS));
        all.sort_by(|a, b| a.y.total_cmp(&b.y));
        let under = |b: &Rect| b.y + b.h + GAP * zoom;
        let (mut top, mut edge) = (tabs.iter().map(under).fold(PLACE[0] * zoom, f32::max), None::<f32>);
        let mut below = f32::INFINITY;
        for b in all {
            if b.y >= top + NEAR * zoom {
                below = b.y;
                break;
            }
            top = top.max(under(&b));
            // The end of a pane that stands further left is not theirs.
            if b.x + b.w > room - NEAR * zoom {
                edge = Some(edge.unwrap_or(0.0).max(b.x + b.w));
            }
        }
        let away = edge.map_or(PLACE[1] * zoom, |it| (room - it).max(0.0));
        for (what, far) in [(Property::Top, top), (Property::Right, away)] {
            _ = doc.style(at).text(what, &format!("{}px", far / zoom));
        }
        below
    }

    /// As many as there is room for over a box that one writes in, without a hole between them. The others are the line.
    /// None of them lies over what one has opened. Says whether one waits for that.
    fn fits(&self, doc: &mut Document) -> bool {
        let Some(at) = self.at else { return false };
        let below = self.stands_under_buttons(doc, at);
        let all = doc.rect(at).raw();
        let mut end = below.min(doc.viewport.h) - AIR;
        let mut covered = false;
        let boxes = doc.query_all(BOXES).unwrap_or_default();
        for it in boxes.into_iter().filter(|it| doc.inclusive_ancestors(*it).all(|up| up != at)).collect::<Vec<_>>() {
            let b = doc.rect(it).raw();
            if b.w > 0.0 && all.x < b.x + b.w + AIR && b.x < all.x + all.w + AIR && b.y + b.h > all.y {
                end = end.min(b.y - AIR);
                covered |= doc.matches(it, OPENED);
            }
        }
        let (mut under, mut seen) = (all.y, 0);
        let of = |what: bool| self.nodes.iter().filter(move |it| it.0.is_some() == what).map(|it| it.1);
        let line = of(false).next().map_or(0.0, |it| doc.rect(it).raw().h);
        for (n, node) in of(true).enumerate() {
            let high = doc.rect(node).raw().h;
            let last = n + 1 == self.says.len();
            // The first is seen where there is room for it alone. How many there are says the number at the Inbox, too.
            if under + high + if last || n == 0 { 0.0 } else { GAP + line } > end {
                break;
            }
            (under, seen) = (under + high + GAP, n + 1);
        }
        let shows = |doc: &mut Document, node, on: bool| {
            if doc.has_class(node, "call-far") == on {
                doc.toggle_class(node, "call-far", !on);
            }
        };
        of(true).enumerate().for_each(|(n, it)| shows(doc, it, n < seen));
        let more = self.says.len() - seen;
        for it in of(false) {
            shows(doc, it, more > 0 && under + line <= end);
            let words = format!("{more} more in the Inbox");
            if let Some(span) = doc.query_all_in(it, "span").unwrap_or_default().first().copied()
                && more > 0
                && doc.text_content(span) != words
            {
                doc.set_text(span, &words);
            }
        }
        // One that nobody sees keeps its time.
        more > 0 && (covered || seen == 0)
    }
}

impl Area for Cards {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Calls>() && !news.any(|show| matches!(show, Show::List | Show::Control | Show::Thing(_))) {
            return;
        }
        let calls = nova.see::<Calls>();
        // The newest is on top.
        let had = std::mem::take(&mut self.says);
        let of = |it: &One| {
            let was = || had.iter().find(|one| one.0 == it.what).map(|one| one.1.clone());
            Some((it.what, if it.gone { was() } else { nova.desk.notice(it.what.0).or_else(was) }?))
        };
        self.says = calls.all.iter().rev().filter_map(of).collect();
        // In the order that they have in every place.
        self.says.sort_by_key(|it| it.1.tells);
        let all = &self.says;
        let gone = |what: What| calls.all.iter().any(|it| it.what == what && it.gone);
        // Each is said once, when it comes, and not all of them again with every change.
        let new: Vec<_> = all.iter().filter(|it| !self.heard.contains(&it.0)).collect();
        let hears = (!new.is_empty())
            .then(|| new.iter().rev().map(|(_, it)| format!("{}, {}", it.who, it.what)).collect::<Vec<_>>().join(". "));
        self.heard = calls.all.iter().map(|it| it.what).collect();
        let node = ui!(retain doc, self.window =>
            <div class="call-all" role="group" aria-label={format!("What came. {KEY} shows it in the Inbox")} on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| holds(n, true))}
                on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| holds(n, false))}
                on:keydown={|doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::Escape) && !ev.is_prevented() { taken(ev); hand(doc, closes); }}>
                for (what, it) in all.iter().take(MOST), key = format!("{what:?}") {
                    <section class="glass call" class:thin={it.answers.is_empty()} class:call-gone={gone(*what)} aria-hidden={gone(*what).to_string()} exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| draw(doc, at, nova, *what, it)}</section>
                }
                if !all.is_empty() { <button class="glass act calls-more" on:click={press(|n| if read(n, None) { n.act(|d| d.go(View::Control)) })}><span></span></button> }
            </div>
        );
        // When one goes the others come up to its place, as everything that moves does.
        let cards = doc.query_all_in(node, ".call:not(.bye)").unwrap_or_default();
        for it in &cards {
            doc.set_flip(*it, Some(Flip::eased(SLIDES, LANDS).translate_only()));
        }
        for (card, what) in cards.iter().copied().zip(all.iter().map(|it| it.0)) {
            if doc.state_mut::<Pushed>(card).is_none() {
                doc.set_state(card, Pushed::default());
                doc.on_event(card, EventKind::Wheel, move |doc, ev| pushes(doc, ev, card, what));
                doc.on_event(card, EventKind::PointerLeave, move |doc, _| stands(doc, card, 0.0));
            }
        }
        let line = doc.query_all_in(node, ".calls-more").unwrap_or_default();
        let whats = all.iter().take(MOST).map(|it| Some(it.0)).zip(cards);
        let was = std::mem::take(&mut self.nodes);
        let stood = |node| was.iter().find(|it| it.1 == node).map_or([0.0; 4], |it| it.2);
        self.nodes = whats.chain(line.into_iter().map(|it| (None, it))).map(|(w, it)| (w, it, stood(it))).collect();
        self.at = Some(node);
        doc.show_top_layer(node, LayerTier::Tooltip, InputTrap::None);
        if let Some(words) = hears {
            ui!(retain doc, self.window => <p class="calls-heard" role="status">{words}</p>);
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let calls = nova.see::<Calls>();
        if calls.all.is_empty() {
            calls.still.borrow_mut().clear();
            return;
        }
        calls.covered.set(self.fits(doc));
        // It stands still when it has slid to its place.
        let mut still = calls.still.borrow_mut();
        still.retain(|it| self.nodes.iter().any(|one| one.0 == it.0));
        for (what, node, stood) in &mut self.nodes {
            let r = doc.rect(*node).raw();
            let now = [r.x, r.y, r.w, r.h];
            if *stood != now || still.iter().all(|it| it.0 != *what) {
                *stood = now;
                still.retain(|it| it.0 != *what);
                still.push((*what, nova.clock + SLIDES / 1_000.0));
            }
        }
        drop(still);
    }
}
