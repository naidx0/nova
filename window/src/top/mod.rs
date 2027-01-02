//! Top: the Inbox and Find, and Nova's face while the list with it is away. Then all tabs in one row, and behind the last the only plus there is. Pages of the browser
//! stand behind the one line of the window. How wide a tab is follows from how many there are, never from its name. A tab
//! only shows what goes on elsewhere: closing it ends nothing.

use std::collections::{HashMap, HashSet};

use nova_desk::{Bundle, Command, Hold, Onto, Open, Over, Show, Sign, Strip, TabId, View, words};
use nova_model::ThingId;
use stencil_kit::MenuItem;
use stencil_kit::components::MenuChild;
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, EventKind, ExitTransition, Key, NodeId, PointerButton, Sheet, sheet, ui};
use stencil_window::Host;

use crate::areas::Area;
use crate::clock;
use crate::float::Under;
use crate::glide::{self, SLIDES};
use crate::left::change::{self, Named};
use crate::left::edge::{self, Edge};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn_in, hand, item, press, soon, taken};
use crate::start::Icon;
use crate::talk::crew;
use crate::{float, left, marks, moving, pages, reach, rove, signs};

mod all;
#[cfg(test)]
mod all_tests;
pub mod bundles;
#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("top.css");

/// So wide is a tab while there is room, the one in front when there is little, and any other then. Behind each is a gap.
const FULL: f32 = 200.0;
const FRONT: f32 = 140.0;
const LEAST: f32 = 34.0;
/// No narrower than this is one that says its name: its sign and how that begins.
const NAMED: f32 = 72.0;
pub const GAP: f32 = 4.0;
/// What the list of those that do not fit takes, the line before the pages, and what stays free behind the plus.
const MORE: f32 = 48.0;
/// The menu of what was closed, behind the plus. Where a list of tabs stands it is in there.
const PLACE: f32 = 24.0;
/// The sweep beside it. It gives way before a tab does, and is a line in that list then.
const BROOM: f32 = 24.0;
pub const LINE: f32 = 13.0;
const HOLD: f32 = 12.0;
/// One that is narrower gives all of its room to its name, so it has no cross, and at last none for a name either.
const TIGHT: f32 = 100.0;
const TINY: f32 = 56.0;
/// What a name does not have of its tab: its picture and the air around both, and in front the cross.
const AROUND: f32 = 52.0;
const CLOSE: f32 = 36.0;
const CROSS: f32 = 28.0;
/// The same of the one in front where it is as narrow as that: its cross takes the place of its picture.
const CLOSE_FRONT: f32 = 38.0;

type SystemAction = fn(&mut Host);

/// The buttons of the window, where the system draws none.
const SYSTEM: [(&str, &str, &str, SystemAction); 3] = [
    ("minimize", "Minimize", "M0 5h10", Host::minimize),
    ("maximize", "Maximize", "M.5 .5h9v9h-9z", Host::toggle_maximized),
    ("close", "Close", "M0 0l10 10M10 0L0 10", crate::over::larges::cross),
];

