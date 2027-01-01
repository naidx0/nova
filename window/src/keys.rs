//! Keys that belong to the whole window. What has the keyboard hears a key first; what it leaves comes here.

use std::cell::Cell;
use std::rc::Rc;

use nova_desk::{Command, Key as DeskKey};
use nova_model::ThingId;
use stencil_ui::{Document, EventKind, Key, Modifiers};

use crate::left::change::{self, Named};
use crate::nova::Nova;
use crate::pages;
use crate::press::{drawn, hand};
use crate::{all, control, first};
use crate::{reach, rooms, rove, windows};

#[cfg(test)]
mod tests;

/// A key that is held says so again after a second at the latest. One whose end was never heard, because another window
/// came to the front, counts as let go after this many ms.
const HELD: f64 = 1200.0;

/// Whoever writes in a field that goes writes on for a moment. After a pause of so many ms they begin something new.
const PAUSE: f64 = 1000.0;

/// When the last of those letters came.
struct Late(f64);

/// For who takes a field away in which somebody writes: the letters that still come are for nobody.
pub fn field_went(doc: &mut Document) {
    doc.set_state(doc.root(), Late(doc.now));
}

/// The box of this talk had the Escape that comes to the window now, and whether something is open over that box.
struct Escapes(ThingId, bool);

/// The key that comes now was down already.
struct Held(bool);

/// For who hears it before the window does: whether it only says again that it is down.
pub fn is_held(doc: &Document) -> bool {
    doc.state::<Held>(doc.root()).is_some_and(|it| it.0)
}

/// From the box: once nothing is left that it closes, Escape is for the agent there, or closes the empty half of a split.
pub fn escapes(doc: &mut Document, thing: ThingId) {
    let open = doc.focused().is_some_and(|it| crate::talk::is_open_over(doc, it));
    doc.set_state(doc.root(), Escapes(thing, open));
}

pub fn listen(doc: &mut Document) {
    let root = doc.root();
    // Before anything hears the key: a menu closes itself, and is gone when the same Escape comes here.
    let over = Rc::new(Cell::new((false, false)));
    let lies = over.clone();
    let down = Rc::new(Cell::new(None));
    let up = down.clone();
    doc.on_capture_event(root, EventKind::KeyDown, move |doc, ev| {
        lies.set((doc.top_layer().is_some(), control::settings_on_top(doc)));
        let was = down.replace(ev.key.map(|key| (key, doc.now)));
        let held = was.is_some_and(|(key, at)| Some(key) == ev.key && doc.now - at < HELD);
        doc.set_state(doc.root(), Held(held));
    });
    doc.on(root, EventKind::KeyDown, move |doc, ev| {
        let held = is_held(doc);
        let from = doc.take_state::<Escapes>(doc.root()).filter(|_| !held);
        // What lies over the window closes first, and the kit does that.
        if let (Some(Key::Escape), (true, settings)) = (ev.key, over.get()) {
            if settings {
                control::settings::leaves_what_was_found(doc, ev);
            }
            return;
        }
        let paged = pages::paged(doc);
        if rove::choices(doc, ev) || control::key(doc, ev, held) || pages::key(doc, ev) || first::key(doc, ev, held) || !paged && all::key(doc, ev) {
            return;
        }
        if !paged && crate::talk::by_page::key(doc, ev) {
            return ev.prevent();
        }
        // A Mac has a key of its own for that.
        if !cfg!(target_os = "macos") && ev.key == Some(Key::F(11)) {
            ev.prevent();
            return hand(doc, |n| n.system(stencil_window::Host::toggle_fullscreen));
        }
        // The menu of a Mac has it. In a terminal it is the shell's, and Nova's with Shift.
        if !cfg!(target_os = "macos") && matches!(ev.key, Some(Key::Char('q' | 'Q'))) && ev.mods.primary && !ev.mods.alt {
            ev.prevent();
            return hand(doc, crate::over::larges::all_close);
        }
        // Another name for the one in front.
        if ev.key == Some(Key::F(2)) {
            ev.prevent();
            return hand(doc, |n| {
                if let Some(id) = n.here() {
                    change::name(n, Named::Session(id));
                }
            });
        }
        let (s, mods) = (matches!(ev.key, Some(Key::Char('s' | 'S'))), ev.mods);
        if s && mods.primary && mods.shift && !mods.alt {
            ev.prevent();
            return hand(doc, rooms::share_front);
        }
        let writes = doc.focused().is_some_and(|it| doc.matches(it, "textarea, input"));
        let key = ev.key.and_then(|key| desk_key(key, ev.mods, writes));
        if let Some((key, command)) = key.and_then(|key| Some((key, nova_desk::command(key)?))) {
            ev.prevent();
            // What lies over the window goes first, and nothing under it.
            if command == Command::Close && doc.dismiss_top_layer() {
                return;
            }
            return hand(doc, move |n| {
                // It ends no turn: the agent hears that the window was taken. Nor does what closes the Inbox beside it.
                if key.name == "escape" && (windows::escape(n) || control::beside::escape(n)) {
                    return;
                }
                // Nor what closes who helps, or what a command says, over the box.
                if let Some(Escapes(thing, true)) = from
                    && crate::talk::folds(n, thing)
                {
                    return;
                }
                let stops = from.filter(|_| !n.desk.escape_closes());
                does(n, key);
                if command == Command::Control {
                    control::front(n);
                }
                if let Some(Escapes(thing, _)) = stops {
                    if n.act(|d| d.leaves_half(thing)) {
                        n.focus_box();
                    } else {
                        n.act(|d| d.escape_in_box(thing));
                    }
                }
            });
        }
        #[cfg(target_os = "macos")]
        if let Some(Key::Char(letter)) = ev.key
            && mods.primary
            && !paged
        {
            match (letter, mods.shift, writes) {
                // The words alone, as in every field of a Mac.
                ('v' | 'V', true, true) => {
                    ev.prevent();
                    hand(doc, words_come);
                }
                // The kit keeps what it has heard, unless one writes. What is not for the marked words is the menu's.
                (it, _, false) if !"acvxz".contains(it.to_ascii_lowercase()) => {
                    ev.prevent();
                    nova_windows::to_menu();
                }
                _ => {}
            }
            return;
        }
        // Letters that nothing took are the start of what the person wants to say.
        // Many need Option for theirs, or AltGr, which comes as Ctrl and Alt.
        let held = mods.secondary || if cfg!(target_os = "macos") { mods.primary } else { mods.primary != mods.alt };
        let letter = matches!(ev.key, Some(Key::Char(_))) && !held;
        if letter && !writes && doc.state::<Late>(doc.root()).is_some_and(|it| doc.now - it.0 < PAUSE) {
            return field_went(doc);
        }
        if letter
            && !writes
            // Nova's glass lies over the pane, so it comes first.
            && let Some(field) = [".reach-place-of textarea", ".pane.on textarea, .pane.on .term-keys, .pane.on .page-types"]
                .into_iter()
                .find_map(|what| drawn(doc, what))
        {
            doc.focus(field);
        }
    });
    doc.on(root, EventKind::KeyUp, move |doc, ev| {
        up.set(None);
        // Ctrl was let go: the tab that Ctrl+Tab came to counts as used.
        if ev.key.and_then(Key::modifier).is_some_and(|held| held.primary || held.secondary) {
            hand(doc, pages::on_key_up);
        }
    });
}

