//! The pane as one sees it: its line at the top, the files with their lines, and what one does with them below.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use nova_desk::{LineNote, Show, View, words};
use nova_model::ThingId;
use nova_model::changes::{Became, DoChanges, FileChange, Holds, Is, Kept, Line, Look, Needs, Next, Part, Pull, Span};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, PointerButton, ScrollBlock, Sheet, Tag, sheet, ui};

use super::rows::{Row, picked};
use super::{
    Changes, Pane, Writes, act, branch_name, choose_lines, choose_span, commit, commit_and_push, decided, drop_it,
    goes_on_with, keep, lay_out, may, more_lines, name_branch, page_id, publish, push, reveal, sees, show_file, step,
    story, turn_fold, unwrite, write, write_at, wrote,
};
use crate::all;
use crate::areas::{Area, few_spare};
use crate::float::{self, Under};
use crate::gives;
use crate::news::News;
use crate::nova::{Nova, box_id};
use crate::once::once;
use crate::press::{choice, ends, focus, hand, holds, item, opens, press, soon, taken, typing};
use crate::start::Icon;
use crate::table::Taken;

pub const SHEET: Sheet = sheet!("changes.css");

/// From here on before and now stand beside each other.
const WIDE: f32 = 1_000.0;
const LINE: f32 = 22.0;
/// One with fewer letters never comes near the button at its end.
const SHORT_LINE: usize = 30;
const HEAD: f32 = 36.0;
/// The air after the lines of a part, and under the last of them, so that nothing ends below the bar.
const AIR: f32 = 14.0;
const LAST: f32 = 96.0;
/// The next step of a pull request stands so many seconds before a press does it: another button was there before.
const RIPENS: f64 = 1.0;
/// More files than this are not in the menu that goes to one.
const MANY: usize = 200;
/// A message with more letters than this wants the whole width while one writes it.
const SHORT: usize = 48;

pub fn list_id(thing: ThingId) -> String {
    format!("changes-rows-{thing}")
}

pub fn word_id(thing: ThingId) -> String {
    format!("changes-word-{thing}")
}

pub fn branch_id(thing: ThingId) -> String {
    format!("changes-branch-{thing}")
}

fn message_id(thing: ThingId) -> String {
    format!("changes-message-{thing}")
}

#[derive(Default)]
struct Places {
    top: NodeId,
    came: NodeId,
    scroll: NodeId,
    list: NodeId,
    undo: NodeId,
    now: NodeId,
    says: NodeId,
    foot: NodeId,
}

/// What the one Undo of the page is for, and the row it stands in.
#[derive(Clone, PartialEq)]
struct Undoes {
    id: String,
    row: usize,
    /// So many chosen lines, when it is only for them.
    some: usize,
}

pub struct Page {
    thing: ThingId,
    at: NodeId,
    to: Places,
    /// The rows as they were laid out last.
    turn: Option<u64>,
    seen: Range<usize>,
    /// The file whose name stays while its lines go by, and how far the next one moved it out.
    stays: Option<(usize, u64, f32)>,
    undo: Option<(Undoes, f32)>,
    /// When GitHub was asked the last time, by the clock of the window.
    asked: Option<f64>,
    /// When the next step of the pull request came into the bar.
    came: Option<f64>,
}

/// Lines are being chosen by their numbers: the part, and the line it began with.
struct Pulls(Option<(String, u32)>);

impl Page {
    pub fn new(doc: &mut Document, host: NodeId, thing: ThingId, _: &Nova) -> Self {
        let mut to = Places::default();
        let at = ui!(retain doc, host =>
            <div class="changes">
                <div ref={&mut to.top} class="ch-top-place"></div>
                <div ref={&mut to.came} class="ch-top-place"></div>
                <div class="ch-read">
                    <div ref={&mut to.scroll} id={page_id(thing)} class="ch-page scrolls" role="document" aria-label="What changed" tabindex="0"
                        on:focus={|doc: &mut Document, ev: &mut Event| {
                            // Who comes by key sees at once which part the keys are for: `fit` finds it.
                            if doc.has_class(doc.root(), "by-key") { doc.add_class(ev.current, "keys"); }
                        }}
                        on:keydown={move |doc: &mut Document, ev: &mut Event| key(doc, ev, thing)}
                        on:pointermove={|doc: &mut Document, ev: &mut Event| by_hand(doc, ev.current)}
                        on:pointerleave={|doc: &mut Document, _: &mut Event| doc.wake_at(doc.now)}>
                        <div ref={&mut to.list} id={list_id(thing)} class="ch-rows"
                            on:pointerdown={move |doc: &mut Document, ev: &mut Event| takes(doc, ev, thing)}
                            on:pointermove={move |doc: &mut Document, ev: &mut Event| pulls(doc, ev, thing)}
                            on:pointerup={move |doc: &mut Document, ev: &mut Event| lets_go(doc, ev, thing)}></div>
                        <div ref={&mut to.undo} class="ch-undo-place"></div>
                    </div>
                    <div ref={&mut to.now} class="ch-now"></div>
                    <div ref={&mut to.says} class="ch-says-place"></div>
                    <div ref={&mut to.foot} class="ch-foot"></div>
                </div>
            </div>
        );
        all::reads(doc, to.scroll, move |n| {
            let pane = n.see::<Changes>().panes.get(&thing);
            pane.map_or_else(String::new, |it| {
                it.rows.all.iter().filter_map(|row| copied(it, *row)).collect::<Vec<_>>().join("\n")
            })
        });
        Self { thing, at, to, turn: None, seen: 0..0, stays: None, undo: None, asked: None, came: None }
    }

    fn bind(&self, doc: &mut Document, nova: &Nova, pane: &Pane) {
        let (thing, may) = (self.thing, may(nova, self.thing));
        doc.bind_item_rows(self.to.list, |doc, i, _, old| bind(doc, pane, thing, may, i, old));
    }

    /// What can be undone where the pointer is, or for who goes by keys where they are.
    fn undoes(&self, doc: &mut Document, pane: &Pane, larger: f32) -> Option<Undoes> {
        let keys = doc.has_class(self.to.scroll, "keys") && doc.focused() == Some(self.to.scroll);
        let row = if keys {
            super::row_of(pane, pane.at.as_ref()?)?
        } else if doc.hovered_within(self.to.undo).is_some() {
            self.undo.as_ref().map(|it| it.0.row)?
        } else {
            let over = doc.hovered_within(self.to.list)?;
            doc.item_index(self.to.list, over)?
        };
        let (id, row) = match *pane.rows.all.get(row)? {
            Row::Line(f, p, _) | Row::Pair(f, p, ..) => {
                let (_, part) = pane.part(f, p).filter(|(_, it)| it.kept != Kept::Committed && pane.is_here(&it.id))?;
                let place = pane.rows.place(f, p)?;
                // Its first line may have gone by, or stand under the name that stays.
                let r = doc.rect(self.to.scroll).raw();
                let first = doc.hit_test(r.x + 4.0, r.y + (HEAD + LINE / 2.0) * larger);
                let first = first.and_then(|it| doc.item_index(self.to.list, it)).unwrap_or(0);
                (part.id.clone(), place.first.max(first.min(place.rows.end - 1)))
            }
            Row::About(f) => {
                let file = &pane.files()[f as usize];
                let could =
                    file.parts.is_empty() && file.holds != Holds::Large && !file.committed && file.away.is_none();
                (could.then(|| file.id.clone())?, row)
            }
            _ => return None,
        };
        let some = pane.some_of(&id);
        (!pane.goes(&id)).then_some(Undoes { id, row, some })
    }