#[cfg(test)]
thread_local! { pub static AS_ON_WINDOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// They take 138 of the row, so there a test can ask for them on a Mac as well.
fn has_buttons() -> bool {
    #[cfg(test)]
    if AS_ON_WINDOWS.get() {
        return true;
    }
    !cfg!(target_os = "macos")
}

/// One was closed with the pointer, and it is still over the strip: nothing there gets another width until it leaves, so
/// that the next one is closed with a press in the same place.
#[derive(Default)]
struct Closing(bool);

/// Where the strip was pressed last, and which tab is on its way there since that closed one. A hand that goes on pressing
/// means this one, also before it has arrived.
struct Pressed {
    at: Option<(f32, f32, PointerButton)>,
    comes: Option<TabId>,
}

/// So far a hand moves that presses the same again.
const STILL: f32 = 4.0;

/// The tabs that stand in the row, in their order, and how wide each will be. Whoever brings one there looks here where it
/// belongs, and not at tabs that still move.
#[derive(Clone, Default)]
pub struct Slots {
    pub tabs: Vec<(TabId, f32)>,
    /// The heads of the groups, each before the first tab that is in it.
    pub heads: Vec<(Bundle, f32)>,
}
/// What is in the hand has a place among them, and no tab has this number.
pub const HAND: TabId = 0;

pub struct Top {
    at: NodeId,
    /// How much room there is for tabs, and how wide each one is that stands there.
    room: f32,
    wide: Vec<(TabId, f32)>,
    /// How wide those behind are at least, whatever the one in front takes: what they say does not change with it.
    behind: f32,
    /// There is no room for names: each tab is only its sign, but for the one in front.
    signs: bool,
    /// What was closed has a menu of its own. It keeps its room before there is any: the first one that closes moves nothing.
    place: bool,
    /// The sweep has its place beside that, also before there is anything for it.
    broom: bool,
    /// In the small window every bit of room is for the names, and the sweep is a line in the list.
    small: bool,
    /// The one that comes under the pointer.
    comes: Option<TabId>,
    /// The hand let one go here, at the left of the window and the top. It goes on from there into its place.
    lands: Option<(f32, f32)>,
    /// What the heads of the groups take of the room.
    heads: f32,
    /// Where each thing in the row ends up, and how wide it is there. And how it goes there, since the row was drawn or the
    /// list at the left got another width.
    stood: HashMap<NodeId, (f32, f32)>,
    goes: Option<Goes>,
    /// The tabs of the row as it was drawn last, and that one came or went since it slid.
    open: HashSet<TabId>,
    /// What the page in front opened just now.
    beside: Vec<TabId>,
    /// The one in front, and its name.
    front: Option<(TabId, String)>,
    opens: bool,
    /// The places of the row in their order.
    slots: Vec<Slot>,
    list: (bool, bool),
    /// How long the whole name of each tab is, and that the row was drawn since they were looked over.
    names: HashMap<String, f32>,
    drawn: bool,
    /// Whoever stands in it.
    shown: HashSet<ThingId>,
}

/// The place of a tab, or of the head right before it. `stays`: it is no place of one that goes and is still seen there.
struct Slot {
    of: (Head, TabId),
    stays: bool,
}

type Head = bool;

/// What stands in the row now. Those that go keep their places among the others, or one would change sides with the next when
/// another goes too. Where something came in between or changed its place, all are counted anew.
fn slots(last: &mut Vec<Slot>, now: Vec<(Head, TabId)>, goes: bool) {
    let known: HashSet<_> = now.iter().copied().collect();
    let goes = goes || last.iter().any(|it| it.stays && !known.contains(&it.of));
    let stay = last.iter().filter(|it| known.contains(&it.of)).count();
    let same = last.iter().map(|it| it.of).filter(|it| known.contains(it)).eq(now.iter().take(stay).copied());
    let new = if goes && same { stay } else { 0 };
    if new == 0 {
        last.clear();
    }
    last.iter_mut().for_each(|it| it.stays = known.contains(&it.of));
    last.extend(now.into_iter().skip(new).map(|of| Slot { of, stays: true }));
}

/// What takes another place in the row is there at once, slides when no key did it, or slides also by key. A tab that comes or
/// goes slides also by key, for one looks where it went. Its page and the caret wait for nothing.
#[derive(Clone, Copy, PartialEq)]
enum Goes {
    AtOnce,
    ByHand,
    Always,
}

#[cfg(test)]
thread_local! { pub static DRAWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// How many of `count` tabs stand in a row, here and in the side of a session. `front` is what the one in front needs, `other`
/// what any other does, both with the gap behind them. The rest stands in a menu at the end, which takes `more`.
pub fn stand(room: f32, count: usize, front: f32, other: f32, more: f32) -> usize {
    if front + other * count.saturating_sub(1) as f32 <= room {
        return count;
    }
    (1 + ((room - more - front) / other).max(0.0) as usize).min(count)
}

/// How wide each of those that stand in the row gets, as in a browser: all alike, up to `most`. The one in front takes from the
/// others what it `needs` for its name and its cross, as long as they keep their `least`.
fn share(room: f32, count: usize, front: Option<(usize, f32)>, (least, most): (f32, f32)) -> Vec<f32> {
    let even = (room / count as f32 - GAP).clamp(least, most);
    let (first, others) = match front {
        Some((_, needs)) if count > 1 => {
            let others = (count - 1) as f32;
            let first = even.max(needs.min(room - GAP - others * (least + GAP))).max(FRONT);
            (first, even.min((room - first - GAP) / others - GAP))
        }
        _ => (even, even),
    };
    (0..count).map(|at| if front.is_some_and(|it| it.0 == at) { first } else { others }).collect()
}

#[cfg(test)]
thread_local! {
    /// How often the word was looked for that tells a name.
    pub static TOLD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A name with its short one, its first word and the one that tells it. To find that one goes through all words that say
/// nothing, so it is done once for each tab, and what is asked of all others only compares.
struct Said<'a> {
    name: &'a str,
    short: &'a str,
    first: &'a str,
    word: &'a str,
}

impl<'a> Said<'a> {
    fn new(name: &'a str, short: &'a str) -> Self {
        #[cfg(test)]
        TOLD.set(TOLD.get() + 1);
        let own = if has_site(name, short) { short } else { name };
        Self { name, short, first: first_word(short), word: nova_desk::one_word(own, short) }
    }

    /// What a tab can say, the longest first: the whole name, where the short one is its beginning all between them that ends
    /// with a word, the short one, and of that the first word.
    fn ways(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        let Self { name, short, word, .. } = *self;
        // Half of the name of a site says nothing, so what is about the page alone gets shorter.
        let own = if has_site(name, short) { short } else { name };
        let from = match own.strip_prefix(short) {
            // The short one of a page is all of its name. That gets shorter down to its first telling word.
            Some("") => own.find(word).map_or(own.len(), |at| at + word.len()),
            Some(_) => short.len(),
            None => own.len(),
        };
        let ends = own[from..].char_indices().rev().filter(|(_, c)| *c == ' ').map(move |(at, _)| &own[..from + at]);
        // Nor does a name end with a dash.
        let tells = |last: &str| last.contains(char::is_alphanumeric) && !nova_model::is_small(last);
        let told = move |it: &&str| it.rsplit(' ').next().is_some_and(tells);
        std::iter::once(name).chain((own != name).then_some(own)).chain(ends.filter(told)).chain([short]).chain([word])
    }

    /// The name from the word on in which it differs from all that begin to be read like it. None when no other does, or when
    /// it has nothing more to say.
    fn from_there(&self, all: &[Said]) -> Option<Said<'a>> {
        let alike = |it: &&Said| it.name != self.name && (it.first == self.first || it.word == self.word);
        let same = |it: &Said| -> usize {
            let both = self.name.split_inclusive(' ').zip(it.name.split_inclusive(' '));
            both.take_while(|(a, b)| a.trim_end() == b.trim_end()).map(|(a, _)| a.len()).sum()
        };
        let mut rest = &self.name[all.iter().filter(alike).map(same).max()?..];
        while let Some((_, more)) = rest.split_once(' ').filter(|it| nova_model::is_small(it.0)) {
            rest = more;
        }
        if rest.is_empty() {
            return None;
        }
        let word = first_word(rest);
        // A number tells which one it is, and the last word before it that is neither small nor a dash tells what.
        let at = self.name.len() - rest.len();
        let tells = |it: &str| it.contains(char::is_alphabetic) && !nova_model::is_small(it);
        let back = self.name[..at].split_inclusive(' ').rev().scan(at, |from, it| {
            *from -= it.len();
            Some((*from, it.trim_end()))
        });
        let before = back.filter(|it| tells(it.1)).map(|it| it.0).next();
        let Some(before) = before.filter(|_| !word.contains(char::is_alphabetic)) else {
            return Some(Said::new(rest, word));
        };
        let (name, short) = (&self.name[before..], &self.name[before..at + word.len()]);
        Some(Said { name, short, first: first_word(short), word })
    }
}

/// Beside the short name of a page stands that of its site, and a dash between them.
fn has_site(name: &str, short: &str) -> bool {
    let is_dash = |it: Option<&str>| it.is_some_and(|it| !it.contains(char::is_alphanumeric));
    let behind = name.strip_prefix(short).filter(|it| it.starts_with(' '));
    let before = name.strip_suffix(short).filter(|it| it.ends_with(' '));
    is_dash(behind.and_then(|it| it.split_whitespace().next()))
        || is_dash(before.and_then(|it| it.split_whitespace().next_back()))
}

fn first_word(name: &str) -> &str {
    name.split(' ').next().unwrap_or(name)
}

fn said<'a>(tabs: impl IntoIterator<Item = &'a Open<'a>>) -> Vec<Said<'a>> {
    tabs.into_iter().map(|it| Said::new(it.look.name, &it.short)).collect()
}

impl Top {
    pub fn new(at: NodeId) -> Self {
        Self {
            at,
            room: 0.0,
            wide: vec![],
            behind: NAMED,
            signs: false,
            place: false,
            broom: false,
            small: false,
            comes: None,
            lands: None,
            heads: 0.0,
            stood: HashMap::new(),
            goes: None,
            open: HashSet::new(),
            beside: vec![],
            front: None,
            slots: vec![],
            opens: false,
            list: (false, false),
            names: HashMap::new(),
            drawn: false,
            shown: HashSet::new(),
        }
    }

    /// How wide each tab is now. None are those that stand in the list.
    fn row(&mut self, tabs: &[Open], closing: bool, hand: moving::Row) -> Vec<Option<f32>> {
        let sides = tabs.first().map(|it| it.strip) != tabs.last().map(|it| it.strip);
        let room = self.room - self.heads - if sides { LINE } else { 0.0 };
        if closing && hand == moving::Row::default() {
            self.holds(tabs, room, tabs.iter().position(|it| it.here));
        } else {
            // Without the one that is in the hand, and with a place for it where it would stand.
            let mut all: Vec<_> = tabs.iter().map(|it| it.id).filter(|it| hand.lifted != Some(*it)).collect();
            if let Some(before) = hand.gap {
                all.insert(all.iter().position(|it| Some(*it) == before).unwrap_or(all.len()), HAND);
            }
            let count = all.len();
            let here = tabs.iter().find(|it| it.here).map(|it| it.id);
            let front = all.iter().position(|it| if hand.gap.is_some() { *it == HAND } else { Some(*it) == here });
            // As much of its name as a tab can say that stands alone.
            let first = tabs.iter().find(|it| hand.lifted.map_or(it.here, |id| id == it.id));
            let needs = |it: &Open| {
                let long = Said::new(it.look.name, &it.short)
                    .ways()
                    .filter_map(|it| self.names.get(it))
                    .map(|it| it.ceil() + AROUND + CROSS)
                    .find(|it| *it <= FULL);
                long.unwrap_or(FRONT).max(FRONT)
            };
            // The same for whichever is in front: whoever goes from tab to tab changes nothing about which stand here.
            let mut shown = stand(room, all.len(), FRONT + GAP, NAMED + GAP, MORE);
            // The one in front says its name also where it is the only one that has room. Signs alone only where not even that is.
            self.signs = all.len() > 1 && room - MORE < NAMED + GAP;
            if self.signs {
                shown = stand(room, all.len(), LEAST + GAP, LEAST + GAP, MORE);
            }
            // Those that stood here stay, and the last of them gives way to the one in front, and to what that one just opened.
            let front = front.map(|at| all[at]);
            let mut stays: Vec<_> = all.clone();
            let stood = |id: &TabId| self.wide.iter().any(|it| it.0 == *id);
            stays.sort_by_key(|id| (front != Some(*id), !self.beside.contains(id), !stood(id)));
            stays.truncate(shown);
            all.retain(|id| stays.contains(id));
            let front = all.iter().position(|id| front == Some(*id)).filter(|_| !self.signs);
            let front = front.map(|at| (at, first.map_or(FRONT, needs)));
            // Those behind give a little of their room for it, so that it is there however many stand here.
            let least = ((room - PLACE - FRONT - GAP) / count.saturating_sub(1).max(1) as f32 - GAP).min(NAMED);
            self.place =
                shown == count && (!self.signs || stand(room - PLACE, count, LEAST + GAP, LEAST + GAP, MORE) == count);
            let least = if self.place { least } else { NAMED };
            // What stands behind the tabs without it, and whether as many have room with it.
            let behind = if shown < count { MORE } else { PLACE };
            let (one, wide) = if self.signs { (LEAST + GAP, LEAST + GAP) } else { (FRONT + GAP, NAMED + GAP) };
            self.broom = !self.small
                && (shown < count || self.place)
                && one + shown.saturating_sub(1) as f32 * wide + behind + BROOM <= room;
            let size = if self.signs { (LEAST, LEAST) } else { (least, FULL) };
            let room =
                room - if shown < count {
                    MORE
                } else if self.place {
                    PLACE
                } else {
                    0.0
                } - if self.broom { BROOM } else { 0.0 };
            self.behind = share(room, shown, Some((0, FULL)), size).last().copied().unwrap_or(NAMED);
            let row = share(room, shown, front, size);
            self.wide = all.into_iter().zip(row).collect();
            self.comes = None;
        }
        tabs.iter().map(|tab| self.wide.iter().find(|it| it.0 == tab.id).map(|it| it.1)).collect()
    }

    /// The one that comes under the pointer is as wide as the one that went, so its cross is where that was. No other
    /// changes, and where room is left at the end the next ones come out of the list.
    fn holds(&mut self, tabs: &[Open], room: f32, front: Option<usize>) {
        while let Some(at) = self.wide.iter().position(|it| tabs.iter().all(|tab| tab.id != it.0)) {
            let (_, was) = self.wide.remove(at);
            if let Some(next) = self.wide.get_mut(at) {
                next.1 = was;
                self.comes = Some(next.0);
                continue;
            }
            // It was the last one: out of the list comes the one that is in front now, or the next.
            let ends = self.wide.last().and_then(|it| tabs.iter().position(|tab| tab.id == it.0));
            let waits = ends.map_or(0, |at| at + 1)..tabs.len();
            if let Some(at) = front.filter(|it| waits.contains(it)).or_else(|| waits.clone().next()) {
                self.wide.push((tabs[at].id, was));
                self.comes = Some(tabs[at].id);
                continue;
            }
            // Nothing is left there: those before it take its room, and the cross of the one before comes there.
            let all: f32 = self.wide.iter().map(|it| it.1 + GAP).sum::<f32>() + was + GAP;
            let row = share(all, self.wide.len(), self.wide.len().checked_sub(1).map(|it| (it, FRONT)), (LEAST, FULL));
            self.wide.iter_mut().zip(row).for_each(|(it, wide)| it.1 = wide);
            self.comes = self.wide.last().map(|it| it.0);
        }
        let hidden = tabs.len() > self.wide.len();
        let least = if self.signs { LEAST } else { NAMED };
        let mut left = room
            - self.wide.iter().map(|it| it.1 + GAP).sum::<f32>()
            - if hidden {
                MORE
            } else if self.place {
                PLACE
            } else {
                0.0
            }
            - if self.broom { BROOM } else { 0.0 };
        for (at, tab) in tabs.iter().enumerate() {
            let there = self.wide.iter().any(|it| it.0 == tab.id);
            if !there && front == Some(at) && left < least + GAP {
                left += self.wide.pop().map_or(0.0, |it| it.1 + GAP);
            }
            if !there && left + 0.5 >= least + GAP {
                let wide = (left - GAP).min(if self.signs { LEAST } else { FULL });
                self.wide.push((tab.id, wide));
                left -= wide + GAP;
            }
        }
        self.wide.sort_by_key(|it| tabs.iter().position(|tab| tab.id == it.0));
    }
}

impl Area for Top {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::List | Show::Tabs | Show::Control | Show::Found);
        if !(news.any(about)
            || news.about(&nova.desk, &self.shown)
            || news.own::<left::Mine>()
            || news.own::<Closing>()
            || news.own::<Heard>()
            || news.own::<moving::Row>()
            || news.own::<pages::Web>()
            || float::changed(news))
        {
            return;
        }
        // What was let go stands where the gap was: nothing else moves. And the first picture stands, however often the row
        // is drawn before it.
        if news.own::<moving::Landed>() {
            self.lands = nova.see::<moving::Landed>().0;
        }
        self.paint(doc, nova, self.room > 0.0 && self.lands.is_none());
    }

    /// Now it is known how much room there is. What stands in it does not change that.
    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        // By their names: to look for them would cost more the more there is in the window.
        let wide =
            |doc: &mut Document, id| doc.get_element_by_id(id).map_or(0.0, |it| doc.rect(it).raw().w / nova.larger());
        let more = if doc.get_element_by_id("more-tabs").is_some() { MORE } else { 0.0 };
        let room =
            wide(doc, "tabs") + wide(doc, "hold") + wide(doc, "closed-place") + wide(doc, "sweep-place") - HOLD + more;
        // The list at the left got slim or whole, or went, also by key: the row goes with the panes. Else a hand pulls the
        // window or the list, and the tabs are where it is.
        let list = (nova.slim(), nova.large());
        let sides = std::mem::replace(&mut self.list, list) != list && !nova.narrow && !crate::grip::held(doc);
        if (room - self.room).abs() > 0.5 {
            let sides = sides && self.room > 0.0;
            self.room = room;
            self.paint(doc, nova, sides);
        }
        if std::mem::take(&mut self.drawn) && self.measures(doc, nova) {
            let moves = doc.get_element_by_id("tabs").is_some_and(|it| doc.has_class(it, "moves"));
            self.paint(doc, nova, moves);
        }
        if let Some(from) = self.lands.take()
            && let Some(place) = drawn_in(doc, self.at, ".tab-place.front")
        {
            self.goes = None;
            self.stood = self.stands(doc);
            let by = from.0 - doc.offset_in(place, doc.root()).x;
            // It began to fade when it was lifted.
            glide::stays(doc, place);
            if let Some(tab) = doc.query_all_in(place, ".tab").ok().and_then(|it| it.first().copied()) {
                glide::rests(doc, tab);
            }
            glide::forgets(doc, place);
            glide::goes(doc, place, Vec2::new(by, 0.0), SLIDES);
        }
        if sides {
            self.goes = Some(Goes::Always);
        }
        self.slides(doc);
    }
}

