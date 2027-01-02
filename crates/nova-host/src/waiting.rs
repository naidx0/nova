//! Messages that nobody has read: the person changes their words and their order. All of it is one write with the look at
//! whether they still wait, and `turn::claim` is the other side of that race.

use nova_model::{
    Body, Item, ItemId, NoCode, Said, Sent, ThingId, Who,
    rooms::Chosen,
    waiting::{DoWaiting, Held, SILENT, Words},
};
use nova_store::{Result, Write};
use uuid::Uuid;

use crate::acts::{self, LONG, Then};
use crate::tools::refuse;
use crate::turn::{Attempt, Order};
use crate::words;
use crate::{mends, rooms};

const READ: &str = "It was already read.";
const ELSEWHERE: &str = "It's being edited in another window.";

/// A message of the person in this session.
fn own(w: &Write, thing: ThingId, item: ItemId) -> Result<(Item, Said)> {
    if let Some(it) = w.item(item)?.filter(|it| it.thing == thing)
        && let Body::Said(said) = it.body.clone()
        && said.by == Who::Me
    {
        return Ok((it, said));
    }
    refuse(NoCode::Invalid, "This isn't your message.")
}

fn put(w: &mut Write, item: Item, said: Said) -> Result<()> {
    rooms::reworded(w, item.thing, item.id, &said)?;
    w.put_item(Item { body: Body::Said(said), ..item })
}

/// The same words, or new ones, in a message of their own.
fn add(w: &mut Write, thing: ThingId, said: Said) -> Result<Item> {
    let id = ItemId::new();
    rooms::reworded(w, thing, id, &said)?;
    w.add(thing, id, None, Body::Said(said))
}

/// It goes where it stands now, into a running turn when it was meant for that.
fn goes(w: &mut Write, thing: ThingId, item: ItemId) -> Result<Then> {
    acts::goes_on(w, thing)?;
    rooms::asks(w, thing, false)?;
    looks_at(w, thing, item)
}

/// Its words are new, and whoever was to say the old ones into the running turn does not know these.
fn looks_at(w: &Write, thing: ThingId, item: ItemId) -> Result<Then> {
    let it = w.item(item)?.filter(|it| it.stands.is_none());
    Ok(Some((thing, it.map_or(Order::Look, |it| Order::Steer(Attempt::of(&it))))))
}

fn mine(w: &Write, thing: ThingId, item: ItemId, by: Uuid) -> Result<bool> {
    let held = w.thing(thing)?.and_then(|it| it.waiting.held);
    Ok(held.is_some_and(|it| it.item == item && it.by == by))
}

fn lets_go(w: &mut Write, thing: ThingId) -> Result<()> {
    w.change_thing(thing, |it| it.waiting.held = None)
}

fn says(said: &mut Said, words: Words) {
    said.becomes(words.text);
    said.files = words.files;
    if words.pick.is_some() {
        said.pick = words.pick;
    }
}

fn fits(words: &Words) -> Result<()> {
    if words.text.trim().is_empty() && words.files.is_empty() {
        return refuse(NoCode::Invalid, "Nothing to send.");
    }
    if words.text.len() + words::files_size(&words.files) > LONG {
        return refuse(NoCode::Invalid, "This message is too long. Put it in a file and attach that.");
    }
    Ok(())
}

/// As `Waiting::now`.
pub fn now(w: &Write, thing: ThingId, item: ItemId) -> Result<ItemId> {
    Ok(w.thing(thing)?.map_or(item, |it| it.waiting.now(item)))
}

