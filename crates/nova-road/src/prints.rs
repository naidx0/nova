//! What commands print that run now, for who looks at them. It is asked for while one has it open, and never else.
use super::{Action, reading};
use nova_desk::Desk;
use nova_model::{Down, Get, Got, ItemId, ThingId, Up};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Beside those of `reading`.
const PRINTS: u64 = 1 << 42;
/// Nobody has more open in one hand.
const MOST: usize = 8;

#[derive(Default)]
struct One {
    text: String,
    had: u32,
    /// The question that was not answered yet.
    asked: Option<u64>,
    over: bool,
}

#[derive(Default)]
pub struct Prints {
    of: Option<ThingId>,
    all: BTreeMap<ItemId, One>,
    count: u64,
}

impl Prints {
    /// These are open now, and no others.
    pub fn act(&mut self, desk: &Desk, message: &str) -> bool {
        let Ok(Action::Prints { thread, calls }) = serde_json::from_str(message) else { return false };
        if desk.nova().is_none() || !reading::on_page(desk, thread) || calls.len() > MOST {
            return false;
        }
        if self.of.replace(thread) != Some(thread) {
            self.all.clear();
        }
        self.all.retain(|id, _| calls.contains(id));
        calls.into_iter().for_each(|id| _ = self.all.entry(id).or_default());
        true
    }

    /// What is to be asked now. `sees`: somebody looks at the page.
    pub fn asks(&mut self, desk: &Desk, sees: bool) -> Vec<Up> {
        let Some(thing) = self.of else { return vec![] };
        if !reading::on_page(desk, thing) {
            *self = Self { count: self.count, ..Self::default() };
        }
        let mut ups = vec![];
        for (item, one) in self.all.iter_mut().filter(|(_, it)| sees && it.asked.is_none() && !it.over) {
            self.count += 1;
            one.asked = Some(PRINTS + self.count);
            ups.push(Up::Get { id: PRINTS + self.count, get: Get::Prints { thing, item: *item, had: one.had } });
        }
        ups
    }

    pub fn hear(&mut self, down: &Down) -> bool {
        if let Down::Bye { .. } = down {
            // The line says again what it had not heard an answer to.
            return false;
        }
        let Down::Got { id, got } = down else { return false };
        if let Some(one) = self.all.values_mut().find(|it| it.asked == Some(*id)) {
            one.asked = None;
            match got {
                Ok(Got::Prints { text, had, over: false }) => (one.text, one.had) = (text.clone(), *had),
                _ => one.over = true,
            }
        }
        (PRINTS..PRINTS * 2).contains(id)
    }

    pub fn view(&self) -> Value {
        json!(self.all.iter().map(|(id, it)| (id.to_string(), &it.text)).collect::<BTreeMap<_, _>>())
    }
}