/// The Inbox and Find.
pub fn places(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (waits, sign) = (nova.desk.needs_me(), nova.desk.sign_of_all());
    let control = match waits {
        0 => words::CONTROL.into(),
        1 => format!("{}, 1 needs you", words::CONTROL),
        n => format!("{}, {n} need you", words::CONTROL),
    };
    ui!(retain doc, at =>
        <div class="places">
            if nova.narrow {
                <button id="fold" class="place" aria-haspopup="dialog" title={left::OVER} aria-label={marks::listed(&[left::OVER, words::sign(sign)])} on:click={press(left::come)}>
                    <i:sidebar/>
                    if sign != Sign::None { <span class="fold-sign">{|doc: &mut Document, at| marks::draw(doc, at, sign, Icon::Cell)}</span> }
                </button>
            }
            <button id="control" class="place" class:on={nova.desk.front() == View::Control} title={control.clone()} aria-label={control}
                on:click={press(|n| n.act(|d| d.go(View::Control)))}>
                <i:inbox/>
                if waits > 0 { <span class="many digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &words::few(waits))}</span> }
            </button>
            if nova.narrow || nova.large() {
                <button id="nova" class="place" class:on={reach::is_here(nova)} title="Nova" aria-label="Nova"
                    on:click={press(reach::come)}>
                    {|doc: &mut Document, at| signs::nova(doc, at, nova, 20)}
                </button>
            }
            <button id="find" class="place" class:on={nova.desk.over() == Over::Find} title={words::FIND} aria-label={words::FIND}
                on:click={press(|n| n.act(|d| d.run(Command::Find)))}>
                <i:search/>
            </button>
        </div>
    )
}

impl Top {
    /// What stands in the row now or is on its way out of it, and what stands behind the tabs: each where it ends up.
    fn stands(&self, doc: &mut Document) -> HashMap<NodeId, (f32, f32)> {
        let Some(strip) = doc.get_element_by_id("tabs") else { return HashMap::new() };
        // Everything has its place before it is looked at.
        doc.rect(strip);
        let root = doc.root();
        let behind =
            ["more-tabs", "new-tab", "closed-place", "sweep-place"].iter().filter_map(|id| doc.get_element_by_id(id));
        let behind = behind
            .chain(drawn_in(doc, self.at, ".anyone"))
            .chain(drawn_in(doc, self.at, ".out-plays"))
            .map(|it| (it, (doc.offset_in(it, root).x, 0.0)));
        let mut stood: HashMap<_, _> = behind.collect();
        for place in doc.query_all_in(strip, ".tab-place, .bundle-place").unwrap_or_default() {
            let at = doc.offset_in(place, root).x;
            let gives = doc.node(place).style().computed.var("--gives").and_then(|it| it.trim().parse::<f32>().ok());
            let gives = gives.unwrap_or(0.0) * doc.current_zoom(place);
            let its = doc.query_all_in(place, ".tab, .bundle").ok().and_then(|it| it.first().copied());
            let first = its.map_or(0.0, |it| doc.offset_in(it, place).x);
            let gap = GAP * doc.current_zoom(place);
            // One that goes ends where its gap begins, so that the gap to the next is the same all the way.
            stood.insert(place, (at + gives, doc.box_size(place).w - first - gap));
        }
        stood
    }

    /// All that takes another place in the row goes there in one movement: each from where one saw it, with the edge that it
    /// had. Everything is laid out once, for its end.
    fn slides(&mut self, doc: &mut Document) {
        let Some(goes) = self.goes.take() else { return };
        let opens = std::mem::take(&mut self.opens);
        let now = self.stands(doc);
        let was = std::mem::replace(&mut self.stood, now.clone());
        let by_key = doc.has_class(doc.root(), "by-key");
        for place in now.keys().filter(|it| !doc.has_class(**it, "bye")).copied().collect::<Vec<_>>() {
            glide::stays(doc, place);
        }
        // By key nothing sets out, but while the row is on its way all go on together, or some would jump over the others.
        let on = now.keys().any(|it| glide::goes_there(doc, *it));
        let slides = !crate::pace::at_once(doc)
            && !was.is_empty()
            && (goes == Goes::Always || goes == Goes::ByHand && (!by_key || opens || on));
        let inside = |doc: &Document, place: NodeId, what: &str| {
            doc.query_all_in(place, what).ok().and_then(|it| it.first().copied())
        };
        if !slides {
            // Only drawn anew, as when one types or an agent goes on: what has the same end as before goes on to it.
            for it in now.iter().filter(|it| goes == Goes::AtOnce || was.get(it.0) != Some(it.1)).map(|it| it.0) {
                glide::rests(doc, *it);
                inside(doc, *it, ".tab, .bundle").into_iter().for_each(|it| glide::rests(doc, it));
            }
            return;
        }
        if was == now {
            return;
        }
        // Where one sees each at this moment. What is new comes out of the end of the one before it.
        let gap = GAP * doc.get_element_by_id("tabs").map_or(1.0, |it| doc.current_zoom(it));
        let mut row: Vec<_> = now.iter().map(|(node, it)| (*node, *it)).collect();
        row.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
        // The list gets whole: its two buttons come out from under the row, as it does itself from under the panes.
        let first = row.first().and_then(|(it, (x, _))| Some(x - was.get(it)?.0 - glide::off(doc, *it).x));
        if let Some(by) = first.filter(|by| goes == Goes::Always && *by > 0.0)
            && let Some(places) = drawn_in(doc, self.at, ".places")
        {
            glide::cuts(doc, places, [by, 0.0], SLIDES);
            glide::waits(doc, places);
        }
        let mut end = None;
        for (place, (x, wide)) in row {
            let its = inside(doc, place, ".tab, .bundle");
            let first = its.map_or(0.0, |it| doc.offset_in(it, place).x);
            let seen = was.get(&place).map(|it| {
                let wide = its.map_or(0.0, |its| glide::shown(doc, its, it.1));
                (it.0 + glide::off(doc, place).x, wide)
            });
            let (from, had) = seen.unwrap_or((end.unwrap_or(x), -first - gap));
            // What stands behind the tabs and is new is there.
            let from = if its.is_none() && seen.is_none() { x } else { from };
            if its.is_some() {
                end = Some(from + first + had + gap);
            }
            // Drawn anew while it is on its way to the same place: it goes on by its own clock, or it never arrived.
            let stood = was.get(&place);
            if stood == Some(&(x, wide)) {
                continue;
            }
            if stood.is_none_or(|it| it.0 != x) {
                glide::forgets(doc, place);
                glide::goes(doc, place, Vec2::new(from - x, 0.0), SLIDES);
            }
            // One that goes already keeps its edge, which ends with its fading.
            let its = its.filter(|_| !glide::fading(doc, place));
            // In the hand it has the class all the while, and fades when it is lifted.
            if had > wide + 0.5 && doc.has_class(place, "bye") {
                glide::fades(doc, place, SLIDES);
            }
            glide::waits(doc, place);
            if let Some(its) = its {
                glide::ends(doc, its, [had, wide], SLIDES);
                glide::waits(doc, its);
                if let Some(line) = inside(doc, place, ".bundle-hue") {
                    glide::cuts(doc, line, [wide - had, 0.0], SLIDES);
                    glide::waits(doc, line);
                }
            }
        }
    }

    /// How long the names are that it does not know yet, all of them laid side by side in one layout. Those of tabs that
    /// are gone it forgets then. True when there was one.
    fn measures(&mut self, doc: &mut Document, nova: &Nova) -> bool {
        let tabs = nova.desk.tabs();
        let groups = nova.desk.bundles();
        let said = said(&tabs);
        // Each as it will be read: from the middle of a name on it begins with a large letter.
        let mut all: HashMap<&str, bool> = HashMap::new();
        for it in &said {
            it.ways().for_each(|way| *all.entry(way).or_default() |= !it.name.starts_with(way));
            it.from_there(&said).into_iter().flat_map(|it| it.ways()).for_each(|way| _ = all.insert(way, true));
        }
        groups.iter().for_each(|it| _ = all.entry(&it.name).or_default());
        if all.keys().all(|it| self.names.contains_key(*it)) {
            return false;
        }
        let Some(ruler) = drawn_in(doc, self.at, ".ruler") else { return false };
        self.names.retain(|name, _| all.contains_key(&**name));
        let new: Vec<_> = all.into_iter().filter(|it| !self.names.contains_key(it.0)).collect();
        ui!(retain doc, ruler => <span class="rules">for (n, name) in new.iter().enumerate(), key = n { <span>{if name.1 { nova_model::begins_large(name.0) } else { name.0.to_owned() }}</span> }</span>);
        for ((name, _), node) in new.into_iter().zip(doc.query_all_in(ruler, ".rules > span").unwrap_or_default()) {
            self.names.insert(name.to_owned(), doc.rect(node).raw().w / nova.larger());
        }
        true
    }

    /// `moves`: what comes, goes or gets another width does so in one movement, and else at once.
    fn paint(&mut self, doc: &mut Document, nova: &Nova, moves: bool) {
        self.drawn = true;
        self.goes = Some(if moves { Goes::ByHand } else { Goes::AtOnce });
        #[cfg(test)]
        DRAWS.set(DRAWS.get() + 1);
        let tabs = nova.desk.tabs();
        let ids = tabs.iter().map(|it| it.id).collect();
        self.beside =
            tabs.iter().map(|it| it.id).filter(|it| !self.open.contains(it) && nova.desk.is_opened_here(*it)).collect();
        // A name that comes by itself is no key that was pressed.
        let front = tabs.iter().find(|it| it.here).map(|it| (it.id, it.look.name.to_string()));
        let named = front.as_ref().zip(self.front.as_ref()).is_some_and(|(now, was)| now.0 == was.0 && now.1 != was.1);
        self.front = front;
        self.opens |= moves && (self.open != ids || named);
        self.open = ids;
        // Which one of all each is, also of those that stand in the list.
        let number: HashMap<_, _> = (1..).zip(&tabs).map(|(at, it)| (it.id, [at, tabs.len()])).collect();
        let opens = self.opens;
        let all = tabs.iter().flat_map(|tab| tab.inside.iter().chain([&tab.main])).filter_map(|it| it.thing());
        self.shown = all.chain(nova.desk.nova()).collect();
        let heads = bundles::heads(nova, &tabs, &self.names, self.room);
        self.heads = bundles::room(&heads);
        // Each has its place in the row, a head right before the first of its group.
        let headed = |id| heads.iter().any(|it| it.first == id);
        let now = tabs.iter().flat_map(|it| headed(it.id).then_some((true, it.id)).into_iter().chain([(false, it.id)]));
        let goes = doc.query_all_in(self.at, ".tab-place.bye, .bundle-place.bye").is_ok_and(|it| !it.is_empty());
        slots(&mut self.slots, now.collect(), goes);
        let stand: HashMap<_, _> = self.slots.iter().enumerate().map(|(at, it)| (it.of, at)).collect();
        let first_page = tabs.iter().find(|it| it.strip == Strip::Browser).map(|it| it.id);
        let (away, tabs): (Vec<_>, Vec<_>) = tabs.into_iter().partition(|it| nova.desk.is_away(it.id));
        let stands_all = tabs.len() + away.len() > 1 || nova.desk.has_closed_tabs();
        // One alone has its cross.
        let goes = sweeps(nova);
        let closing = nova.see::<Closing>().0;
        let hand = *nova.see::<moving::Row>();
        self.small = nova.narrow;
        let row = self.row(&tabs, closing, hand);
        // One in the hand keeps its node, which has the pointer.
        let shown = || {
            tabs.iter()
                .zip(&row)
                .filter_map(|(tab, wide)| Some((tab, wide.or((hand.lifted == Some(tab.id)).then_some(0.0))?)))
        };
        // It stands before the first page, when there is something on both sides of it.
        let parts = shown().skip_while(|it| it.0.strip == Strip::Agent).map(|it| it.0.id).next();
        let parts = parts.filter(|it| shown().next().is_some_and(|first| first.0.id != *it));
        // The head of a group stands before its first page, so it has the line.
        let headed = |head: &bundles::Head| parts.is_some() && first_page == Some(head.first);
        let parts = parts.filter(|_| !heads.iter().any(headed));
        let hidden: Vec<_> =
            tabs.iter().zip(&row).filter(|it| it.1.is_none() && hand.lifted != Some(it.0.id)).map(|it| it.0).collect();
        let plays: Vec<_> = hidden.iter().filter_map(|it| plays(nova, it)).collect();
        // What stands behind the gap gives way by itself, so that nothing else moves when the gap goes on.
        let gap = self.wide.iter().position(|it| it.0 == HAND);
        let wide = gap.map_or(0.0, |at| self.wide[at].1 + GAP);
        let behind = self.behind - if self.behind < TIGHT { CLOSE } else { AROUND };
        let fits_behind = |it: &&str| self.names.get(*it).is_none_or(|wide| *wide <= behind);
        // What one reads of it behind another: where nothing fits the one word that tells it, which then fades at its end.
        let as_read = |it: &Said| it.ways().find(fits_behind).unwrap_or(it.word).to_owned();
        // Those of a folded group count as well: to fold it gives no other tab another name.
        let said = said(tabs.iter().chain(&away));
        let place: HashMap<_, _> = tabs.iter().enumerate().map(|(at, tab)| (tab.id, at)).collect();
        let reads: Vec<_> = shown().map(|(tab, _)| (tab.look.name, as_read(&said[place[&tab.id]]))).collect();
        // As much of its name as fits. All have one, or only the one in front.
        let called = |tab: &Open, wide: f32| {
            let room = wide
                - match (wide < TIGHT, tab.here) {
                    (true, true) => CLOSE_FRONT,
                    (true, false) => CLOSE,
                    (false, here) => AROUND + if here { CROSS } else { 0.0 },
                };
            // A press on it takes no word away. The cross lies over the end of what it said behind the others.
            let room = if tab.here { room.max(behind) } else { room };
            let fits = |it: &&str| self.names.get(*it).is_none_or(|wide| *wide <= room);
            if self.signs && !tab.here {
                return String::new();
            }
            let its = &said[place[&tab.id]];
            let says = its.ways().find(fits);
            // Where another one behind would be read the same, each begins with the word in which they differ. The one in front
            // has more room, and mostly says more than that by itself.
            let read = as_read(its);
            if (!tab.here || says.unwrap_or(&read) == read)
                && reads.iter().any(|(name, other)| *name != tab.look.name && *other == read)
                && let Some(rest) = its.from_there(&said)
            {
                return rest
                    .ways()
                    .find(|it| if tab.here { fits(it) } else { fits_behind(it) })
                    .unwrap_or(rest.short)
                    .to_owned();
            }
            says.unwrap_or(its.word).to_owned()
        };
        let called = |tab: &Open, wide: f32| {
            let says = called(tab, wide);
            if tab.look.name.starts_with(&says) { says } else { nova_model::begins_large(&says) }
        };
        // What is let go before a group stands before its head, and what goes into it behind that.
        let pushed = |head: &bundles::Head| {
            let Some(before) = hand.gap.flatten() else { return false };
            if nova.desk.bundle_in(before).as_ref() == Some(&head.it) {
                return hand.joins.is_none();
            }
            stand.get(&(false, before)).is_some_and(|gap| stand[&(false, head.first)] >= *gap)
        };
        let gives = |id| if gap.is_some_and(|at| self.wide[at..].iter().any(|it| it.0 == id)) { wide } else { 0.0 };
        ui!(retain doc, self.at =>
            <header retain="fragment" class="top"
                on:pointerenter={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::Tabs, true)}
                on:pointerleave={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::Tabs, false)}>
                // In the slim list they stand on top of its column.
                if nova.slim() { <div class="places"></div> } else { {|doc: &mut Document, at| places(doc, at, nova)} }
                <div id="tabs" class="tabs" class:moves={moves} class:opens={opens} class:held={hand != moving::Row::default()} style:--gap={wide} role="tablist" aria-label="Tabs"
                    on:keydown={|doc: &mut Document, ev: &mut Event| _ = rove::along(doc, ev, ev.current, ".tab, .bundle", [&[Key::Left], &[Key::Right]])}
                    on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| if n.see::<Closing>().0 { n.my::<Closing>().0 = false })}>
                    for (head, at) in heads.iter().map(|it| (it, stand[&(true, it.first)])), key = head.first {
                        <div class="bundle-place" class:parts={headed(head)} style:--at={at * 2 + 1} style:--was={at * 2} style:--wide={head.wide}
                            style:--gives={if pushed(head) { wide } else { 0.0 }} style:--hue={&*bundles::hue(&head.it)} exit={ExitTransition::class("bye")}>
                            {|doc: &mut Document, at| bundles::draw(doc, at, nova, head)}
                        </div>
                    }
                    for (at, tab, size, of) in shown().map(|(tab, size)| (stand[&(false, tab.id)], tab, size, nova.desk.bundle_in(tab.id))), key = tab.id {
                        <div class="tab-place" class:front={tab.here} class:bye={hand.lifted == Some(tab.id)} class:parts={parts == Some(tab.id)} style:--at={at * 2 + 1} style:--was={at * 2} style:--wide={size}
                            style:--gives={gives(tab.id)} exit={ExitTransition::class("bye")}>
                            {|doc: &mut Document, at| draw(doc, at, nova, tab, size, called(tab, size), number[&tab.id])}
                            if let Some(it) = &of { <i class="bundle-hue" style:--hue={&*bundles::hue(it)}></i> }
                        </div>
                    }
                </div>
                if !hidden.is_empty() {
                    <button id="more-tabs" class="more-tabs" aria-haspopup="dialog" title={format!("{} more tabs", hidden.len())}
                        aria-label={format!("{} more tabs", hidden.len())} on:click={press(|n| all::open(n, "more-tabs"))}>
                        <span class="digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &hidden.len().to_string())}</span><i:{Icon::ChevronDown12} class="small"/>
                        if hidden.iter().any(|it| calls(nova, it)) { <i class="needs calls"><i:asks/></i> }
                    </button>
                }
                if !plays.is_empty() { <div class="out-plays">{|doc: &mut Document, at| sound(doc, at, &plays)}</div> }
                if pages::listens(nova, None) { <div class="anyone">{|doc: &mut Document, at| pages::live(doc, at, nova, None)}</div> }
                <button id="new-tab" class="new" title={format!("New tab, {}", crate::keys::here("Ctrl+T"))} aria-label="New tab"
                    on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, pages::expects)}
                    on:click={press(|n| n.act_then_type(|d| d.new_tab(Strip::Agent)))}><i:plus/></button>
                if self.place && hidden.is_empty() { <span id="closed-place" class="closed-place">if stands_all {
                    <button id="closed-tabs" class="new closed-tabs" aria-haspopup="dialog" title={TABS} aria-label={TABS} on:click={press(|n| all::open(n, "closed-tabs"))}><i:{Icon::ChevronDown12} class="small"/></button>
                }</span> }
                if self.broom { <span id="sweep-place" class="closed-place">if goes > 1 {
                    <button id="sweep" class="new closed-tabs" title={SWEEP} aria-label={SWEEP} on:click={press(sweep)}><i:sweep/></button>
                }</span> }
                <div id="hold" class="hold"></div>
                <span class="ruler" aria-hidden="true"></span>
                <p class="heard" role="status">{&*nova.see::<Heard>().0}</p>
                if has_buttons() {
                    <div class="system">
                        for (id, name, drawn, does) in SYSTEM, key = id {
                            <button id={id} title={name} aria-label={name} on:click={press(move |n| n.system(does))}>
                                <svg viewBox="0 0 10 10" aria-hidden="true"><path d={drawn}/></svg>
                            </button>
                        }
                    </div>
                }
            </header>
        );
        if let Some(strip) = doc.get_element_by_id("tabs") {
            rove::one_stop(doc, strip, ".tab, .bundle");
            let heads = heads.iter().map(|it| (it.it.clone(), it.wide)).collect();
            doc.set_state(strip, Slots { tabs: self.wide.clone(), heads });
            match doc.state_mut::<Pressed>(strip) {
                Some(it) => it.comes = self.comes,
                None => listen(doc, strip),
            }
        }
    }
}

