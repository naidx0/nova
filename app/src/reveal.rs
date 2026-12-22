//! Words that arrive one at a time. The engine sends text in lumps; this decides how much of it shows by now and
//! which words are still sharpening.

use std::collections::HashMap;

use nova_model::{Block, Event, Id};

use crate::state::State;

/// A word takes this long to sharpen.
pub const SHARPEN: f64 = 280.0;
/// Time between two words, when the engine is no faster than that.
const PACE: f64 = 26.0;
/// However much is waiting, it has all come out within about this long.
const CATCH_UP: f64 = 500.0;

#[derive(Clone, Debug)]
pub struct Reveal {
    /// Bytes of the text that show.
    shown: usize,
    /// When the next word may come, and how long after it the one behind.
    next: f64,
    pace: f64,
    /// Where each word that is still sharpening ends, and when it came.
    fresh: Vec<(usize, f64)>,
}

impl Reveal {
    /// Starts after the `known` bytes that were already on screen.
    pub fn after(known: usize) -> Self {
        Self { shown: known, next: 0.0, pace: 0.0, fresh: Vec::new() }
    }

    /// Moves on to `now`; `false` once everything shows and is sharp.
    pub fn step(&mut self, text: &str, now: f64) -> bool {
        self.shown = self.shown.min(text.len());
        self.fresh.retain(|w| now - w.1 < SHARPEN);
        if self.shown < text.len() {
            if self.pace == 0.0 {
                (self.pace, self.next) = (PACE, self.next.max(now));
            }
            let waiting = text[self.shown..].split_whitespace().count().max(1);
            self.pace = self.pace.min(CATCH_UP / waiting as f64);
            while self.next <= now && self.shown < text.len() {
                self.shown += word_end(&text[self.shown..]);
                self.fresh.push((self.shown, self.next));
                self.next += self.pace;
            }
        } else {
            self.pace = 0.0;
        }
        self.shown < text.len() || !self.fresh.is_empty()
    }

    /// How many bytes show.
    pub fn len(&self) -> usize {
        self.shown
    }

    pub fn shown<'t>(&self, text: &'t str) -> &'t str {
        &text[..self.shown.min(text.len())]
    }

    /// How old each word still sharpening is, first to last.
    pub fn ages(&self, now: f64) -> impl DoubleEndedIterator<Item = f64> + '_ {
        self.fresh.iter().map(move |w| (now - w.1).max(0.0))
    }
}

/// The texts that are arriving, by session and block.
#[derive(Default)]
pub struct Reveals(HashMap<(Id, usize), Reveal>);

impl Reveals {
    pub fn get(&self, session: &Id, at: usize) -> Option<&Reveal> {
        self.0.get(&(session.clone(), at))
    }