    /// The one button stands where it is needed, in the page itself, so that it goes by with the lines.
    fn undo(&mut self, doc: &mut Document, nova: &Nova, pane: &Pane) {
        let larger = nova.larger();
        let to = if may(nova, self.thing) { self.undoes(doc, pane, larger) } else { None };
        let to = to.and_then(|it| {
            let node = doc.item_element(self.to.list, it.row)?;
            let top = (doc.rect(node).raw().y - doc.rect(self.to.list).raw().y) / larger;
            Some((it, top))
        });
        if to == self.undo {
            return;
        }
        let thing = self.thing;
        let style = to.as_ref().map_or_else(String::new, |(_, top)| format!("top: {top}px"));
        let says = to.as_ref().map(|(it, _)| match it.some {
            0 => ("Undo".to_owned(), it.id.clone()),
            n => (format!("Undo {n}"), it.id.clone()),
        });
        let heard = to.as_ref().filter(|(it, _)| it.some > 0).map(|(it, _)| words::many(it.some, "line", "lines"));
        let heard = heard.map(|it| format!("Undo {it}"));
        ui!(retain doc, self.to.undo =>
            <div class="ch-undo-at" style={style}>
                if let Some((says, id)) = says {
                    <button class="act ch-undo" title={heard.clone()} aria-label={heard} on:click={press(move |n| { drop_it(n, thing, &id); n.focus_box(); })}>{says}</button>
                }
            </div>
        );
        self.undo = to;
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        if news.own::<Changes>() || news.any(|show| matches!(show, Show::Tabs)) {
            // In the side of a session the head of the pane has their names, and this line stands below them.
            let among = nova
                .desk
                .tab()
                .is_some_and(|t| t.pane_of(View::Changes(thing)).is_some_and(|at| !t.tools(at).is_empty()));
            ui!(retain doc, self.to.top => <div>if among { <div class="ch-top">{|doc: &mut Document, at| line(doc, at, nova, thing, false)}</div> }</div>);
        }
        if !news.own::<Changes>() {
            return;
        }
        let fresh = Pane::default();
        let pane = nova.see::<Changes>().panes.get(&thing).unwrap_or(&fresh);
        let came = pane.look.as_ref().map_or(0, |it| it.came as usize);
        ui!(retain doc, self.to.came =>
            <div>if came > 0 { <p class="ch-came">{format!("{} came with another branch", words::many(came, "file", "files"))}</p> }</div>
        );
        says(doc, self.to.says, nova, self.thing, pane);
        foot(doc, self.to.foot, pane, thing, may(nova, thing));
        if self.turn != Some(pane.turn) {
            self.turn = Some(pane.turn);
            let rows = &pane.rows.all;
            let mut stamps = Stamps::new(pane);
            let all = (0..rows.len()).map(|i| stamps.of(i));
            doc.sync_items(self.to.list, ItemSelection::Stored, once(all), |i, _| looks(rows[i]).1);
            few_spare(doc, self.to.list, rows.len());
            self.stays = None;
        }
        // Lines that came show in the rows that are bound now. Which rows there are they do not change.
        self.bind(doc, nova, pane);
    }

    /// Checks end and people answer without a word to this window: GitHub is asked again when it is time. The next step of the
    /// pull request ripens.
    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let thing = self.thing;
        let pull = &nova.see::<Changes>().panes.get(&thing)?.pull;
        if pull.ripe || pull.it.as_ref().is_none_or(|it| it.next.is_none()) {
            self.came = None;
        } else {
            let ripens = *self.came.get_or_insert(nova.clock) + RIPENS;
            if nova.clock < ripens {
                return Some(ripens);
            }
            soon(doc, move |n| super::pull::with(n, thing, |it| it.ripe = true));
        }
        let asked = *self.asked.get_or_insert(nova.clock);
        if nova.clock >= pull.due(asked)? {
            self.asked = Some(nova.clock);
            soon(doc, move |n| super::look_far(n, thing));
        }
        pull.due(self.asked?)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let thing = self.thing;
        let Some(pane) = nova.see::<Changes>().panes.get(&thing) else { return };
        let width = doc.rect(self.at).raw().w / nova.larger();
        let high = doc.rect(self.to.scroll).raw().h / nova.larger();
        if (pane.high - high).abs() > 0.5 {
            soon(doc, move |n| {
                let Some(pane) = n.my::<Changes>().panes.get_mut(&thing) else { return };
                let was = pane.leads();
                pane.high = high;
                if pane.leads() != was {
                    pane.lay_out();
                }
            });
        }
        // So wide is a picture now.
        let room = width - 40.0;
        if pane.wide != (width >= WIDE) || pane.both.shows() && (pane.room - room).abs() > 0.5 {
            soon(doc, move |n| {
                lay_out(n, thing, |pane| {
                    (pane.wide, pane.room, pane.pictured) = (width >= WIDE, room, pane.pictured + 1)
                })
            });
        }
        if doc.items_pending(self.to.list) {
            self.bind(doc, nova, pane);
        }
        for i in doc.missing_item_texts(self.to.list) {
            match pane.rows.all.get(i).and_then(|row| copied(pane, *row)) {
                Some(text) => doc.set_item_text(self.to.list, i, text.into(), false),
                None => doc.exclude_item_from_copy(self.to.list, i),
            }
        }
        let seen = doc.visible_items(self.to.list);
        if seen != self.seen {
            self.seen = seen.clone();
            soon(doc, move |n| sees(n, thing, seen));
        }
        let first = self.seen.start;
        if pane.at.is_none()
            && doc.has_class(doc.root(), "by-key")
            && doc.has_class(self.to.scroll, "keys")
            && pane.first_from(first).is_some()
        {
            soon(doc, move |n| {
                if let Some(pane) = n.my::<Changes>().panes.get_mut(&thing).filter(|it| it.at.is_none()) {
                    pane.at = pane.first_from(first)
                }
            });
        }
        let file =
            pane.rows.heads.iter().rposition(|head| *head <= first).filter(|_| doc.node(self.to.scroll).scroll.y > 0.5);
        let larger = nova.larger();
        // The name that comes next moves this one out.
        let next = file.and_then(|it| pane.rows.heads.get(it + 1)).and_then(|row| doc.item_element(self.to.list, *row));
        let comes = next.map_or(HEAD, |it| (doc.rect(it).raw().y - doc.rect(self.to.scroll).raw().y) / larger);
        let out = (HEAD - comes).clamp(0.0, HEAD);
        let stays = file.map(|it| (it, pane.turn, out));
        if stays != self.stays {
            self.stays = stays;
            let may = may(nova, thing);
            ui!(retain doc, self.to.now =>
                <div style={format!("margin-top: {}px", -out)}>if let Some(it) = file.and_then(|f| pane.files().get(f)) {
                    <div class="ch-row ch-file">{|doc: &mut Document, at| head(doc, at, pane, thing, may, it)}</div>
                }</div>
            );
        }
        self.undo(doc, nova, pane);
    }
}

