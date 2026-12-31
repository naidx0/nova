//! One steers a working agent from the box, without the pointer: Escape twice stops it, and the arrows go through what the
//! person said before.

use nova_model::{Body, ItemId, Ms, Sent, ThingId, Who, own_words};

use crate::acts::is_there;
use crate::waits::is_from_card;
use crate::{Desk, Over, Show, words};

/// So long the second Escape stops.
const TWICE: Ms = 2_000;

/// What the box has keys for. They are no commands: they are for the talk that one writes in.
pub const BOX_KEYS: &[(&str, &str)] = &[
    ("Enter", "Send it now"),
    ("Ctrl+Enter", "Send it for when the agent is done"),
    ("Escape+Escape", "Stop the agent"),
    ("Up", "What you said before"),
];

/// Of a message what the person typed. Nothing of one that a button or a card said for them.
fn typed(text: &str) -> &str {
    let text = words::answers(text).map_or(text, |it| it.1);
    let pressed = [words::GO_ON, words::GO_ON_WINDOW, words::GO_ON_HELPER, words::LETS_GO_ON];
    if pressed.contains(&text) || is_from_card(text) {
        return "";
    }
    words::said_with(own_words(text)).0.trim()
}

impl Desk {
    /// Escape has something to close before it is for the agent. A list over the window took it before it came here.
    pub fn escape_closes(&self) -> bool {
        self.over() != Over::Nothing || self.tab().is_some_and(|it| it.full.is_some())
    }

    /// Escape in the box. The first one asks, and a second one soon after it stops. False: nothing works that it could stop.
    pub fn escape_in_box(&mut self, thing: ThingId) -> bool {
        let paper = self.paper(thing);
        if !paper.works || paper.stopping || !self.questions(thing).is_empty() {
            return false;
        }
        if self.asks_stop(thing) {
            self.escaped = None;
            self.stop(thing);
        } else {
            self.escaped = Some((thing, self.now));
        }
        self.show(Show::Box(thing));
        true
    }

    /// The line over its box says that one more stops it.
    pub fn asks_stop(&self, thing: ThingId) -> bool {
        self.escaped.is_some_and(|(of, at)| of == thing && self.now - at < TWICE)
    }

    pub(crate) fn escape_due(&self) -> Option<Ms> {
        self.escaped.map(|(_, at)| at + TWICE)
    }

    /// The time went on, or the person typed: the next Escape is a first one again.
    pub(crate) fn escape_over(&mut self, typed: Option<ThingId>) {
        let over = |(of, at): &mut (ThingId, Ms)| self.now - *at >= TWICE || typed == Some(*of);
        if let Some((thing, _)) = self.escaped.take_if(over) {
            self.show(Show::Box(thing));
        }
    }

    /// Up and down through what the person said here, the last first. It begins in an empty box only, and stops being that
    /// with the first letter that is typed into one of them. False: the key is the caret's.
    pub fn said_before(&mut self, thing: ThingId, down: bool) -> bool {
        let Some(chat) = self.chat(thing) else { return false };
        let mut all: Vec<(ItemId, &str)> = vec![];
        for item in chat.newest() {
            let Body::Said(said) = &item.body else { continue };
            let text = typed(&said.text);
            // What its agent has and may not have read stands at the box.
            let is = said.by == Who::Me
                && !said.left_out
                && !is_there(item)
                && !matches!(said.sent, Sent::TakenBack | Sent::Waiting);
            if is && !text.is_empty() && all.last().is_none_or(|it| it.1 != text) {
                all.push((item.id, text));
            }
        }
        let now = self.paper(thing).text;
        let at = self.recalled.filter(|it| it.0 == thing).and_then(|(_, item)| all.iter().position(|it| it.0 == item));
        let to = match at.filter(|at| all[*at].1 == now) {
            None if down || !now.is_empty() => return false,
            None => Some(0),
            Some(at) if down => at.checked_sub(1),
            Some(at) => Some(at + 1),
        };
        let Some(to) = to else {
            // Behind the last one is the empty box.
            self.recalled = None;
            self.typed(thing, "");
            self.show(Show::Box(thing));
            return true;
        };
        let Some((item, text)) = all.get(to).map(|it| (it.0, it.1.to_owned())) else {
            // Those before it come, and the next press finds them.
            self.scrolled_up(thing);
            return at.is_some();
        };
        self.recalled = Some((thing, item));
        self.typed(thing, &text);
        self.show(Show::Box(thing));
        true
    }

    /// What the arrow brought into the box. The person may have typed into it since.
    pub fn recalled(&self, thing: ThingId) -> Option<&str> {
        let (_, item) = self.recalled.filter(|it| it.0 == thing)?;
        let Body::Said(said) = &self.chat(thing)?.item(item)?.body else { return None };
        Some(typed(&said.text))
    }
}
