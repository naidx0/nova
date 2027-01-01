//! Keys while a page is in front. Nova's own always win; what is left goes to the page.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use nova_desk::{Command, Side};
use nova_model::ThingId;
use nova_pages::{Chord, PageId, Pages};
use stencil_ui::{Document, Event, InputEvent, Key, Modifiers, NodeId, Physical};

use super::{back, edit_address, front, loads, page, page_mut, seen, signed, view, web, wishes};
use crate::keys::desk_key;
use crate::nova::Nova;
use crate::press::hand;

const ESCAPE: u32 = 0x1b;

/// What a key does with the page in front.
type Does = fn(&mut Nova, ThingId);
const BACK: Does = |nova, thing| {
    #[cfg(test)]
    web(nova).did(thing, "back");
    back(nova, thing);
};
const FORWARD: Does = |nova, thing| tells(nova, thing, "forward", Pages::forward);

fn tells(nova: &mut Nova, thing: ThingId, _how: &str, does: fn(&Pages, PageId)) {
    #[cfg(test)]
    web(nova).did(thing, _how);
    seen(nova).with(thing, does);
}
const NEXT: Does = |nova, thing| view::next(nova, thing, false);
const BEFORE: Does = |nova, thing| view::next(nova, thing, true);

fn zoom(nova: &mut Nova, thing: ThingId, by: f64) {
    #[cfg(test)]
    web(nova).did(thing, if by > 1.0 { "larger" } else { "smaller" });
    let zoom = page(nova, thing).map_or(1.0, |p| p.zoom);
    seen(nova).with(thing, |pages, id| pages.zoom(id, zoom * by));
}

/// What a page can be told by a key.
pub(super) fn does(key: Key, mods: Modifiers) -> Option<Does> {
    if mods.alt {
        return None;
    }
    let ctrl = mods.primary || mods.secondary;
    let mac = cfg!(target_os = "macos") && mods.primary && !mods.shift;
    Some(match (key.lowercase(), ctrl) {
        (Key::Char('['), _) if mac => BACK,
        (Key::Char(']'), _) if mac => FORWARD,
        (Key::Char('p'), true) if !mods.shift => |nova, thing| tells(nova, thing, "prints", Pages::print),
        (Key::Char('s'), true) if !mods.shift => |nova, thing| tells(nova, thing, "saves", Pages::save),
        (Key::Char('0'), true) if !mods.shift => {
            |nova, thing| tells(nova, thing, "own size", |pages, id| pages.zoom(id, 1.0))
        }
        (Key::Char('l'), true) if mods.shift => signed::key,
        (Key::Char('l'), true) | (Key::F(6), _) => edit_address,
        (Key::Char('r'), true) if mods.shift => view::afresh,
        // What is marked there, or the page, to an agent.
        (Key::Char('j'), true) if mods.shift => |nova, thing| tells(nova, thing, "gives", Pages::gives),
        (Key::F(11), _) if !cfg!(target_os = "macos") => |nova, _| nova.system(stencil_window::Host::toggle_fullscreen),
        (Key::Char('q'), true) if !cfg!(target_os = "macos") && !mods.alt => {
            |nova, _| crate::over::larges::all_close(nova)
        }
        (Key::F(5), _) if mods.shift || ctrl => view::afresh,
        (Key::Char('r'), true) | (Key::F(5), _) => view::again,
        (Key::Char('+' | '='), true) => |nova, thing| zoom(nova, thing, 1.1),
        (Key::Char('-'), true) => |nova, thing| zoom(nova, thing, 1.0 / 1.1),
        (Key::Char('f'), true) => view::find,
        (Key::Char('g'), true) | (Key::F(3), _) => {
            if mods.shift {
                BEFORE
            } else {
                NEXT
            }
        }
        _ => return None,
    })
}

pub(super) fn command(key: Key, mods: Modifiers) -> Option<Command> {
    nova_desk::command(desk_key(key, mods, false)?)
}

/// A key as the window would hear it, out of the number that Windows has for it.
fn typed(chord: Chord) -> Option<(Key, Modifiers)> {
    let key = match chord.key {
        0x09 => Key::Tab,
        0x0d if chord.ctrl => Key::Enter,
        ESCAPE => Key::Escape,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x54 if chord.alt && !chord.ctrl => Key::Char('t'),
        letter @ (0x30..=0x39 | 0x41..=0x5a) if chord.ctrl => Key::Char(char::from_u32(letter)?.to_ascii_lowercase()),
        f @ 0x70..=0x7b => Key::F((f - 0x6f) as u8),
        0x6b | 0xbb if chord.ctrl => Key::Char('+'),
        0x6d | 0xbd if chord.ctrl => Key::Char('-'),
        0xbc if chord.ctrl => Key::Char(','),
        _ => return None,
    };
    Some((key, Modifiers { primary: chord.ctrl, shift: chord.shift, alt: chord.alt, ..Modifiers::default() }))
}

/// The two keys that some keyboards have for a browser. The kit has no name for them.
fn turns(chord: Chord) -> Option<Does> {
    match chord.key {
        0xa6 => Some(BACK),
        0xa7 => Some(FORWARD),
        _ => None,
    }
}