    /// Notes which words `event` is about to bring to a chat that is already known.
    pub fn hear(&mut self, state: &State, event: &Event) {
        let known = |session: &Id, at| state.talk(session).and_then(|t| t.blocks.get(at)).and_then(words).unwrap_or("");
        match event {
            Event::Text { session, at, .. } => self.start(session, *at, known(session, *at).len()),
            Event::Chat { session, at, blocks } if state.talk(session).is_some_and(|t| !t.blocks.is_empty()) => {
                self.0.retain(|(id, i), _| id != session || i < at || *i < at + blocks.len());
                for (i, block) in (*at..).zip(blocks) {
                    let old = known(session, i);
                    match words(block) {
                        Some(new) if new.len() > old.len() && new.starts_with(old) => self.start(session, i, old.len()),
                        Some(new) if new == old => {}
                        _ => _ = self.0.remove(&(session.clone(), i)),
                    }
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, session: &Id, at: usize, known: usize) {
        self.0.entry((session.clone(), at)).or_insert_with(|| Reveal::after(known));
    }

    /// Moves every text on to `now`; `false` once nothing moves. `still` shows everything at once.
    pub fn step(&mut self, state: &State, now: f64, still: bool) -> bool {
        self.0.retain(|(session, at), reveal| {
            let text = state.talk(session).and_then(|t| t.blocks.get(*at)).and_then(words);
            !still && text.is_some_and(|text| reveal.step(text, now))
        });
        !self.0.is_empty()
    }
}

/// The part of a block that arrives in words.
fn words(block: &Block) -> Option<&str> {
    match block {
        Block::Work { text, .. } | Block::Say { text, .. } => Some(text),
        _ => None,
    }
}

/// Bytes up to the end of the first word and the space after it.
fn word_end(text: &str) -> usize {
    let start = text.find(|c: char| !c.is_whitespace()).unwrap_or(text.len());
    let end = text[start..].find(char::is_whitespace).map_or(text.len(), |i| start + i);
    text[end..].find(|c: char| !c.is_whitespace()).map_or(text.len(), |i| end + i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_come_one_at_a_time_and_then_rest() {
        let (text, mut words) = ("Tax was rounded twice", Reveal::after(0));
        assert!(words.step(text, 1000.0));
        assert_eq!(words.shown(text), "Tax ");
        words.step(text, 1000.0 + PACE);
        assert_eq!(words.shown(text), "Tax was ");
        assert_eq!(words.ages(1000.0 + PACE).count(), 2);
        let mut now = 1000.0;
        while words.step(text, now) {
            now += 8.0;
            assert!(now < 3000.0, "it never came to rest");
        }
        assert_eq!(words.shown(text), text);
        assert_eq!(words.ages(now).count(), 0);
    }

    #[test]
    fn what_was_on_screen_does_not_come_again() {
        let mut words = Reveal::after(4);
        words.step("Tax was", 50.0);
        assert_eq!(words.ages(50.0).count(), 1);
    }

    #[test]
    fn a_long_lump_catches_up_quickly() {
        let text = "word ".repeat(2000);
        let (mut words, mut now) = (Reveal::after(0), 0.0);
        while words.shown(&text).len() < text.len() {
            words.step(&text, now);
            now += 7.0;
        }
        assert!(now < 1.2 * CATCH_UP, "took {now} ms");
    }

    #[test]
    fn a_window_that_slept_does_not_replay_every_word() {
        let text = "word ".repeat(40);
        let mut words = Reveal::after(0);
        words.step(&text, 0.0);
        words.step(&text, 60_000.0);
        assert!(words.shown(&text).len() == text.len());
    }

    fn chat(at: usize, text: &str) -> Event {
        Event::Chat { session: "a".into(), at, blocks: vec![Block::Say { text: text.into(), done: false }] }
    }

    fn told(state: &mut State, reveals: &mut Reveals, event: Event) {
        reveals.hear(state, &event);
        state.apply(event);
    }

    #[test]
    fn a_chat_that_opens_is_there_at_once_and_what_comes_after_is_not() {
        let (mut state, mut reveals) = (State::default(), Reveals::default());
        told(&mut state, &mut reveals, chat(0, "Tax was"));
        assert!(!reveals.step(&state, 0.0, false));
        let more = Event::Text { session: "a".into(), at: 0, more: " rounded twice".into() };
        told(&mut state, &mut reveals, more);
        assert!(reveals.step(&state, 0.0, false));
        assert!(reveals.get(&"a".into(), 0).is_some_and(|r| r.len() < "Tax was rounded twice".len()));
        told(&mut state, &mut reveals, chat(1, "A new part"));
        reveals.step(&state, 0.0, false);
        assert!(reveals.get(&"a".into(), 1).is_some_and(|r| r.len() < 5));
    }

    #[test]
    fn less_motion_shows_every_word_at_once() {
        let (mut state, mut reveals) = (State::default(), Reveals::default());
        told(&mut state, &mut reveals, chat(0, "Tax"));
        told(&mut state, &mut reveals, chat(0, "Tax was rounded"));
        assert!(!reveals.step(&state, 0.0, true));
        assert!(reveals.get(&"a".into(), 0).is_none());
    }

    #[test]
    fn text_that_shrinks_is_not_read_past_its_end() {
        let mut words = Reveal::after(500);
        assert!(!words.step("Short", 0.0));
        assert_eq!(words.shown("Short"), "Short");
    }
}