/// Whoever moves the pointer goes by hand again. The next picture says what is under it.
fn by_hand(doc: &mut Document, page: NodeId) {
    if doc.has_class(page, "keys") {
        doc.remove_class(page, "keys");
    }
    doc.wake_at(doc.now);
}

/// The line of a part whose number is there, and the row it is in.
fn number(doc: &Document, list: NodeId, at: NodeId) -> Option<usize> {
    doc.closest(at, ".ch-number")?;
    doc.item_index(list, at)
}

/// The part and the line in this row. Beside each other the pointer says which of the two is meant.
fn line_of(pane: &Pane, row: usize, right: bool) -> Option<(String, u32)> {
    let (f, p, n) = match *pane.rows.all.get(row)? {
        Row::Line(f, p, n) => (f, p, n),
        Row::Pair(f, p, a, b) => (f, p, if right { b.or(a) } else { a.or(b) }?),
        _ => return None,
    };
    Some((pane.part(f, p)?.1.id.clone(), n))
}

fn is_right(doc: &mut Document, list: NodeId, x: f32) -> bool {
    let r = doc.rect(list).raw();
    x > r.x + r.w / 2.0
}

/// A press anywhere in a part is where the keys go on. On a number it takes hold of that line.
fn takes(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let list = ev.current;
    if ev.button != PointerButton::Primary {
        return;
    }
    let (row, right) = (doc.item_index(list, ev.target), is_right(doc, list, ev.x));
    let Some(row) = row else { return };
    if number(doc, list, ev.target).is_none() {
        return hand(doc, move |n| {
            let Some(pane) = n.see::<Changes>().panes.get(&thing) else { return };
            let at = line_of(pane, row, right).map(|it| it.0).filter(|it| pane.at.as_ref() != Some(it));
            if let (Some(at), Some(pane)) = (at, n.my::<Changes>().panes.get_mut(&thing)) {
                (pane.at, pane.turn) = (Some(at), pane.turn + 1);
            }
        });
    }
    ev.prevent();
    doc.set_pointer_capture(list);
    let more = ev.mods.shift;
    doc.set_state(list, Pulls(None));
    hand(doc, move |n| {
        let Some((id, line)) = n.see::<Changes>().panes.get(&thing).and_then(|pane| line_of(pane, row, right)) else {
            return;
        };
        choose_lines(n, thing, &id, (line, line), more);
        n.later(move |doc, _| {
            if let Some(pulls) = doc.state_mut::<Pulls>(list) {
                pulls.0 = Some((id, line));
            }
        });
    });
}

/// The pointer goes on with the button held: all lines up to it, as far as the part goes.
fn pulls(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let list = ev.current;
    let Some((id, from)) = doc.state::<Pulls>(list).and_then(|it| it.0.clone()) else { return };
    let r = doc.rect(list).raw();
    let row = doc.hit_test(r.x + 4.0, ev.y).and_then(|it| doc.item_index(list, it));
    let (Some(row), right) = (row, is_right(doc, list, ev.x)) else { return };
    soon(doc, move |n| {
        let Some(pane) = n.see::<Changes>().panes.get(&thing) else { return };
        let Some((_, to)) = line_of(pane, row, right).filter(|it| it.0 == id) else { return };
        if pane.some.as_ref() != Some(&(id.clone(), from.min(to), from.max(to) + 1)) {
            choose_lines(n, thing, &id, (from, to), false);
        }
    });
}

fn lets_go(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    if doc.take_state::<Pulls>(ev.current).is_some() {
        hand(doc, move |n| write(n, thing));
    }
}

/// Arrows go from part to part, with Shift they choose lines of one. Delete undoes, Ctrl+Z brings back, Enter picks for the
/// commit, Space writes on the lines, and letters are typed into the box of the talk.
fn key(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let plain = !ev.mods.primary && !ev.mods.secondary && !ev.mods.alt;
    let shift = ev.mods.shift;
    if ev.target != ev.current {
        return;
    }
    match ev.key {
        Some(Key::Down) if plain && shift => {
            hand(doc, move |n| here(n, thing, |n, thing, id| more_lines(n, thing, id, true)))
        }
        Some(Key::Up) if plain && shift => {
            hand(doc, move |n| here(n, thing, |n, thing, id| more_lines(n, thing, id, false)))
        }
        Some(Key::Down) if plain => hand(doc, move |n| step(n, thing, true, false)),
        Some(Key::Up) if plain => hand(doc, move |n| step(n, thing, false, false)),
        Some(Key::Enter) if plain => hand(doc, move |n| here(n, thing, keep)),
        Some(Key::Delete | Key::Backspace) if plain => hand(doc, move |n| here(n, thing, drop_it)),
        Some(Key::Char(' ')) if plain => hand(doc, move |n| write(n, thing)),
        Some(Key::Char('z')) if ev.mods.primary && !shift => hand(doc, move |n| bring_back(n, thing)),
        Some(Key::Char(_)) if plain => {
            // It is typed into the box, so nothing of it is held back here.
            if focus(doc, &box_id(thing)) {
                hand(doc, move |n| n.act(|d| d.go(View::Thing(thing))));
            }
            return ev.stop();
        }
        _ => return,
    }
    doc.add_class(ev.current, "keys");
    taken(ev);
}

/// Does it with the part that the keys are for.
fn here(nova: &mut Nova, thing: ThingId, does: fn(&mut Nova, ThingId, &str)) {
    let at = nova.see::<Changes>().panes.get(&thing).and_then(|it| it.at.clone());
    if let Some(id) = at.filter(|_| may(nova, thing)) {
        does(nova, thing, &id);
    }
}

fn bring_back(nova: &mut Nova, thing: ThingId) {
    if may(nova, thing) {
        act(nova, DoChanges::Undo { thing });
        nova.focus_box();
    }
}

fn span_says(pane: Option<&Pane>, span: Span) -> &'static str {
    match span {
        _ if pane.and_then(|it| it.look.as_ref()).is_some_and(|it| it.plan && it.span == span) => "The plan",
        Span::Last => "Last turn",
        Span::Folder => "Not committed",
        Span::Branch => "Branch",
        Span::Job(_) | Span::Since(_) | Span::Plan(..) | Span::At(_) => "This turn",
    }
}

/// Lines that came, that went, and that only moved.
pub fn counts(doc: &mut Document, at: NodeId, added: u32, removed: u32, moved: u32) -> NodeId {
    ui!(retain doc, at =>
        <span class="ch-size">
            if added > 0 { <span class="ch-plus">{|doc: &mut Document, at| crate::count::draw(doc, at, &format!("+{added}"))}</span> }
            if removed > 0 { <span class="ch-minus" aria-label={format!("-{removed}")}>{|doc: &mut Document, at| crate::count::draw(doc, at, &format!("\u{2212}{removed}"))}</span> }
            if moved > 0 { <span class="ch-moved">{|doc: &mut Document, at| crate::count::draw(doc, at, &format!("{moved} moved"))}</span> }
        </span>
    )
}