pub fn perform(w: &mut Write, thing: ThingId, does: &DoWaiting) -> Result<Then> {
    let mut does = does.clone();
    if let DoWaiting::Hold { item, .. } | DoWaiting::Keep { item, .. } | DoWaiting::LetGo { item, .. } = &mut does {
        *item = now(w, thing, *item)?;
    }
    match &does {
        DoWaiting::Hold { item, by, draft } => {
            let (it, said) = own(w, thing, *item)?;
            if !is_open(&it) {
                return refuse(NoCode::Late, READ);
            }
            let there = said.sent == Sent::Starting;
            let before = w.thing(thing)?.and_then(|it| it.waiting.held);
            if let Some(held) = &before {
                let other = w.item(held.item)?.filter(|it| it.id != *item);
                let open = other.as_ref().is_some_and(is_open);
                // Of another message there may be words that are nowhere else. Its own window has them, or gets them first.
                let lost = held.by != *by && other.is_some_and(|it| !has(&it, &held.draft));
                if open || lost || held.by != *by && w.now - held.at < SILENT {
                    return refuse(NoCode::Late, ELSEWHERE);
                }
            }
            let again = before.as_ref().is_some_and(|held| held.item == *item);
            let before = before.filter(|held| held.item == *item);
            let kept = before.as_ref().and_then(|held| held.agreed().cloned());
            let was = before.and_then(|held| held.was);
            let (draft, done, read) = (draft.clone(), false, false);
            let held = Held { item: *item, by: *by, at: w.now, draft, done, read, was, kept };
            w.change_thing(thing, |it| it.waiting.held = Some(Box::new(held)))?;
            if again {
                return Ok(None);
            }
            // Whoever was about to hand it over holds an older one, and finds that out as it takes it.
            put(w, it, said)?;
            Ok(Some((thing, if there { Order::TakeBack(*item) } else { Order::Look })))
        }
        DoWaiting::Keep { item, by, words } => {
            fits(words)?;
            let (it, mut said) = own(w, thing, *item)?;
            if !is_open(&it) {
                return refuse(NoCode::Late, READ);
            }
            if !mine(w, thing, *item, *by)? {
                return refuse(NoCode::Late, ELSEWHERE);
            }
            if said.sent == Sent::Starting {
                // Its program has not said yet whether it was read: `came_back`.
                w.change_thing(thing, |it| {
                    if let Some(held) = &mut it.waiting.held {
                        (held.draft, held.done, held.kept) = (words.clone(), true, None);
                    }
                })?;
                return Ok(None);
            }
            says(&mut said, words.clone());
            lets_go(w, thing)?;
            if said.sent == Sent::NotSent {
                return acts::send_again(w, Item { body: Body::Said(said), ..it });
            }
            put(w, it, said)?;
            goes(w, thing, *item)
        }
        DoWaiting::LetGo { item, by } => {
            let held = w.thing(thing)?.and_then(|it| it.waiting.held).filter(|it| it.item == *item);
            // Its draft was collected already, by another window.
            let Some(held) = held else { return refuse(NoCode::Late, READ) };
            if held.by != *by && w.now - held.at < SILENT {
                return refuse(NoCode::Late, ELSEWHERE);
            }
            let (it, mut said) = own(w, thing, *item)?;
            // Its agent read the old words before that, so the agreed ones are in no message and in no box.
            let late = !is_open(&it) && held.kept.as_ref().is_some_and(|kept| !has(&it, kept));
            if said.sent == Sent::Starting || late {
                w.change_thing(thing, |it| {
                    let as_it_was = Words { text: said.text, files: said.files, pick: said.pick };
                    let draft = held.agreed().cloned().unwrap_or(as_it_was);
                    if let Some(held) = &mut it.waiting.held {
                        (held.draft, held.done, held.kept) = (draft, true, None);
                    }
                })?;
                return Ok(None);
            }
            lets_go(w, thing)?;
            if let Some(kept) = held.kept.filter(|_| is_open(&it)) {
                says(&mut said, kept);
                put(w, it, said.clone())?;
            }
            if said.sent == Sent::Waiting { goes(w, thing, *item) } else { Ok(None) }
        }
        DoWaiting::TooLate { item, goes: sends } => {
            let (it, said) = own(w, thing, *item)?;
            // Of two windows one was quicker.
            let held =
                w.thing(thing)?.and_then(|it| it.waiting.held).filter(|held| held.item == *item && !is_open(&it));
            let Some(held) = held else { return refuse(NoCode::Late, READ) };
            lets_go(w, thing)?;
            if !sends {
                return Ok(None);
            }
            fits(&held.draft)?;
            let mut new = Said { sent: Sent::Waiting, left_out: false, chosen: vec![], answers: vec![], ..said };
            says(&mut new, held.draft);
            let id = add(w, thing, new)?.id;
            goes(w, thing, id)
        }
        DoWaiting::Order { items } => {
            let all = w.unfinished(thing)?;
            let waits = |id: &ItemId| all.iter().any(|it| it.id == *id && is_waiting(it));
            let mut order: Vec<ItemId> = vec![];
            for item in items.iter().filter(|it| waits(it)) {
                if !order.contains(item) {
                    order.push(*item);
                }
            }
            // What does not wait now may wait again, and then it stands behind the one that it stood behind.
            let all = places(w, thing)?;
            for (n, id) in all.iter().enumerate().filter(|(_, id)| !waits(id)) {
                let before = all[..n].iter().rev().find_map(|it| order.iter().position(|to| to == it));
                order.insert(before.map_or(0, |at| at + 1), *id);
            }
            w.change_thing(thing, |it| it.waiting.order = order)?;
            Ok(Some((thing, Order::Look)))
        }
        DoWaiting::Join { item, with } => {
            let ((it, mut said), (to, mut all)) = (own(w, thing, *item)?, own(w, thing, *with)?);
            if item == with || !is_waiting(&it) || !is_waiting(&to) {
                return refuse(NoCode::Late, READ);
            }
            let held = w.thing(thing)?.map(|it| it.waiting).unwrap_or_default();
            if held.holds(*item) || held.holds(*with) {
                return refuse(NoCode::Late, ELSEWHERE);
            }
            if said.pick != all.pick {
                return refuse(NoCode::Invalid, "They are for different models.");
            }
            let mut words = Words { text: all.text.clone(), files: all.files.clone(), pick: None };
            if !words.text.is_empty() && !said.text.is_empty() {
                words.text.push_str("\n\n");
            }
            words.text.push_str(&said.text);
            words.files.extend(said.files.iter().filter(|it| !all.files.contains(it)).cloned());
            fits(&words)?;
            let behind = words.text.len() - said.text.len();
            says(&mut all, words);
            all.chosen.extend(said.chosen.iter().cloned().map(|it| Chosen { at: it.at + behind, ..it }));
            said.sent = Sent::TakenBack;
            put(w, to, all)?;
            put(w, it, said)?;
            mends::joins(w, thing, *item, *with)?;
            looks_at(w, thing, *with)
        }
        DoWaiting::Back { item } => {
            let (it, mut said) = own(w, thing, *item)?;
            if said.left_out {
                // Its agent has the old one and passes over it.
                let new = Said { sent: Sent::Waiting, left_out: false, chosen: vec![], answers: vec![], ..said };
                let id = add(w, thing, new)?.id;
                takes_place(w, &it, id)?;
                return goes(w, thing, id);
            }
            if said.sent != Sent::TakenBack {
                return refuse(NoCode::Late, "It's already back.");
            }
            said.sent = Sent::Waiting;
            let n = it.n;
            put(w, it, said)?;
            rooms::asks_again(w, thing, n)?;
            goes(w, thing, *item)
        }
    }
}

