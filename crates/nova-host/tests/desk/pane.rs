#![allow(dead_code)]

use super::desk::LONG_ENOUGH;
use nova_link::{Local, Road, connect};
use nova_model::{terminal::*, *};
use nova_terminal::Copy;
use std::{path::Path, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout},
};
use uuid::Uuid;

pub const SIZE: Size = Size { cols: 80, rows: 24 };

/// A window with one terminal in it, as the app has it.
pub struct Pane {
    pub thing: ThingId,
    pub up: mpsc::UnboundedSender<Up>,
    pub down: mpsc::Receiver<Down>,
    pub copy: Copy,
    /// What the program put into the clipboard.
    pub copied: Vec<String>,
    pub frames: usize,
    pub welcomes: usize,
}

impl Pane {
    pub fn open(folder: &Path, thing: ThingId) -> Self {
        Self::by(Local::of(folder).unwrap(), thing, SIZE)
    }

    pub fn by(road: impl Road, thing: ThingId, size: Size) -> Self {
        let (up, down) = connect(road, "pane");
        let copy = Copy::new(size, true, Uuid::now_v7());
        Self { thing, up, down, copy, copied: vec![], frames: 0, welcomes: 0 }
    }

    pub fn say(&self, ups: impl IntoIterator<Item = TerminalUp>) {
        for up in ups {
            self.up.send(Up::Terminal { thing: self.thing, up }).unwrap();
        }
    }

    pub fn write(&mut self, words: &str) {
        let ups = self.copy.write(words.as_bytes());
        self.say(ups);
    }

    pub fn take(&mut self, down: Down) {
        match down {
            Down::Welcome { .. } => {
                self.welcomes += 1;
                let open = self.copy.open();
                self.say([open]);
            }
            Down::Terminal { down, .. } => {
                if let TerminalDown::Copy { text } = &down {
                    self.copied.push(text.clone());
                }
                self.frames += usize::from(matches!(down, TerminalDown::Frame(_)));
                let ups = self.copy.hear(down);
                self.say(ups);
            }
            _ => {}
        }
    }

    /// The screen, a line for each row, without the empty ones at the end.
    pub fn screen(&self) -> String {
        let Some(now) = &self.copy.now else { return String::new() };
        let rows = (now.top..now.top + u64::from(now.size.rows)).map(|n| self.copy.row(n).map_or("?", |r| &r.row.text));
        rows.collect::<Vec<_>>().join("\n").trim_end().to_owned()
    }

    pub async fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        // As in `Window::until`: a busy computer is slow, but it goes on.
        let (mut quiet, last) = (Instant::now() + LONG_ENOUGH, Instant::now() + 6 * LONG_ENOUGH);
        while !is(self) {
            match timeout(quiet.min(last).saturating_duration_since(Instant::now()), self.down.recv()).await {
                Ok(Some(down)) => {
                    self.take(down);
                    quiet = Instant::now() + LONG_ENOUGH;
                }
                Ok(None) => panic!("the link ended before: {what}"),
                Err(_) => panic!("never came: {what}\n{}\n{:?}", self.screen(), self.copy.now),
            }
        }
    }

    pub async fn sees(&mut self, words: &str) {
        self.until(words, |p| p.screen().contains(words)).await;
    }

    pub async fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while let Ok(Some(down)) = timeout(end.saturating_duration_since(Instant::now()), self.down.recv()).await {
            self.take(down);
        }
    }
}

/// Megabytes of memory and seconds of the processor that a program has used.
pub fn used(pid: u32) -> (u64, f64) {
    let ask = if cfg!(windows) {
        let words = format!("$p = Get-Process -Id {pid}; \"$([int64]($p.WorkingSet64 / 1KB)) $($p.CPU)\"");
        std::process::Command::new("powershell").args(["-NoProfile", "-Command", &words]).output()
    } else {
        std::process::Command::new("ps").args(["-o", "rss=,cputime=", "-p", &pid.to_string()]).output()
    };
    let words = String::from_utf8_lossy(&ask.unwrap().stdout).replace(',', ".");
    let mut words = words.split_whitespace();
    let memory = words.next().unwrap().parse::<u64>().unwrap() >> 10;
    // Hours, minutes and seconds, or only seconds.
    (memory, words.next().unwrap().split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap()))
}
