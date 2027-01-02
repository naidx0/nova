//! What it says: short for people, and a line of JSON each for programs.

use crate::words::{Hears, word_of};
use nova_model::{
    Ms, ThingId,
    door::{Door, Session, State, Told},
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Says {
    json: bool,
    /// Nobody reads any more.
    cut: bool,
    /// The last that the agent said.
    answer: String,
}

/// What an agent wrote can hold signs that tell a terminal to do something. A person gets to read the words and no more.
fn plain(text: &str) -> String {
    text.chars().filter(|it| !it.is_control() || "\n\t".contains(*it)).collect()
}

fn line(text: &str) -> String {
    plain(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a step ended, behind its words.
fn how(state: &str, by_the_clock: Option<String>) -> String {
    if state == "done" {
        return String::new();
    }
    format!(" ({})", by_the_clock.map_or_else(|| state.replace('_', " "), |it| line(&it)))
}

fn state(state: State) -> &'static str {
    match state {
        State::Works => "working",
        State::Asks => "needs you",
        State::Done => "done",
        State::Failed => "failed",
        State::Stopped => "stopped",
        State::Unknown => "unknown",
    }
}

fn ago(at: Ms) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as Ms;
    let minutes = (now - at).max(0) / 60_000;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1_440 => format!("{} h ago", minutes / 60),
        1_440..2_880 => "1 day ago".into(),
        _ => format!("{} days ago", minutes / 1_440),
    }
}

/// `kind` first, and then what it holds.
fn with(kind: &str, it: &impl serde::Serialize) -> Value {
    let mut all = json!({ "kind": kind });
    if let (Some(all), Ok(Value::Object(more))) = (all.as_object_mut(), serde_json::to_value(it)) {
        all.extend(more);
    }
    all
}

impl Says {
    pub fn new(json: bool) -> Self {
        Self { json, cut: false, answer: String::new() }
    }

    pub fn is_cut(&self) -> bool {
        self.cut
    }

    fn out(&mut self, text: &str) {
        let mut out = io::stdout().lock();
        self.cut |= writeln!(out, "{text}").and_then(|()| out.flush()).is_err();
    }

    fn beside(&self, text: &str) {
        // It is only for a person who looks, so nothing is lost when nobody does.
        _ = writeln!(io::stderr(), "{text}");
    }

    /// One line for a program, or this for a person.
    fn both(&mut self, json: &Value, text: impl FnOnce() -> String) {
        let text = if self.json { json.to_string() } else { text() };
        self.out(&text);
    }

    pub fn no(&mut self, code: u8, words: &str) {
        if self.json {
            self.out(&json!({ "kind": "error", "exit": code, "words": words }).to_string());
        } else {
            self.beside(&plain(words));
        }
    }

    pub fn asks(&mut self, name: &str, code: &str) {
        if self.json {
            self.out(&json!({ "kind": "asks", "name": name, "code": code }).to_string());
        } else {
            self.beside(&format!("{} wants to connect to Nova. If Nova shows {code} too, allow it there. Or in a terminal: nova door yes {code}",
                line(name)
            ));
        }
    }

    /// `key`: it was not put into a file.
    pub fn key(&mut self, name: &str, key: Option<&String>) {
        let mut all = json!({ "kind": "key", "name": name });
        if let Some(key) = key {
            all["key"] = json!(key);
        }
        if self.json {
            self.out(&all.to_string());
        } else {
            self.beside(&format!("Connected as {}.", line(name)));
            if let Some(key) = key {
                self.out(key);
            }
        }
    }

    pub fn door(&mut self, door: &Door) {
        if self.json {
            return self.out(&with("door", door).to_string());
        }
        let is = match (&door.broken, door.open) {
            (Some(why), _) => plain(why),
            (None, true) => "Open. Other programs can connect.".into(),
            (None, false) => "Closed. Other programs can't connect. To allow them: nova door open".into(),
        };
        self.out(&is);
        for it in &door.programs {
            let last =
                it.last.as_ref().map_or("No activity yet".into(), |(at, what)| format!("{}, {}", line(what), ago(*at)));
            let here = if it.here { "  connected" } else { "" };
            self.out(&format!("{}  may {}  since {}  {last}{here}", line(&it.name), word_of(it.may), ago(it.since)));
        }
        for it in &door.asks {
            self.out(&format!(
                "{} wants to connect and shows {}. To allow it: nova door yes {}",
                line(&it.name),
                it.code,
                it.code
            ));
        }
    }

    pub fn sessions(&mut self, all: &[Session]) {
        for it in all {
            self.both(&with("session", it), || {
                format!("{}  {:<8}  {}, {}", it.id.0, state(it.state), line(&it.name), line(&it.project))
            });
        }
        if all.is_empty() && !self.json {
            self.beside("This program has no sessions yet.");
        }
    }

    pub fn stops(&mut self, thing: ThingId) {
        self.both(&json!({ "kind": "stops", "session": thing }), || "Stopped.".into());
    }

    pub fn said(&mut self, thing: ThingId, new: bool, hears: Hears) {
        let kind = if new { "started" } else { "sent" };
        if self.json {
            self.out(&json!({ "kind": kind, "session": thing }).to_string());
        } else if !new {
            if hears == Hears::Nothing {
                self.out("Sent.");
            }
        } else if hears == Hears::Nothing {
            self.out(&thing.0.to_string());
        } else {
            self.beside(&format!("Session {}", thing.0));
        }
    }

    pub fn told(&mut self, told: Told, hears: Hears) {
        if let Told::Words { text, .. } = &told {
            self.answer.clone_from(text);
        }
        if let Told::Asks { text, open: true, .. } = &told
            && !self.json
        {
            self.beside(&format!("Needs your answer in Nova: {}", line(text)));
            return;
        }
        if hears != Hears::All {
            return;
        }
        if self.json {
            if let Ok(json) = serde_json::to_string(&told) {
                self.out(&json);
            }
            return;
        }
        match told {
            Told::Words { text, .. } => self.out(&plain(&text)),
            Told::Step { tool, target, state, by_the_clock, .. } if state != "running" => {
                let how = how(&state, by_the_clock);
                self.out(&format!("> {} {}{how}", line(&tool), line(&target)));
            }
            Told::Note { text, .. } => self.out(&format!("> {}", line(&text))),
            _ => {}
        }
    }

    pub fn over(&mut self, it: &Session, hears: Hears) {
        if self.json {
            let mut all = with("over", it);
            all["answer"] = json!(self.answer);
            self.out(&all.to_string());
            return;
        }
        if hears == Hears::Answer && !self.answer.is_empty() {
            let answer = plain(&self.answer);
            self.out(&answer);
        }
        match it.state {
            State::Failed => self.beside(&format!("Failed: {}", line(&it.line))),
            State::Stopped => self.beside("Stopped."),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_that_the_clock_ended_says_whose_clock_it_was() {
        let clock = "Stopped after 2 hours by Claude Code's time limit".to_owned();
        assert_eq!(how("cut_off", Some(clock)), " (Stopped after 2 hours by Claude Code's time limit)");
        assert_eq!([how("done", None), how("cut_off", None)], ["", " (cut off)"]);
    }

    #[test]
    fn what_an_agent_wrote_does_nothing_to_the_terminal() {
        assert_eq!(plain("a\u{1b}]0;title\u{7}b\u{9b}2J\r\nc\td"), "a]0;titleb2J\nc\td");
    }
}