fn has(it: &Item, words: &Words) -> bool {
    matches!(&it.body, Body::Said(said) if said.text == words.text && said.files == words.files)
}

pub fn is_waiting(it: &Item) -> bool {
    matches!(&it.body, Body::Said(said) if said.sent == Sent::Waiting)
}

/// Not read as far as anybody knows. The turn before it may have gone wrong while it was changed: then it was never sent.
fn is_open(it: &Item) -> bool {
    let Body::Said(said) = &it.body else { return false };
    matches!(said.sent, Sent::Waiting | Sent::NotSent) || it.stands.is_some() && said.sent == Sent::Starting
}

/// "Send now" goes past the one that is being changed, also when nothing runs that it would go into.
pub fn sent_now(w: &mut Write, item: &Item) -> Result<()> {
    let Some(held) = w.thing(item.thing)?.and_then(|it| it.waiting.held) else { return Ok(()) };
    if held.item == item.id {
        if held.done || w.now - held.at < SILENT {
            return refuse(NoCode::Late, ELSEWHERE);
        }
        lets_go(w, item.thing)?;
    }
    let mut order = places(w, item.thing)?;
    order.retain(|id| *id != item.id);
    order.insert(0, item.id);
    w.change_thing(item.thing, |it| it.waiting.order = order)?;
    acts::goes_on(w, item.thing)
}

/// All that waits, as it goes. What goes again was there before all others, and its agent may have begun with it.
pub fn in_order(w: &Write, thing: ThingId) -> Result<Vec<Item>> {
    let mut all: Vec<_> = w.unfinished(thing)?.into_iter().filter(is_waiting).collect();
    if let Some(it) = w.thing(thing)?.filter(|it| !it.waiting.order.is_empty()) {
        all.sort_by_key(|item| it.waiting.place(item.id));
    }
    if let Some(first) = mends::is_first(w, thing)? {
        all.sort_by_key(|item| item.id != first);
    }
    Ok(all)
}

/// Whom the message is for that goes next.
pub fn next_for(w: &Write, thing: ThingId) -> Result<Option<nova_model::Pick>> {
    let next = in_order(w, thing)?.into_iter().next();
    Ok(next.and_then(|item| if let Body::Said(said) = item.body { said.pick } else { None }))
}