/// How much changed, and which changes these are.
/// What it is only where no tab above it has said so.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, named: bool) -> NodeId {
    let pane = nova.see::<Changes>().panes.get(&thing);
    let look = pane.and_then(|it| it.look.as_deref()).filter(|it| it.count > 0);
    let files = look.map(|it| (words::many(it.count as usize, "file", "files"), it));
    let says = span_says(pane, pane.map_or(Span::Last, |it| it.span));
    let notes = look.map(|it| it.notes.join(" ")).filter(|it| !it.is_empty());
    ui!(retain doc, at =>
        <div class="ch-line-top">
            if named { <span class="ch-called" role="heading">"Changes"</span> }
            if let Some((files, look)) = files {
                <button id={format!("changes-files-{thing}")} class="act bare ch-count" aria-haspopup="menu"
                    aria-label={format!("{files}, {} of {} parts decided", look.kept + look.committed + look.dropped, look.parts + look.dropped)}
                    on:click={press(move |n| to_file(n, thing))}>{files}</button>
                {|doc: &mut Document, at| counts(doc, at, look.added, look.removed, look.moved)}
            }
            <span class="ch-grows"></span>
            <button id={format!("changes-span-{thing}")} class="act bare ch-soft" aria-haspopup="menu" aria-label={format!("Which changes: {says}")} title={notes}
                on:click={press(move |n| which(n, thing))}>{says}<i:{Icon::ChevronDown12} class="caret"/></button>
        </div>
    )
}

fn which(nova: &mut Nova, thing: ThingId) {
    let pane = nova.see::<Changes>().panes.get(&thing);
    let now = pane.map_or(Span::Last, |it| it.span);
    let job = Some(now).filter(|it| !matches!(it, Span::Last | Span::Folder | Span::Branch));
    let all = job.into_iter().chain([Span::Last, Span::Folder, Span::Branch]);
    let one = |span| {
        choice(span_says(pane, span), span == now, move |n| {
            choose_span(n, thing, span);
            n.focus_box();
        })
    };
    let mut all: Vec<_> = all.map(one).collect();
    if let Some(undo) = pane.and_then(|it| it.look.as_ref()?.undo.as_deref()).filter(|_| may(nova, thing)) {
        all.push(item(Icon::Undo, takes_back(undo), move |n| bring_back(n, thing)).keys(&crate::keys::here("Ctrl+Z")));
    }
    all.extend(super::pull::others(nova, thing));
    nova.menu(Under::Node(format!("changes-span-{thing}")), "Which changes", all);
}

/// The names of all files. One that is chosen comes into sight.
fn to_file(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.see::<Changes>().panes.get(&thing) else { return };
    let one = |(i, it): (usize, &FileChange)| {
        let (folder, name) = name_of(&it.path);
        let line = item(Icon::FileText, name, move |n| {
            let Some(row) = n.my::<Changes>().panes.get_mut(&thing).and_then(|it| show_file(it, i)) else { return };
            reveal(n, thing, row, ScrollBlock::Start);
            n.focus_box();
        });
        if folder.is_empty() { line } else { line.detail(folder) }
    };
    let mut all: Vec<_> = pane.files().iter().enumerate().take(MANY).map(one).collect();
    let count = pane.look.as_ref().map_or(0, |it| it.count as usize);
    if count > all.len() {
        all.push(MenuItem::section(format!("And {} more", count - all.len())));
    }
    nova.menu(Under::Node(format!("changes-files-{thing}")), "Files", all);
}

/// Where the commit goes: this branch, a new one, or a pull request.
fn whereto(nova: &mut Nova, thing: ThingId) {
    let Some(pane) = nova.see::<Changes>().panes.get(&thing) else { return };
    let Some(look) = pane.look.as_deref() else { return };
    let mut all = vec![item(Icon::GitBranch, "New branch", move |n| name_branch(n, thing, true, None))];
    let commits = look.commit.all || look.commit.no.is_none();
    if let Some(out) = &look.out {
        if !commits && out.push.as_ref().is_some_and(|it| !it.is_empty()) {
            let could = out.no.is_none() && !out.commits.is_empty();
            if could {
                let says = if out.url.is_some() { "Add to the pull request" } else { "Open a pull request" };
                all.push(item(Icon::GitBranch, says, move |n| publish(n, thing)));
            }
        }
        if let Some(url) = out.url.clone() {
            all.push(item(Icon::ExternalLink, "See the pull request", move |n| see(n, url.clone())));
        }
    }
    nova.menu(Under::Node(format!("changes-where-{thing}")), "Where it goes", all);
}

pub fn see(nova: &mut Nova, url: String) {
    nova.browse(url, |n| n.tell("No browser opened."));
}

/// A Mac brings its own, with a window that asks once. Elsewhere its makers' page has it.
fn brings_git(nova: &mut Nova) {
    if cfg!(target_os = "macos") {
        crate::terminal::beside(nova, "xcode-select --install".into(), None);
    } else {
        see(nova, "https://git-scm.com/downloads".into());
    }
}

/// When there is nothing to read, why.
fn says(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, pane: &Pane) {
    let look = pane.look.as_deref();
    let words = match look {
        None => Some(pane.trouble.as_deref().unwrap_or("Looking at what changed")),
        Some(it) if it.count > 0 || pane.pull.it.is_some() => None,
        Some(it) => Some(match it.span {
            Span::Folder => "Everything here is committed.",
            Span::Branch => "This branch is like the one it came from.",
            _ => "Nothing is left of what the last job changed.",
        }),
    };
    let brings = words == Some(nova_model::NO_GIT) && nova.desk.is_here(thing);
    let notes = look.filter(|_| words.is_some()).map_or(&[][..], |it| &it.notes);
    ui!(retain doc, at =>
        <div>if let Some(words) = words {
            <div class="ch-none" role="status"><p>{words}</p>for (i, note) in notes.iter().enumerate(), key = i { <p class="ch-quiet">{note}</p> }
                if brings { <button id="bring-git" class="act main" on:click={press(brings_git)}>"Install Git"</button> }
            </div>
        }</div>
    );
}

pub fn name_of(path: &str) -> (&str, &str) {
    path.rsplit_once('/').map_or(("", path), |(folder, name)| (folder, name))
}

/// How much room these files take with all that is in them, down to the bar.
pub fn needs(files: &[FileChange]) -> f32 {
    let file = |it: &FileChange| {
        let parts: f32 = it.parts.iter().map(|it| it.lines as f32 * LINE + AIR).sum();
        HEAD + if it.parts.is_empty() { looks(Row::About(0)).1 } else { parts }
    };
    files.iter().map(file).sum::<f32>() + LAST
}

/// What it is called in the sheet, and how high it is before it was drawn.
fn looks(row: Row) -> (&'static str, f32) {
    match row {
        Row::Pull => ("ch-pull", 66.0),
        Row::Check(_) => ("ch-check", 330.0),
        Row::Talk(_) => ("ch-talk", 110.0),
        Row::Seen => ("ch-seen", 230.0),
        Row::Word(_) => ("ch-word", 78.0),
        Row::File(_) => ("ch-file", HEAD),
        Row::Why(..) => ("ch-why", 24.0),
        Row::About(_) => ("ch-about", 28.0),
        Row::Picked(..) => ("ch-picked", 28.0),
        Row::Line(..) => ("ch-line", LINE),
        Row::Pair(..) => ("ch-pair", LINE),
        Row::Air(..) => ("ch-air", AIR),
        Row::More => ("ch-more", 28.0),
        Row::Foot => ("ch-last", LAST),
    }
}