/// Where a tab stands since it was moved, for whoever does not see it.
#[derive(Default)]
struct Heard(String);

/// It was put to another place in the row, and that is said.
pub fn moved(nova: &mut Nova, id: TabId) {
    let tabs = nova.desk.tabs();
    let Some(at) = tabs.iter().position(|it| it.id == id) else { return };
    let says = format!("{} moved to tab {} of {}", tabs[at].look.name, at + 1, tabs.len());
    nova.my::<Heard>().0 = says;
}

/// By key: past the next one beside it, as far as sessions and pages keep their sides.
fn moves(nova: &mut Nova, id: TabId, left: bool) {
    let before = {
        let tabs: Vec<_> = nova.desk.tabs().into_iter().filter(|it| !nova.desk.is_away(it.id)).collect();
        let Some(at) = tabs.iter().position(|it| it.id == id) else { return };
        let past = if left { at.checked_sub(1) } else { Some(at + 1) };
        let Some(past) = past.filter(|past| tabs.get(*past).is_some_and(|it| it.strip == tabs[at].strip)) else {
            return;
        };
        if left { Some(tabs[past].id) } else { tabs.get(past + 1).map(|it| it.id) }
    };
    nova.act(|d| d.put_down(Hold::Tab(id), Onto::Strip(before)));
    moved(nova, id);
}