/// All that is in the turn unread, waits, or was taken away and may come back, each at its place.
fn places(w: &Write, thing: ThingId) -> Result<Vec<ItemId>> {
    let named = w.thing(thing)?.map(|it| it.waiting.order).unwrap_or_default();
    let open: Vec<_> = w.unfinished(thing)?.into_iter().filter(is_open).collect();
    if open.is_empty() {
        return Ok(vec![]);
    }
    let new = |waits| open.iter().filter(move |it| is_waiting(it) == waits).map(|it| it.id);
    let mut all: Vec<_> = new(false).filter(|id| !named.contains(id)).collect();
    for id in &named {
        let back = |it: &Item| matches!(&it.body, Body::Said(it) if it.left_out || it.sent == Sent::TakenBack);
        if open.iter().any(|it| it.id == *id) || w.item(*id)?.is_some_and(|it| back(&it)) {
            all.push(*id);
        }
    }
    all.extend(new(true).filter(|id| !named.contains(id)));
    Ok(all)
}

/// Before one is taken away: where it stood is known when it comes back, whatever is moved meanwhile.
pub fn keeps_places(w: &mut Write, thing: ThingId) -> Result<()> {
    let all = places(w, thing)?;
    if all.len() > 1 { w.change_thing(thing, |it| it.waiting.order = all) } else { Ok(()) }
}

/// Its words are in another message now, which stands where it stood.
fn takes_place(w: &mut Write, old: &Item, new: ItemId) -> Result<()> {
    let mut all = places(w, old.thing)?;
    all.retain(|id| *id != new);
    if all.is_empty() {
        return Ok(());
    }
    if let Some(at) = all.iter().position(|id| *id == old.id) {
        all[at] = new;
    } else {
        let mut at = 0;
        while at < all.len() && w.item(all[at])?.is_some_and(|it| it.n < old.n) {
            at += 1;
        }
        all.insert(at, new);
    }
    w.change_thing(old.thing, |it| it.waiting.order = all)
}

/// Somebody changes one that waits, or that its agent has not given back yet. It and those behind it stay where they are.
pub fn is_held(w: &Write, thing: ThingId, item: ItemId) -> Result<bool> {
    let Some(held) = w.thing(thing)?.and_then(|it| it.waiting.held) else { return Ok(false) };
    let never_sent = |it: Item| matches!(&it.body, Body::Said(said) if said.sent == Sent::NotSent);
    if w.item(held.item)?.is_none_or(|it| !is_open(&it) || never_sent(it)) {
        return Ok(false);
    }
    let all = places(w, thing)?;
    let at = |id| all.iter().position(|it| *it == id);
    Ok(at(held.item).zip(at(item)).is_some_and(|(held, at)| held <= at))
}

/// It was read while somebody changed it. Every window knows at once that the new words are in no message.
pub fn was_read(w: &mut Write, thing: ThingId, item: &Item) -> Result<()> {
    w.change_thing(thing, |it| {
        if let Some(held) = &mut it.waiting.held {
            held.read = true;
        }
        it.waiting.held.take_if(|held| has(item, &held.draft));
    })
}

/// A message that somebody changes came back out of a running turn, or its agent was told to leave it out. `None`: it was
/// read, and the draft stays until a window has put it into its box.
pub fn came_back(w: &mut Write, thing: ThingId, item: ItemId, left_out: bool) -> Result<Then> {
    let Some(mut held) = w.thing(thing)?.and_then(|it| it.waiting.held).filter(|it| it.item == item) else {
        return Ok(None);
    };
    let Some(mut it) = w.item(item)? else { return Ok(None) };
    let Body::Said(mut said) = it.body.clone() else { return Ok(None) };
    if left_out {
        // The agent has the old one and passes over it, so the new words are a message of their own.
        let new = Said { sent: Sent::Waiting, left_out: false, chosen: vec![], answers: vec![], ..said };
        let old = it;
        it = add(w, thing, new.clone())?;
        takes_place(w, &old, it.id)?;
        (said, held.item, held.was) = (new, it.id, Some(item));
    }
    if said.sent != Sent::Waiting {
        return Ok(None);
    }
    it.stands = None;
    let id = it.id;
    if held.done {
        says(&mut said, held.draft);
        put(w, it, said)?;
        lets_go(w, thing)?;
        return goes(w, thing, id);
    }
    put(w, it, said)?;
    w.change_thing(thing, |it| it.waiting.held = Some(held))?;
    Ok(None)
}
