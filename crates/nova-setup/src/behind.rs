//! The newest version where no window is open and nobody may see one: the engine alone changes over. Its answer is the sign
//! of life. The version that ran before is the one that does all this, so it is there to go back to.

use crate::{Home, Id, home::went_back, now::Now, system, trial::step};
use std::{
    io,
    path::Path,
    process::Child,
    thread::sleep,
    time::{Duration, Instant},
};

/// How often a new engine may stay silent, and how often the one before it is started again.
const TRIES: u32 = 2;
const BACK: u32 = 5;
const LOOK: Duration = Duration::from_millis(20);

/// The engine of the person's work, asked from outside. `program`: the file that runs.
pub trait Engine {
    /// A window is open. Then that one changes over and shows it.
    fn window(&self) -> bool;
    /// Whether this version can open the work, tried on a copy while everything goes on.
    fn reads(&self, program: &Path) -> bool;
    /// Waits until the engine that runs has made room for this one. False when that did not happen.
    fn leaves(&self, program: &Path) -> bool;
    fn starts(&self, program: &Path) -> io::Result<Child>;
    /// Whether this very program is the engine that answers now.
    fn answers(&self, program: &Path) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Behind {
    /// The engine is the version that counts, or it did not make room.
    Nothing,
    /// A window is open, and it is its matter.
    Window,
    /// It cannot open the work as things are, so the one that runs was not even asked to go.
    Unread(Id),
    New(Id),
    /// It did not answer, and the one before it does again.
    Back(Id),
}

impl Home {
    /// The version that waits counts once its engine answers. Not before: cut off at any moment, the old one still counts.
    /// The first window of the new one is watched as ever.
    pub fn behind(&self, engine: &impl Engine) -> io::Result<Behind> {
        let waits = |now: &Now| {
            let newer = |id: &Id| now.now.is_some_and(|now| now.version < id.version);
            now.ready.filter(|id| self.looks() && newer(id))
        };
        let Some(id) = waits(&self.now()?) else { return self.after_its_window(engine) };
        if engine.window() {
            return Ok(Behind::Window);
        }
        let new = system::exe(&self.program(id));
        if !engine.reads(&new) {
            return Ok(Behind::Unread(id));
        }
        // This can take hours, and nobody else waits for it.
        if !engine.leaves(&new) {
            return Ok(Behind::Nothing);
        }
        step();
        let _turn = self.lock("starting")?;
        // A window that opened meanwhile has taken it.
        if waits(&self.now()?) != Some(id) {
            return Ok(Behind::Window);
        }
        if self.lives(engine, &new, TRIES)? {
            step();
            self.take()?;
            let _lock = self.lock("lock")?;
            self.sweep(&self.now()?);
            return Ok(Behind::New(id));
        }
        {
            let _lock = self.lock("lock")?;
            let mut now = self.now()?;
            // Else a window tries it already, and finds out by itself.
            if now.ready == Some(id) {
                (now.ready, now.bad) = (None, Some(id));
                self.write(&now)?;
            }
        }
        let old = self.now()?.now.ok_or(io::ErrorKind::NotFound)?;
        if !self.lives(engine, &system::exe(&self.program(old)), BACK)? {
            return Err(io::Error::other(format!("Neither Nova {} nor {} answers.", id.version, old.version)));
        }
        self.say(&went_back(id.version, old.version))?;
        Ok(Behind::Back(id))
    }

    /// The version that counts showed its window, which was closed while the engine of before still worked.
    fn after_its_window(&self, engine: &impl Engine) -> io::Result<Behind> {
        let now = self.now()?;
        let Some(id) = now.now.filter(|_| self.looks()) else { return Ok(Behind::Nothing) };
        let new = system::exe(&self.program(id));
        if engine.answers(&new) {
            return Ok(Behind::Nothing);
        }
        if engine.window() {
            return Ok(Behind::Window);
        }
        if !engine.leaves(&new) {
            return Ok(Behind::Nothing);
        }
        let _turn = self.lock("starting")?;
        if self.lives(engine, &new, TRIES)? {
            return Ok(Behind::New(id));
        }
        match now.before {
            Some(old) if self.lives(engine, &system::exe(&self.program(old)), BACK)? => Ok(Behind::Back(id)),
            _ => Err(io::Error::other(format!("Nova {} isn't responding.", id.version))),
        }
    }

    /// Starts it until it answers. One that stays silent is ended before the next begins.
    fn lives(&self, engine: &impl Engine, program: &Path, tries: u32) -> io::Result<bool> {
        for tried in 1..=tries {
            // Also one that a window started, or that is left from a try that was cut off.
            if engine.answers(program) {
                return Ok(true);
            }
            let until = Instant::now() + self.places.shows / tried.min(2);
            let Ok(mut child) = engine.starts(program) else { continue };
            loop {
                if engine.answers(program) {
                    return Ok(true);
                }
                if child.try_wait()?.is_some() {
                    break;
                }
                if Instant::now() > until {
                    child.kill()?;
                    child.wait()?;
                    break;
                }
                sleep(LOOK);
            }
        }
        Ok(false)
    }
}