fn listen(doc: &mut Document, strip: NodeId) {
    doc.set_state(strip, Pressed { at: None, comes: None });
    doc.on_capture_event(strip, EventKind::PointerDown, |doc, ev| {
        // When it has arrived its own cross is there.
        let there = doc.closest(ev.target, ".cross").is_some();
        let Some(last) = doc.state_mut::<Pressed>(ev.current) else { return };
        let again = last.at.is_some_and(|(x, y, button)| button == ev.button && (x - ev.x).hypot(y - ev.y) < STILL);
        let close = ev.button == PointerButton::Auxiliary || there && ev.button == PointerButton::Primary;
        last.at = (close || again).then_some((ev.x, ev.y, ev.button));
        if let Some(id) = last.comes.filter(|_| again && !there) {
            taken(ev);
            hand(doc, move |n| closes(n, id));
        }
    });
}

fn many(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

/// How many tabs a sweep would close.
fn sweeps(nova: &Nova) -> usize {
    nova.desk.can_sweep(&pages::needed(nova)).len()
}

/// Every tab that nobody needs closes, and one press has them back.
fn sweep(nova: &mut Nova) {
    let needed = pages::needed(nova);
    let many = nova.act(|d| d.sweep(&needed));
    if many > 0 {
        nova.tell_undo(format!("{} closed", words::many(many, "tab", "tabs")), |n| n.act(|d| d.undo_sweep()));
    }
}

const TABS: &str = "Tabs";
const SWEEP: &str = "Close unused tabs";

/// Its picture: of a page the one of its site.
pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova, view: View, calls: bool) -> NodeId {
    match marks::view(nova, view) {
        _ if let Some((agent, sign)) = helps(nova, view) => {
            let name = view.thing().map(|it| crew::named_of(nova, it)).unwrap_or_default();
            signs::named(doc, at, agent, if calls { Sign::NeedsYou } else { sign }, &name)
        }
        Icon::Globe => pages::mark(doc, at, nova, view.thing(), calls),
        kind => marks::what(doc, at, kind, calls),
    }
}