/// Which row it is, and what of it can be seen: the same twice is not drawn again. A part can have 50,000 rows, and all of
/// them are asked for when lines came: what is the same for a whole part is found once.
struct Stamps<'a> {
    pane: &'a Pane,
    part: Option<((u32, u32), OfPart<'a>)>,
}

#[derive(Clone)]
struct OfPart<'a> {
    key: DefaultHasher,
    look: DefaultHasher,
    lines: &'a [Option<Rc<Line>>],
    some: Range<u32>,
}

impl<'a> Stamps<'a> {
    fn new(pane: &'a Pane) -> Self {
        Self { pane, part: None }
    }

    fn part(&mut self, f: u32, p: u32) -> &OfPart<'a> {
        let pane = self.pane;
        if self.part.as_ref().is_none_or(|it| it.0 != (f, p)) {
            let (mut key, mut look) = (DefaultHasher::new(), DefaultHasher::new());
            let it = pane.part(f, p).map(|it| it.1);
            if let Some(it) = it {
                it.id.hash(&mut key);
                (pane.at.as_ref() == Some(&it.id), it.kept as u8).hash(&mut look);
            }
            let lines = it.and_then(|it| pane.lines.get(&it.id)).map_or(&[][..], |it| it);
            let some =
                pane.some.as_ref().filter(|some| it.is_some_and(|it| it.id == some.0)).map_or(0..0, |it| it.1..it.2);
            self.part = Some(((f, p), OfPart { key, look, lines, some }));
        }
        &self.part.as_ref().expect("it was made just now").1
    }

    fn of(&mut self, i: usize) -> (u64, u64) {
        let pane = self.pane;
        let row = pane.rows.all[i];
        let (mut key, mut look) = match row {
            Row::Air(f, p) | Row::Picked(f, p) | Row::Line(f, p, _) | Row::Pair(f, p, ..) => {
                let it = self.part(f, p);
                (it.key.clone(), it.look.clone())
            }
            _ => (DefaultHasher::new(), DefaultHasher::new()),
        };
        std::mem::discriminant(&row).hash(&mut key);
        match row {
            Row::Pull => pane.pull.turn.hash(&mut look),
            Row::Talk(i) | Row::Check(i) => {
                i.hash(&mut key);
                (pane.pull.turn, pane.doing.is_some()).hash(&mut look);
            }
            Row::Seen => (pane.pictured, pane.leads()).hash(&mut look),
            Row::Word(i) => {
                let it = &pane.words[i as usize];
                (&it.part, it.from, it.to).hash(&mut key);
                // What is being written is drawn by the field itself.
                let writes = pane.writes.as_ref().is_some_and(|w| w.at == i as usize);
                (writes, (!writes).then_some(&it.words), placed(pane, it), i).hash(&mut look);
            }
            Row::File(f) | Row::About(f) => {
                let it = &pane.files()[f as usize];
                it.path.hash(&mut key);
                (
                    &it.id,
                    picked(it),
                    decided(it),
                    it.committed,
                    &it.away,
                    is_done(pane, it),
                    it.added,
                    it.removed,
                    it.moved,
                    pane.folds.shuts(it),
                )
                    .hash(&mut look);
                (pane.at.as_ref() == Some(&it.id), pane.goes(&it.id)).hash(&mut look);
            }
            Row::Why(f, step) => {
                (&pane.files()[f as usize].path, step).hash(&mut key);
                why(pane, step).hash(&mut look);
            }
            Row::Picked(f, p) => pane.part(f, p).map(|(_, it)| it.new).hash(&mut look),
            Row::Line(f, p, n) => {
                n.hash(&mut key);
                self.part(f, p).seen(n).hash(&mut look);
            }
            Row::Pair(f, p, a, b) => {
                (a, b).hash(&mut key);
                let part = self.part(f, p);
                [a, b].map(|n| n.map(|n| part.seen(n))).hash(&mut look);
            }
            Row::Air(..) | Row::More | Row::Foot => {}
        }
        (key.finish(), look.finish())
    }
}

impl OfPart<'_> {
    /// Whether the line is here, whether it was chosen, and its number: that moves when something above it comes or goes.
    fn seen(&self, n: u32) -> (bool, bool, u32) {
        let line = self.lines.get(n as usize).and_then(Option::as_ref);
        (line.is_some(), self.some.contains(&n), line.map_or(0, |it| it.n))
    }
}

/// The agent's own words for this step.
fn why(pane: &Pane, step: u32) -> &str {
    pane.look.as_ref().and_then(|it| it.steps.get(step as usize)).map_or("", |it| &it.words)
}

fn chosen(pane: &Pane, f: u32, p: u32, n: u32) -> bool {
    let id = pane.part(f, p).map(|(_, it)| &it.id);
    pane.some.as_ref().is_some_and(|(it, from, to)| Some(it) == id && (*from..*to).contains(&n))
}