#[cfg(target_os = "macos")]
fn words_come(nova: &mut Nova) {
    let post = nova.post();
    nova.system(move |host| {
        if let Some(words) = host.clipboard_text() {
            post.send(|n| n.later(|doc, _| crate::talk::pastes(doc, words)));
        }
    });
}

/// Keys as they are written on this computer. What goes through the tabs is Ctrl on every one.
pub fn here(keys: &str) -> String {
    if !cfg!(target_os = "macos") || keys.ends_with("Tab") {
        return keys.to_owned();
    }
    // Beside Command T.
    if keys == "Alt+T" {
        return "Ctrl+T".into();
    }
    // Option alone goes by word in every text.
    keys.replace("Ctrl", "Cmd").replace("Alt", "Option+Cmd")
}

/// What this key asks of the desk. Nova comes over whatever is in front.
pub fn does(nova: &mut Nova, key: DeskKey) {
    let command = nova_desk::command(key);
    if command == Some(Command::Nova) {
        return reach::come(nova);
    }
    if command == Some(Command::Inbox) {
        return control::beside::come(nova);
    }
    let was = nova.desk.front();
    if !nova.act(|d| d.press(key)) {
        return;
    }
    // What hangs from something there goes with it. Nova stays, so that one can say "this one", but not before an empty
    // pane: that waits for words.
    let moved = nova.desk.front() != was;
    // Without room for one more session none begins, and then all stays as it is.
    let empty = matches!(command, Some(Command::New(_) | Command::NewHere))
        || moved && matches!(command, Some(Command::Split(_)));
    if empty || moved && !nova.is_open(reach::NAME) {
        nova.shut()
    } else if !moved && was.thing().is_some_and(|it| control::beside::is_over(nova, it)) {
        // The Inbox over the box keeps the keyboard when it has it, as it does at the side.
        nova.later(|doc, _| {
            if !control::beside::has_keys(doc) {
                hand(doc, Nova::focus_box)
            }
        });
    } else {
        nova.focus_box()
    }
}

/// A key as the desk names it, when it is one of those the desk may want. `writes`: a field has the keyboard.
pub fn desk_key(key: Key, mods: Modifiers, writes: bool) -> Option<DeskKey<'static>> {
    const ALL: &str = "abcdefghijklmnopqrstuvwxyz0123456789,=-";
    let name = match key.lowercase() {
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Enter => "enter",
        Key::Left => "left",
        Key::Right => "right",
        Key::Up => "up",
        Key::Down => "down",
        // On some keyboards the plus has a key of its own.
        Key::Char('+') => "=",
        Key::Char(c) => ALL.find(c).and_then(|at| ALL.get(at..=at))?,
        _ => return None,
    };
    let shift = mods.shift && name != "=";
    if !cfg!(target_os = "macos") {
        return Some(DeskKey { ctrl: mods.primary, cmd: false, shift, alt: mods.alt, name });
    }
    if mods.secondary && !mods.primary && !mods.alt && !shift && name == "t" {
        return Some(DeskKey { ctrl: false, cmd: false, shift, alt: true, name });
    }
    // On a Mac both do the same, but where one writes, Control and a letter work on the text, and Option and an arrow go
    // by word everywhere: to the next pane it is Command as well.
    let letter = matches!(key, Key::Char(c) if c.is_ascii_alphabetic());
    let arrow = matches!(key, Key::Left | Key::Right | Key::Up | Key::Down);
    if (writes && letter && !mods.primary) || (arrow && mods.alt && !mods.primary) {
        return None;
    }
    let ctrl = (mods.primary || mods.secondary) && !(arrow && mods.alt);
    Some(DeskKey { ctrl, cmd: false, shift, alt: mods.alt, name })
}