/// The agent of one that helps a session, and how it stands.
fn helps(nova: &Nova, view: View) -> Option<(&str, Sign)> {
    let it = nova.desk.thing(view.thing()?).filter(|it| it.from.is_some() && it.from != nova.desk.nova())?;
    let sign = nova.desk.entry(it.id).map_or(Sign::None, |it| it.sign);
    // One that stands in line for room has nothing in hand, as in every list of those who help.
    let sign = if it.fares(crate::nova::now()) == nova_model::Fares::Waits { Sign::Waits } else { sign };
    Some((nova.desk.provider(it.id), marks::stands(nova, it.id, sign)))
}

/// Whether something in it needs the person, also what only its page knows.
fn calls(nova: &Nova, tab: &Open) -> bool {
    tab.needs_you || tab.main.thing().is_some_and(|it| pages::needs_me(nova, it))
}

/// How what is in it stands, as its row in the list says it. A page has no row: its site is its picture. And whoever looks at
/// a session knows that it is done.
fn stands(nova: &Nova, tab: &Open) -> Sign {
    let session = tab.main.thing().filter(|_| tab.strip == Strip::Agent);
    match session.map_or(Sign::None, |it| marks::stands(nova, it, tab.look.sign)) {
        _ if tab.needs_you => Sign::NeedsYou,
        Sign::New if tab.here => Sign::Seen,
        sign => sign,
    }
}