/// What a row that is not on the screen gives when it is copied.
fn copied(pane: &Pane, row: Row) -> Option<String> {
    let text = |f, p, n| pane.line(f, p, n).map(|it| it.text.clone());
    match row {
        Row::Line(f, p, n) => text(f, p, n),
        Row::Pair(f, p, a, b) => text(f, p, b.or(a)?),
        Row::File(f) => Some(pane.files()[f as usize].path.clone()),
        Row::Why(_, step) => Some(story::plain(why(pane, step))),
        Row::Word(i) => Some(pane.words[i as usize].words.clone()),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Shown(&'static str, (u64, u64), bool);

fn bind(doc: &mut Document, pane: &Pane, thing: ThingId, may: bool, i: usize, old: Option<NodeId>) -> NodeId {
    let node = old.unwrap_or_else(|| {
        let node = doc.create(Tag::Div);
        doc.add_class(node, "ch-row");
        node
    });
    let Some(row) = pane.rows.all.get(i).copied() else { return node };
    let shown = Shown(looks(row).0, Stamps::new(pane).of(i), may);
    let old = doc.state::<Shown>(node).copied();
    if old == Some(shown) {
        return node;
    }
    if old.is_none_or(|old| old.0 != shown.0) {
        if let Some(old) = old {
            doc.remove_class(node, old.0);
        }
        for child in doc.children(node).to_vec() {
            doc.remove(child);
        }
        doc.add_class(node, shown.0);
    }
    let here = match row {
        Row::Picked(f, p) | Row::Line(f, p, _) | Row::Pair(f, p, ..) => pane.part(f, p).map(|(_, it)| &it.id),
        Row::File(f) | Row::About(f) => Some(&pane.files()[f as usize].id),
        _ => None,
    };
    doc.toggle_class(node, "here", here.is_some() && pane.at.as_ref() == here);
    draw(doc, node, pane, thing, may, row);
    doc.set_state(node, shown);
    node
}

fn draw(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId, may: bool, row: Row) {
    let Some(look) = &pane.look else { return };
    match row {
        Row::Pull => super::pull::top(doc, at, pane, thing, may),
        Row::Check(i) => super::pull::failed(doc, at, pane, thing, may, i as usize),
        Row::Talk(i) => super::pull::talk(doc, at, pane, thing, may, i as usize),
        Row::Seen => story::draw(doc, at, pane, thing),
        Row::Word(i) => _ = word(doc, at, pane, thing, i as usize),
        Row::File(f) => _ = head(doc, at, pane, thing, may, &look.files[f as usize]),
        Row::Why(_, step) => {
            let words = why(pane, step);
            ui!(retain doc, at => <p class="ch-why-in" title={words.to_owned()}>{story::plain(words)}</p>);
        }
        Row::About(f) => _ = about(doc, at, &look.files[f as usize]),
        Row::Picked(f, p) => {
            if let Some((_, it)) = pane.part(f, p) {
                in_commit(doc, at, thing, it);
            }
        }
        Row::Line(f, p, n) => {
            ui!(retain doc, at => <div class="ch-side">{|doc: &mut Document, at| one(doc, at, pane, (f, p, n))}</div>);
        }
        Row::Pair(f, p, a, b) => {
            ui!(retain doc, at =>
                <div class="ch-two">
                    for (side, n) in [a, b].into_iter().enumerate(), key = side {
                        <div class="ch-side">if let Some(n) = n { {|doc: &mut Document, at| one(doc, at, pane, (f, p, n))} }</div>
                    }
                </div>
            );
        }
        Row::More => _ = ui!(retain doc, at => <p class="ch-quiet">"More files are on their way"</p>),
        Row::Air(..) | Row::Foot => {}
    }
}

/// A line that one only reads.
pub fn reads(doc: &mut Document, at: NodeId, line: &Line) -> NodeId {
    let (class, heard) = match line.is {
        Is::Same => ("ch-code ch-slim same", None),
        Is::Added => ("ch-code ch-slim came", Some("Added")),
        Is::Removed => ("ch-code ch-slim went", Some("Removed")),
    };
    let more = (line.cut > 0).then(|| format!("{} more characters", line.cut));
    ui!(retain doc, at =>
        <div class={class} aria-label={heard.map(|it| format!("{it}: {}", line.text))}>
            <span class="ch-number" aria-hidden="true">{line.n.to_string()}</span>
            <span class="ch-text">
                for (i, (range, marked)) in pieces(line).into_iter().enumerate(), key = i {
                    <span class:ch-mark={marked}>{&line.text[range]}</span>
                }
                if let Some(it) = more { <span class="ch-after">{it}</span> }
            </span>
        </div>
    )
}

/// One line of code. A press on its number writes on it.
fn one(doc: &mut Document, at: NodeId, pane: &Pane, (f, p, n): (u32, u32, u32)) -> NodeId {
    let (Some((_, part)), line) = (pane.part(f, p), pane.line(f, p, n)) else { return at };
    let Some(line) = line else { return ui!(retain doc, at => <div class="ch-code"></div>) };
    let (class, heard) = match line.is {
        Is::Same => ("ch-code same", None),
        Is::Added if line.moved.is_some() => ("ch-code moved", Some("Moved here")),
        Is::Removed if line.moved.is_some() => ("ch-code moved", Some("Moved away")),
        Is::Added => ("ch-code came", Some("Added")),
        Is::Removed => ("ch-code went", Some("Removed")),
    };
    let from = line.moved.as_ref().filter(|it| !it.is_empty());
    let way = if line.is == Is::Added { "From" } else { "To" };
    let cut = (line.cut > 0).then(|| format!("{} more letters in this line", line.cut));
    let open = line.open_end.then(|| "No new line at the end".to_owned());
    let some = (line.kept && part.kept == Kept::Some).then(|| "In the commit".to_owned());
    let after = [cut, open, some].into_iter().flatten();
    ui!(retain doc, at =>
        <div class={class} class:chosen={chosen(pane, f, p, n)} aria-label={heard.map(|it| format!("{it}: {}", line.text))}>
            <span class="ch-number" aria-hidden="true">{line.n.to_string()}</span>
            <span class="ch-text" class:ch-long={line.text.len() > SHORT_LINE}>
                for (i, (range, marked)) in pieces(line).into_iter().enumerate(), key = i {
                    <span class:ch-mark={marked}>{&line.text[range]}</span>
                }
                for (i, says) in after.enumerate(), key = i { <span class="ch-after">{says}</span> }
            </span>
            if let Some(it) = from { <span class="ch-from" title={it.clone()}>{format!("{way} {}", name_of(it).1)}</span> }
        </div>
    )
}

/// The lines that it is about are there, as they were.
fn placed(pane: &Pane, it: &LineNote) -> bool {
    pane.find(&it.part).is_some()
}

/// What the person wrote on lines, or is writing. A press goes on with it.
fn word(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId, i: usize) -> NodeId {
    let it = &pane.words[i];
    let writes = pane.writes.as_ref().is_some_and(|w| w.at == i);
    let place = it.lines.lines().next().unwrap_or_default();
    let goes = "Sent to the agent with your next words";
    let goes = if placed(pane, it) { goes.to_owned() } else { format!("{place}. {goes}") };
    let (this, that) = (it.clone(), it.clone());
    let node = ui!(retain doc, at =>
        <div class="ch-card">
            if writes {
                <textarea id={word_id(thing)} class="ch-writes" rows="1" placeholder="What about this?" aria-label={format!("About {place}")}
                    on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| {
                        let Some(pane) = n.my::<Changes>().panes.get_mut(&thing) else { return };
                        if let Some(Writes { at, .. }) = pane.writes { pane.words[at].words = text; }
                    })}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| ends(doc, ev, move |n, text| {
                        wrote(n, thing, text.is_none());
                        if let Some(pane) = n.my::<Changes>().panes.get_mut(&thing) { (pane.some, pane.turn) = (None, pane.turn + 1); }
                        n.focus_box();
                    })}
                    on:blur={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| wrote(n, thing, false))}></textarea>
            } else {
                <button class="ch-said" aria-label={format!("About {place}: {}", it.words)} on:click={press(move |n| write_at(n, thing, &this))}>{&it.words}</button>
                <button class="icon small ch-away" title="Take it away" aria-label="Take it away" on:click={press(move |n| { unwrite(n, thing, &that); n.focus_box(); })}><i:{Icon::X12} class="small"/></button>
            }
            <p class="ch-goes">{goes}</p>
        </div>
    );
    if writes {
        holds(doc, &word_id(thing), &it.words);
    }
    node
}

/// The line cut where what is different in it begins and ends.
fn pieces(line: &Line) -> Vec<(Range<usize>, bool)> {
    let marks = || line.marks.iter().map(|(from, to)| *from as usize..*to as usize);
    let mut cuts: Vec<usize> = marks().flat_map(|it| [it.start, it.end]).chain([0, line.text.len()]).collect();
    cuts.retain(|at| line.text.is_char_boundary(*at));
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).map(|it| (it[0]..it[1], marks().any(|m| m.contains(&it[0])))).collect()
}

/// It is committed and others are not. When all of them are, nobody has to be told file by file.
fn is_done(pane: &Pane, it: &FileChange) -> bool {
    it.committed && pane.look.as_ref().is_some_and(|look| look.commit.all || look.kept > 0)
}

