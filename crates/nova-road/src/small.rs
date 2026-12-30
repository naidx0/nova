//! The first looks of what was made, small, as they come into sight. One after the other, so that the talk never waits long
//! behind them.
use super::reading;
use nova_desk::{Desk, words};
use nova_model::{
    Down, Get, Got, ThingId, Up,
    changes::{AskChanges, GotChanges},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// Beside those of `reading` and `prints`.
const SMALL: u64 = 1 << 43;

/// The row and the file in it, which came into sight.
#[derive(Deserialize)]
struct Sight {
    thread: ThingId,
    files: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Small {
    /// The row of the talk and the file in it. The first of them is asked for.
    all: VecDeque<(ThingId, String, String)>,
    asked: bool,
    count: u64,
    got: Vec<Value>,
}

impl Small {
    pub fn act(&mut self, desk: &Desk, message: &str) -> bool {
        let Ok(Sight { thread, files }) = serde_json::from_str(message) else { return false };
        if desk.nova().is_none() || !reading::on_page(desk, thread) {
            return false;
        }
        self.all.extend(files.into_iter().map(|(row, file)| (thread, row, file)));
        true
    }

    pub fn ask(&mut self) -> Option<Up> {
        let (thing, _, file) = self.all.front().filter(|_| !self.asked)?;
        (self.asked, self.count) = (true, self.count + 1);
        let get = Get::Changes(AskChanges::Small { thing: *thing, path: words::file_link(file).0 });
        Some(Up::Get { id: SMALL + self.count, get })
    }

    pub fn hear(&mut self, down: &Down) -> bool {
        let Down::Got { id, got } = down else { return false };
        if *id == SMALL + self.count
            && let Some((thread, row, file)) = self.all.pop_front()
        {
            self.asked = false;
            let mut it = match got {
                Ok(Got::Changes(GotChanges::File(it))) if !it.inside.is_empty() => reading::file(it, None),
                _ => json!({}),
            };
            (it["thread"], it["row"], it["file"]) = (json!(thread), json!(row), json!(file));
            self.got.push(it);
        }
        *id > SMALL
    }

    pub fn take(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.got)
    }
}