/// Something fills the window, and Escape puts it back.
pub static LARGE: AtomicBool = AtomicBool::new(false);

/// Whether the window keeps this key although a page has the keyboard. Escape is the page's: with the keyboard there,
/// nothing of the window is open. Only what fills the window goes back with it.
pub fn ours(chord: Chord) -> bool {
    if chord.key == ESCAPE {
        return LARGE.load(Relaxed);
    }
    // Sites print, save and make letters bold or slanted in their own way. The engine of Windows does both by itself, and on a Mac the key comes back.
    let sites = matches!(chord, Chord { key: 0x42 | 0x49 | 0x50 | 0x53, ctrl: true, shift: false, alt: false });
    turns(chord).is_some()
        || !sites && typed(chord).is_some_and(|(key, mods)| does(key, mods).is_some() || command(key, mods).is_some())
}

/// The page had the keyboard and the window kept this key: it hears it as if it had been there itself.
pub fn from_page(nova: &mut Nova, chord: Chord) {
    if chord.key == 0x11 && !chord.ctrl {
        // The Tab press may still be waiting in the document's queue.
        return nova.later(|doc, _| hand(doc, on_key_up));
    }
    if let Some((thing, does)) = front(nova).zip(turns(chord)) {
        return does(nova, thing);
    }
    let Some((key, mods)) = typed(chord) else { return };
    // The window has to hear when Ctrl is let go.
    if matches!(command(key, mods), Some(Command::LastTab | Command::LastTabBack)) {
        web(nova).ctrl = true;
    }
    nova.later(move |doc, _| {
        doc.handle_input(InputEvent::KeyDown { key, mods, repeat: false, physical: Physical::default() });
    });
}

/// Ctrl was let go. A page may have the keyboard again.
pub fn on_key_up(nova: &mut Nova) {
    nova.act(nova_desk::Desk::ctrl_up);
    if seen(nova).ctrl {
        web(nova).ctrl = false;
    }
}

/// Whether a page has the keyboard now. What it leaves comes to the window as every key does, and belongs to the menu of
/// the system: what is marked there, copied or undone is the page's.
pub fn paged(doc: &Document) -> bool {
    doc.native_slots().iter().any(|slot| slot.keyboard)
}

/// The kit has to know it too: without that no such key ever comes to the menu.
pub fn has(doc: &mut Document, page: Option<NodeId>) {
    let changes: Vec<_> = doc
        .native_slots()
        .iter()
        .filter(|slot| slot.keyboard != (Some(slot.node) == page))
        .map(|slot| slot.node)
        .collect();
    for node in changes {
        doc.native_slot_mut(node).into_iter().for_each(|slot| slot.keyboard ^= true);
    }
}

/// True when the page in front is what this key is for.
pub fn key(doc: &mut Document, ev: &mut Event) -> bool {
    let Some(key) = ev.key else { return false };
    let is_here = |what: &str| doc.query_all(what).is_ok_and(|all| !all.is_empty());
    if doc.top_layer().is_some() || !is_here(".pane.on .web") {
        return false;
    }
    let mods = ev.mods;
    if key == Key::Escape
        && [".page-over", ".page-types", ".page-sign"].iter().any(|it| is_here(&format!(".pane.on {it}")))
    {
        ev.prevent();
        hand(doc, |n| front(n).into_iter().for_each(|thing| escape(n, thing)));
        return true;
    }
    // At the end of the panes the same keys go through where the page has been.
    let side = match command(key, mods) {
        Some(Command::Pane(side @ (Side::Left | Side::Right))) => Some(side),
        // The page grows, and not the window, and has its own size again.
        Some(Command::Size(_) | Command::Control) | None => None,
        Some(_) => return false,
    };
    let does = does(key, mods);
    if side.is_none() && does.is_none() {
        return false;
    }
    ev.prevent();
    hand(doc, move |n| {
        let Some(thing) = front(n) else { return };
        match (side, does) {
            (Some(side), _) if n.desk.has_pane(side) => {
                n.act(|d| d.run(Command::Pane(side)));
                n.focus_box();
            }
            (Some(Side::Left), _) => BACK(n, thing),
            (Some(_), _) => FORWARD(n, thing),
            (_, Some(does)) => does(n, thing),
            _ => {}
        }
    });
    true
}

/// What lies over the page goes, the topmost first.
pub fn escape(nova: &mut Nova, thing: ThingId) {
    let Some(page) = page_mut(nova, thing) else { return };
    if page.asks.is_some() {
        view::answer(nova, thing, false, None);
    } else if std::mem::take(&mut page.types) {
        // The address stands there again.
        page.line = None;
    } else if page.find.take().is_some() {
        seen(nova).with(thing, |pages, id| pages.find(id, ""));
    } else if page.does_now.take().is_some() {
        // The page has the keyboard again.
    } else if wishes::asks(nova, thing) {
        return wishes::answer(nova, thing, false);
    } else if wishes::read(nova, thing) {
        // The page has the keyboard again.
    } else if signed::escape(nova, thing) {
        return;
    } else {
        loads::done(nova, thing);
    }
    nova.focus_box();
}