fn head(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId, may: bool, it: &FileChange) -> NodeId {
    let (folder, name) = name_of(&it.path);
    let shut = pane.folds.shuts(it);
    let became = match it.became {
        Became::Changed | Became::New => None,
        Became::Gone => Some("Deleted".to_owned()),
        Became::Moved => it.was.as_ref().map(|was| format!("Was {was}")),
        Became::OtherKind => Some("Other kind".into()),
    };
    let done = is_done(pane, it) && it.away.is_none();
    let state = became.or_else(|| done.then(|| "Committed".into()));
    let away = it.away.as_ref().map(|it| if it.is_empty() { "Not here".into() } else { format!("In {it}") });
    // One part has an Undo of its own, and that says the same.
    let can = may
        && it.holds != Holds::Large
        && it.away.is_none()
        && it.parts.len() > 1
        && !it.parts.iter().any(|p| p.kept == Kept::Committed)
        && !pane.goes(&it.id);
    let (path, pulls, keyed, id) = (it.path.clone(), it.path.clone(), it.path.clone(), it.id.clone());
    ui!(retain doc, at =>
        <div class="ch-head" role="heading">
            <button class="ch-title" class:shut={shut} aria-expanded={(!shut).to_string()} title={it.path.clone()}
                on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                    if ev.button == PointerButton::Primary { crate::gives::files::takes(doc, ev, ev.current, thing, pulls.clone()) }
                    let asked = pulls.clone();
                    float::asks(doc, ev, move |n, at| about_file(n, thing, asked, at));
                }}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    let asked = keyed.clone();
                    float::asks_by_keys(doc, ev, ev.current, move |n, at| about_file(n, thing, asked, at));
                }}
                on:click={opens(move |n| {
                if n.desk.in_a_tab().is_some() { return crate::talk::links::open_file(n, thing, &path, false); }
                lay_out(n, thing, |pane| turn_fold(pane, &path));
                n.focus_box();
            })}>
                <i class="turns-open" class:open={!shut}><i:{Icon::ChevronRight12} class="caret"/></i>
                <span class="ch-name fades">{name}</span>
                if !folder.is_empty() { <span class="ch-folder fades">{folder}</span> }
                if let Some(state) = &state { <span class="ch-folder fades">{state}</span> }
                if let Some(away) = &away { <span class="ch-folder ch-elsewhere fades">{away}</span> }
            </button>
            if can {
                <button class="act ch-undo ch-undo-file" aria-label={format!("Undo {name}")} on:click={press(move |n| { drop_it(n, thing, &id); n.focus_box(); })}>"Undo"</button>
            }
            if picked(it) { <span class="ch-in" role="img" aria-label="In the commit"><i:{Icon::Check12} class="small"/></span> }
            if it.added + it.removed + it.moved > 0 { {|doc: &mut Document, at| counts(doc, at, it.added, it.removed, it.moved)} }
        </div>
    )
}

/// What the right button offers on a file that was changed.
fn about_file(nova: &mut Nova, thing: ThingId, path: String, at: Under) {
    let given = gives::files::Files::of(nova, thing, &path).map(|it| Rc::new(it) as Rc<dyn Taken>);
    let opens = item(Icon::Plus, "Open as a tab", move |n| crate::talk::links::open_file(n, thing, &path, true));
    gives::only(nova, given, opens, at);
}

/// A part that was picked for the commit. A press opens it.
fn in_commit(doc: &mut Document, at: NodeId, thing: ThingId, it: &Part) {
    let id = it.id.clone();
    let place = if it.inside.is_empty() { format!("Line {}", it.new.max(1)) } else { it.inside.clone() };
    ui!(retain doc, at =>
        <button class="ch-place" aria-expanded="false" aria-label={format!("{place}, in the commit")} on:click={press(move |n| {
            // It is there to be read again.
            lay_out(n, thing, |pane| (_, pane.at) = (pane.folds.open.insert(id.clone()), Some(id.clone())));
            n.focus_box();
        })}>
            <i:{Icon::Check12} class="small"/>
            <span class="ch-where fades">{&place}</span>
            {|doc: &mut Document, at| counts(doc, at, it.added, it.removed, 0)}
        </button>
    );
}

/// What is not text, or has no lines that changed.
fn about(doc: &mut Document, at: NodeId, it: &FileChange) -> NodeId {
    let size = nova_desk::words::file_size;
    let sizes = it.size.map(|(old, new)| match (old, new) {
        (0, new) => size(new),
        (old, 0) => format!("It had {}", size(old)),
        (old, new) => format!("{} before, {} now", size(old), size(new)),
    });
    let kind = match it.holds {
        Holds::Text if it.parts.is_empty() && it.note.is_none() => Some(match it.became {
            Became::Moved => "Only its place changed.",
            Became::New => "It is empty.",
            _ => "No line of it changed.",
        }),
        Holds::Picture => Some("A picture."),
        Holds::Binary => Some("Not text, so there are no lines to show."),
        _ => None,
    };
    let all = [kind.map(str::to_owned), it.note.clone(), sizes].into_iter().flatten();
    ui!(retain doc, at =>
        <div class="ch-about-in">for (i, words) in all.enumerate(), key = i { <p class="ch-quiet">{words}</p> }</div>
    )
}

/// What the engine calls it, said the other way round.
fn takes_back(it: &str) -> String {
    match (it.strip_prefix("Drop "), it.strip_prefix("Keep "), it.strip_prefix("Do not keep ")) {
        (Some(what), ..) => format!("Bring back {what}"),
        (_, Some(what), _) => format!("Leave out {what} again"),
        (.., Some(what)) => format!("Pick {what} again"),
        _ => format!("Take back: {it}"),
    }
}

/// What stands in the bar at the foot.
enum Bar {
    /// The message, and what the button says.
    Commit(String),
    /// Why nothing can be committed, and what would help.
    No(String, Needs),
    /// Everything is committed, and so many commits are only here.
    Push(usize),
    /// They are there too, and somebody could be asked to take them in.
    Ask,
    /// The next step of the pull request, with the newest commit there.
    Next(Next, String),
    See(String),
}

fn bar(look: &Look, pull: Option<&Pull>) -> Option<Bar> {
    let push = if goes_on_with(look) { " and push" } else { "" };
    if look.commit.no.is_none() {
        let all = look.parts - look.committed;
        let some = if look.kept < all { format!(" {} of {all}", look.kept) } else { String::new() };
        return Some(Bar::Commit(format!("Commit{some}{push}")));
    }
    if look.commit.all {
        return Some(Bar::Commit(format!("Commit{push}")));
    }
    let open = look.files.iter().any(|f| f.holds != Holds::Large && !decided(f));
    if let Some(no) = look.commit.no.clone().filter(|_| open) {
        return Some(Bar::No(no, look.commit.needs));
    }
    let out = look.out.as_ref()?;
    if let Some(all) = out.push.as_ref().filter(|it| !it.is_empty()) {
        return Some(Bar::Push(all.len()));
    }
    if let Some(url) = &out.url {
        // One that has other commits than this folder has to be looked at first.
        let next = pull.filter(|it| it.head == out.head).and_then(|it| Some(Bar::Next(it.next?, it.head.clone())));
        return Some(next.unwrap_or_else(|| Bar::See(url.clone())));
    }
    (goes_on_with(look) && out.no.is_none() && !out.title.is_empty()).then_some(Bar::Ask)
}

