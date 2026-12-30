//! How an agent sends its words, for whoever makes them flow in the window: kind, letters, and milliseconds since the piece
//! before it. Never a word, a name or a time of day. Only where somebody made a folder `pieces` beside what Nova keeps.
//! There each agent has a file, and each turn adds its lines when it is over, so nothing waits for the disk on its way.

use std::{
    fmt::Write as _,
    fs::OpenOptions,
    io::Write as _,
    path::{Path, PathBuf},
    time::Instant,
};

/// A file does not grow beyond so many bytes. That is some hundred answers.
const FULL: u64 = 4_000_000;

pub struct Pieces {
    to: PathBuf,
    last: Option<Instant>,
    lines: String,
}

impl Pieces {
    /// For one turn of this agent. Nothing where nobody asked.
    pub fn of(folder: &Path, agent: &str) -> Option<Self> {
        let to = folder.join("pieces");
        let name: String = agent.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        to.is_dir().then(|| Self { to: to.join(format!("{name}.txt")), last: None, lines: String::new() })
    }

    pub fn comes(&mut self, kind: &str, letters: usize) {
        let since = self.last.replace(Instant::now()).map_or(0, |last| last.elapsed().as_millis());
        _ = writeln!(self.lines, "{kind} {letters} {since}");
    }

    /// The turn is over.
    pub fn ends(mut self) {
        if self.last.is_none() {
            return;
        }
        self.comes("end", 0);
        let file = OpenOptions::new().create(true).append(true).open(&self.to);
        let wrote = file
            .and_then(|mut it| if it.metadata()?.len() < FULL { it.write_all(self.lines.as_bytes()) } else { Ok(()) });
        if let Err(why) = wrote {
            eprintln!("How the agent sent its words could not be written down: {why}");
        }
    }
}