fn settled(nova: &Nova, view: View) -> bool {
    view.thing().is_some_and(|it| nova.desk.settled_by(it).is_some())
}

/// In front of its name: how it stands, or while there is nothing to say about that, what it is.
pub fn picture(doc: &mut Document, at: NodeId, nova: &Nova, tab: &Open) -> NodeId {
    match stands(nova, tab) {
        // Else only its box would say so, and not while another tab is in front. Of one that helps too.
        Sign::None | Sign::Seen if settled(nova, tab.main) => marks::what(doc, at, Icon::Settle, false),
        // One that helps keeps its icon in every state.
        state if let Some((agent, sign)) = helps(nova, tab.main) => {
            let name = tab.main.thing().map(|it| crew::named_of(nova, it)).unwrap_or_default();
            signs::named(doc, at, agent, if matches!(state, Sign::Works(_)) { sign } else { state }, &name)
        }
        state if marks::looks(state).1.is_some() => marks::small(doc, at, state, marks::view(nova, tab.main)),
        _ => sign(doc, at, nova, tab.main, false),
    }
}

fn draw(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    tab: &Open,
    wide: f32,
    says: String,
    [at_place, of]: [usize; 2],
) -> NodeId {
    let id = tab.id;
    let state = stands(nova, tab);
    // One that helps keeps its own sign, whatever it does.
    let own = helps(nova, tab.main).is_some();
    let ring = !own && matches!(state, Sign::Works(_));
    // As in the list: what works and what one has not read is bright.
    let bright = matches!(state, Sign::NeedsYou | Sign::New | Sign::Stopped | Sign::Works(_));
    let session = tab.main.thing().filter(|it| nova.desk.thing(*it).is_some());
    let naming = session.filter(|it| change::on_tab(nova, *it));
    let its_sound = plays(nova, tab);
    let live = tab.main.thing().filter(|it| pages::listens(nova, Some(*it)));
    let (called, main) = (tab.look.name.to_string(), tab.main);
    let out = tab.main.thing().is_some_and(|it| pages::signed::wants_sign_in(nova, it));
    let node = ui!(retain doc, at =>
        <div id={format!("tab-{id}")} class="tab" class:on={tab.here} class:bright={bright} class:sounds={its_sound.is_some()} class:lives={live.is_some()} class:tight={wide < TIGHT} class:tiny={wide < TINY} role="tab" tabindex="-1" aria-selected={tab.here.to_string()} aria-posinset={at_place.to_string()} aria-setsize={of.to_string()}
            title={told(nova, tab)} aria-label={marks::heard(nova, tab.main.thing(), tab.look.name, state)}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| match ev.button {
                // As in a browser it comes when the button goes down, and not when it comes up again.
                PointerButton::Primary => {
                    moving::grip(doc, ev, Hold::Tab(id), &called);
                    // Its cross and its sound are pressed by themselves, and who takes hold of it there carries it too.
                    if doc.closest(ev.target, "button").is_none() {
                        let twice = ev.clicks == 2;
                        hand(doc, move |n| {
                            moving::comes(n, id);
                            if twice {
                                n.act(|d| d.keep_tab(main));
                            }
                            n.act_then_type(|d| d.go_tab(id));
                        });
                    }
                }
                PointerButton::Auxiliary => hand(doc, move |n| closes(n, id)),
                // The menu of its session, word for word that of the list.
                _ => session.into_iter().for_each(|it| float::asks(doc, ev, move |n, at| change::session(n, it, at))),
            }}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                // Its cross and the field for its name have keys of their own.
                if ev.target != ev.current {
                    return;
                }
                match ev.key {
                    Some(to @ (Key::Left | Key::Right)) if ev.mods.primary && ev.mods.shift && !ev.mods.alt => {
                        taken(ev);
                        hand(doc, move |n| moves(n, id, to == Key::Left));
                    }
                    Some(Key::Enter | Key::Space) => {
                        ev.prevent();
                        hand(doc, move |n| n.act_then_type(|d| d.go_tab(id)));
                    }
                    Some(Key::Delete) => {
                        taken(ev);
                        hand(doc, move |n| close(n, id));
                    }
                    _ => {}
                }
            }}>
            <span class="sign">
                if ring { <span class="ring-in" exit={signs::GIVES}>{|doc: &mut Document, at| signs::one_of_many(doc, at, false)}</span> }
                else { {|doc: &mut Document, at| picture(doc, at, nova, tab)} }
            </span>
            if let Some(it) = naming { {|doc: &mut Document, at| change::field(doc, at, Named::Session(it), tab.look.name)} }
            else { <span class="grows fades" class:from-right={marks::from_right(&says)}>{says}</span> }
            if let Some(it) = live { {|doc: &mut Document, at| pages::live(doc, at, nova, Some(it))} }
            if out { <i class="tab-out" role="img" title="Signed out" aria-label="Signed out"><i:{Icon::Key}/></i> }
            if let Some(it) = its_sound { {|doc: &mut Document, at| sound(doc, at, &[it])} }
            <button class="cross" tabindex="-1" aria-label={format!("Close tab {}", tab.look.name)}
                on:click={press(move |n| closes(n, id))}><i:x/></button>
        </div>
    );
    signs::turns(doc, node, if own { "read" } else { marks::looks(state).0 });
    node
}

