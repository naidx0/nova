//! A row of many is one stop for Tab, and the arrows go through it: with three hundred sessions nobody presses Tab nine
//! hundred times to come from the box to the head of the pane.

use std::cell::RefCell;

use stencil_ui::css::TimingFunction;
use stencil_ui::{Document, Event, Flip, Key, NodeId, ScrollBlock, ui};

use crate::nova::Nova;
use crate::press::{press, taken};

/// How long the lit plate is on its way to what was chosen.
pub const SLIDES: f64 = 160.0;
/// As `--lands` in tokens.css says it.
pub const LANDS: TimingFunction = TimingFunction::CubicBezier(0.23, 1.0, 0.32, 1.0);

/// `at`: what holds them all. `each`: what is gone through, with the first and the last by Home and End.
/// `ways`: the keys to the one before and to the next one. True when the key was for that.
pub fn along(doc: &mut Document, ev: &mut Event, at: NodeId, each: &str, ways: [&[Key]; 2]) -> bool {
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt || doc.matches(ev.target, "input, textarea") {
        return false;
    }
    let all = doc.query_all_in(at, each).unwrap_or_default();
    let Some(at) = doc.closest(ev.target, each).and_then(|it| all.iter().position(|one| *one == it)) else {
        return false;
    };
    let to = match ev.key {
        Some(key) if ways[0].contains(&key) => at.checked_sub(1),
        Some(key) if ways[1].contains(&key) => Some(at + 1),
        Some(Key::Home) => Some(0),
        Some(Key::End) => all.len().checked_sub(1),
        _ => return false,
    };
    taken(ev);
    if let Some(to) = to.and_then(|to| all.get(to)) {
        goes(doc, *to);
    }
    true
}

/// One of a few that is chosen: the arrows go through them, and Enter chooses.
pub fn choices(doc: &mut Document, ev: &mut Event) -> bool {
    let all = doc.closest(ev.target, "[role=radiogroup]");
    all.is_some_and(|all| along(doc, ev, all, "[role=radio]", [&[Key::Left, Key::Up], &[Key::Right, Key::Down]]))
}

/// One of a few, side by side in one pill: each with its name for the code and for the person. A lit plate lies under the
/// one that is chosen and slides to the next; the kit turns it round from where it is. By key it is there at once, unless what
/// stands over it goes with it (`slides`).
pub fn several<T: Copy + PartialEq + 'static>(
    doc: &mut Document,
    at: NodeId,
    name: &str,
    class: &str,
    all: impl IntoIterator<Item = (String, String, T)>,
    now: T,
    does: impl Fn(&mut Nova, T) + Copy + 'static,
) -> NodeId {
    several_drawn(doc, at, name, class, all, now, does, None)
}

/// The same, and over each name what `draws` puts there.
#[allow(clippy::too_many_arguments)]
pub fn several_drawn<T: Copy + PartialEq + 'static>(
    doc: &mut Document,
    at: NodeId,
    name: &str,
    class: &str,
    all: impl IntoIterator<Item = (String, String, T)>,
    now: T,
    does: impl Fn(&mut Nova, T) + Copy + 'static,
    draws: Option<fn(&mut Document, NodeId, T) -> NodeId>,
) -> NodeId {
    let all: Vec<_> = all.into_iter().collect();
    let on = all.iter().position(|it| it.2 == now);
    let (mut group, mut plate) = (NodeId::default(), NodeId::default());
    let node = ui!(retain doc, at =>
        <div ref={&mut group} class={class} role="radiogroup" aria-label={name}>
            <i ref={&mut plate} class="plate" aria-hidden="true"></i>
            for (n, (key, says, it)) in all.into_iter().enumerate(), key = key.clone() {
                <button id={key} class:on={on == Some(n)} role="radio" tabindex={stop(on.unwrap_or(0) == n)} aria-checked={(on == Some(n)).to_string()}
                    on:click={press(move |n| does(n, it))}>if let Some(draws) = draws { {|doc: &mut Document, at| draws(doc, at, it)} }{says}</button>
            }
        </div>
    );
    let chosen = on.and_then(|on| doc.query_all_in(group, "[role=radio]").ok()?.get(on).copied());
    let long = if crate::pace::afar(doc) || doc.has_class(doc.root(), "by-key") && !class.contains("slides") {
        0.0
    } else {
        SLIDES
    };
    doc.glide_to(plate, chosen, Flip::eased(long, LANDS));
    node
}

pub fn goes(doc: &mut Document, to: NodeId) {
    doc.focus(to);
    doc.scroll_into_view(to, ScrollBlock::Nearest);
}

/// So many of a list have a number to press. A key of two digits is hard to write, so the others have none.
pub const NUMBERED: usize = 9;
/// What one of the others says to who points at it.
pub const LETTERS: &str = "Type its first letters, or use the arrows";

thread_local! {
    /// The one that was last reached by letters, and those letters.
    static SPELLED: RefCell<Option<(NodeId, String)>> = const { RefCell::new(None) };
}

/// In a list of more than have a number a letter goes to the next one that begins with it, and more letters to the one that
/// begins with all of them. None: the key is not for that.
pub fn spelled(doc: &mut Document, ev: &mut Event, all: &[NodeId]) -> Option<NodeId> {
    let Some(Key::Char(letter)) = ev.key.filter(|_| all.len() > NUMBERED) else { return None };
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt || !letter.is_alphabetic() {
        return None;
    }
    let letter: String = letter.to_lowercase().collect();
    let names: Vec<_> = all
        .iter()
        .map(|it| doc.text_content(*it).trim().trim_start_matches(|it: char| it.is_ascii_digit()).trim().to_lowercase())
        .collect();
    let at = doc.focused().and_then(|has| all.iter().position(|it| *it == has));
    let before = SPELLED.take().filter(|it| at.is_some_and(|at| all[at] == it.0));
    let longer = before.map(|it| it.1 + &letter);
    let from = at.unwrap_or(0);
    let found = |text: &str, from: usize| (from..all.len()).chain(0..from).find(|it| names[*it].starts_with(text));
    let (to, text) = match longer.and_then(|it| Some((found(&it, from)?, it))) {
        Some(it) => it,
        None => (found(&letter, at.map_or(0, |at| (at + 1) % all.len()))?, letter),
    };
    taken(ev);
    goes(doc, all[to]);
    SPELLED.set(Some((all[to], text)));
    Some(all[to])
}

/// Whether Tab comes to this one.
pub fn stop(here: bool) -> &'static str {
    if here { "0" } else { "-1" }
}

/// After it is drawn: Tab comes to the one in front, or to the first when none of them is.
pub fn one_stop(doc: &mut Document, at: NodeId, each: &str) {
    let all = doc.query_all_in(at, each).unwrap_or_default();
    let front = all.iter().position(|it| doc.matches(*it, "[aria-current], [aria-selected=true]")).unwrap_or(0);
    for (n, it) in all.into_iter().enumerate() {
        doc.set_attr(it, "tabindex", stop(n == front));
    }
}