/// What to do with what was read: one bar that floats over the end of the page.
fn foot(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId, may: bool) {
    let look = pane.look.as_deref().filter(|_| may);
    let bar = look.and_then(|it| bar(it, pane.pull.it.as_deref()));
    let into = pane.pull.it.as_ref().map_or("", |it| &it.into);
    let undone = look.and_then(|it| it.undo.as_deref()).filter(|_| pane.undone).map(takes_back);
    let trouble = pane.trouble.as_deref().filter(|_| look.is_some());
    let acts =
        |it: &DoChanges| matches!(it, DoChanges::Push { .. } | DoChanges::Publish { .. } | DoChanges::Next { .. });
    let sends = pane.sent.is_some()
        || pane.doing.as_ref().is_some_and(|it| matches!(&it.act, nova_model::Act::Changes(it) if acts(it)));
    let busy = pane.doing.is_some() || pane.sent.is_some();
    let branch = look.and_then(|it| it.branch.as_deref()).filter(|_| !matches!(bar, Some(Bar::No(..)) | None));
    let go = |says: &str| if sends { "Sending".to_owned() } else { says.to_owned() };
    let (id, off) = (|what: &str| format!("changes-{what}-{thing}"), pane.message.trim().is_empty());
    ui!(retain doc, at =>
        <div class="ch-foot-in">
            if let Some(back) = &undone {
                <div class="glass floats opens-over ch-back" role="status">
                    <span>"Undone"</span>
                    <button id={id("back")} class="act bare" aria-label={back.clone()} on:click={press(move |n| bring_back(n, thing))}>"Bring back"</button>
                </div>
            }
            if let Some(lacks) = &pane.lacks { <p class="glass floats ch-lacks" role="status">{lacks}</p> }
            if bar.is_some() || trouble.is_some() {
                <div class="ch-bar">
                    if let Some(trouble) = trouble { <p class="ch-trouble" role="alert">{trouble}</p> }
                    if let Some(bar) = &bar { <div class="ch-bar-in" class:tall={pane.message.contains('\n') || pane.message.len() > SHORT}>
                        match bar {
                            Bar::Commit(_) => { {|doc: &mut Document, at| message(doc, at, pane, thing)} }
                            Bar::No(_, Needs::Name) => <input id={id("who")} class="ch-message" placeholder="Your name and email, for your commits" aria-label="Your name and email, for your commits"
                                on:keydown={move |doc: &mut Document, ev: &mut Event| ends(doc, ev, move |n, who| { if let Some(who) = who.filter(|it| !it.trim().is_empty()) { act(n, DoChanges::Ready { thing, who }) } n.focus_box(); })}/>,
                            Bar::No(no, _) => <p class="ch-says">{no}</p>,
                            Bar::Push(n) => <p class="ch-says">{format!("{} to push", words::many(*n, "commit", "commits"))}</p>,
                            Bar::Ask => <p class="ch-says">"Pushed"</p>,
                            Bar::Next(next, _) => <p class="ch-says">{match next {
                                Next::Ready => "A draft".to_owned(),
                                Next::Merge => format!("Into {into}"),
                                Next::Later => format!("As soon as GitHub lets it into {into}."),
                                Next::NotLater => format!("It goes into {into} as soon as GitHub lets it."),
                            }}</p>,
                            Bar::See(_) => <p class="ch-says">"In the pull request"</p>,
                        }
                        if let Some(branch) = branch {
                            if pane.branch {
                                {|doc: &mut Document, at| new_branch(doc, at, pane, thing)}
                            } else {
                                <button id={id("where")} class="act bare ch-soft ch-where-to" aria-haspopup="menu" title={branch.to_owned()} aria-label={format!("Branch {branch}")}
                                    on:click={press(move |n| whereto(n, thing))}><span class="fades">{branch}</span><i:{Icon::ChevronDown12} class="caret"/></button>
                            }
                        }
                        match bar {
                            Bar::Commit(says) => <span class="ch-commits">if look.is_some_and(goes_on_with) { <button id={id("only")} class="act bare ch-soft" title="Commit without a push" disabled={busy || off} on:click={press(move |n| { commit(n, thing); n.focus_box(); })}>"Only commit"</button> }
                                <button id={id("commit")} class="act main large ch-go" disabled={busy || off} on:click={press(move |n| { commit_and_push(n, thing); n.focus_box(); })}>{go(says)}</button></span>,
                            Bar::Push(_) => <button id={id("push")} class="act main large ch-go" disabled={busy} on:click={press(move |n| { push(n, thing); n.focus_box(); })}>{go("Push")}</button>,
                            Bar::Ask => <button id={id("publish")} class="act main large ch-go" disabled={busy} on:click={press(move |n| { publish(n, thing); n.focus_box(); })}>{go("Open a pull request")}</button>,
                            Bar::Next(next, head) => <button id={id("next")} class="act main large ch-go" disabled={busy || !pane.pull.ripe} on:click={{
                                let (next, head) = (*next, head.clone());
                                press(move |n| { act(n, DoChanges::Next { thing, head: head.clone(), next }); n.focus_box(); })
                            }}>{go(match next {
                                Next::Ready => "Mark it ready",
                                Next::Merge => "Merge",
                                Next::Later => "Merge later",
                                Next::NotLater => "Do not merge",
                            })}</button>,
                            Bar::See(url) => <button id={id("see")} class="act main large ch-go" on:click={{
                                let url = url.clone();
                                press(move |n| see(n, url.clone()))
                            }}>"See it"</button>,
                            Bar::No(_, Needs::History) => <button id={id("start")} class="act main large ch-go" disabled={busy} on:click={press(move |n| { act(n, DoChanges::Ready { thing, who: String::new() }); n.focus_box(); })}>"Start one"</button>,
                            Bar::No(..) => {}
                        }
                    </div> }
                </div>
            }
        </div>
    );
    doc.toggle_class(at, "over", bar.is_some() || trouble.is_some());
}

/// The name of the branch in which the work goes on. Enter makes it.
fn new_branch(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId) -> NodeId {
    let begun = doc.get_element_by_id(&branch_id(thing)).is_some();
    let node = ui!(retain doc, at =>
        <input id={branch_id(thing)} class="types ch-branch" aria-label="Name of the new branch"
            on:keydown={move |doc: &mut Document, ev: &mut Event| ends(doc, ev, move |n, name| { name_branch(n, thing, false, name); n.focus_box(); })}
            on:blur={move |doc: &mut Document, _: &mut Event| hand(doc, move |n| name_branch(n, thing, false, None))}/>
    );
    if !begun {
        doc.set_input_value(node, &branch_name(&pane.message));
    }
    node
}

/// What the commit says: one line, and all of it for who writes there. Enter commits, Shift and Enter make a line.
fn message(doc: &mut Document, at: NodeId, pane: &Pane, thing: ThingId) -> NodeId {
    let node = ui!(retain doc, at =>
        <textarea id={message_id(thing)} class="ch-message" rows="1" placeholder="What the commit says" aria-label="What the commit says"
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| if let Some(pane) = n.my::<Changes>().panes.get_mut(&thing) { pane.message = text })}
            on:keydown={move |doc: &mut Document, ev: &mut Event| ends(doc, ev, move |n, text| { if text.is_some() { commit_and_push(n, thing) } n.focus_box(); })}
            on:blur={|doc: &mut Document, ev: &mut Event| doc.scroll_to(ev.current, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto)}></textarea>
    );
    holds(doc, &message_id(thing), &pane.message);
    node
}