/// A page that is heard, or was silenced: which one, its name, and whether it is silent.
type Plays<'a> = (ThingId, &'a str, bool);

fn plays<'a>(nova: &Nova, tab: &Open<'a>) -> Option<Plays<'a>> {
    let thing = tab.main.thing()?;
    Some((thing, tab.look.name, pages::silent(nova, thing)?))
}

/// A press silences all of these that are heard, or when none is lets them be heard again. One stays where one is.
fn sound(doc: &mut Document, at: NodeId, all: &[Plays]) -> NodeId {
    let silent = all.iter().all(|it| it.2);
    let names = all.iter().filter(|it| it.2 == silent).map(|it| it.1).collect::<Vec<_>>().join(" and ");
    let things: Vec<_> = all.iter().map(|it| it.0).collect();
    ui!(retain doc, at =>
        <button class="tab-sound" tabindex="-1" class:silent={silent} title={pages::sounds(silent)}
            aria-label={if silent { format!("Unmute {names}") } else { format!("Mute {names}") }}
            on:click={press(move |n| things.iter().for_each(|it| pages::silence(n, *it, !silent)))}>
            if silent { <i:silent/> } else { <i:sound/> }
        </button>
    )
}

/// Closed on the strip, with the pointer over it.
fn closes(nova: &mut Nova, id: TabId) {
    nova.my::<Closing>().0 = true;
    close(nova, id);
}

pub fn close(nova: &mut Nova, id: TabId) {
    nova.act_then_type(|d| d.close_tab(id));
}

/// What a pointer that rests on a tab is told: all of its name, how it stands, where it works, and what happens there. On the
/// tab itself there is no room for a word.
fn told(nova: &Nova, tab: &Open) -> String {
    let thing = tab.main.thing();
    let folder = thing.and_then(|t| nova.desk.project_at(t)).and_then(|p| p.folder.map(str::to_owned));
    let entry = thing.and_then(|t| nova.desk.entry(t));
    let state = entry.as_ref().map(|it| it.stands(stands(nova, tab)).to_owned());
    let line = entry.map(|e| e.line).filter(|line| line != tab.look.name && state.as_ref() != Some(line));
    let whole = thing.and_then(|t| crate::terminal::began(nova, t)).filter(|it| *it != tab.look.name);
    let all = [Some(tab.look.name.to_string()), whole.map(str::to_owned), state, folder, line];
    all.into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join("\n")
}
