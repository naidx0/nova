//! Bringing this computer to the newest Nova when its person says so at another one of theirs. The engine knows nothing of
//! versions and where they lie. A window that is open here does it, as it always does, and says how far it is. Where none
//! is, a program that the application gives does it, says a line of JSON for each step, and lives on when this engine makes
//! room for the new one.

use crate::{Host, say};
use nova_link::{Ear, Line};
use nova_model::{Down, HowFar, HowNew, Newest};
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::watch,
    time::sleep,
};

/// How often the names of what works are looked at, only while somebody watches.
const LOOK: Duration = Duration::from_millis(500);
/// A window that changes over is gone for a moment. One that stays away was closed, and then it goes on without one.
const BACK: Duration = Duration::from_secs(if cfg!(feature = "pretend") { 2 } else { 60 });

/// The program for this folder of work. `true`: the person pressed it. `false`: it only says how far it is. It says `Opens`
/// and ends when a window is open here.
pub type Brings = fn(&Path, bool) -> Command;

pub(crate) struct Bringing {
    far: watch::Sender<Option<HowNew>>,
    runs: Mutex<Runs>,
}

#[derive(Default)]
struct Runs {
    /// `true`: it brings one. `false`: it only looks how far this computer is.
    program: Option<bool>,
    /// Somebody pressed it while the program only looked.
    pressed: bool,
    /// A window here has it, and was there at that moment.
    window: Option<Instant>,
    /// Whoever pressed it does not want to wait for the work here.
    now: bool,
}

impl Default for Bringing {
    fn default() -> Self {
        Self { far: watch::Sender::new(None), runs: Mutex::default() }
    }
}

impl Bringing {
    pub fn hurries(&self) -> bool {
        crate::lock(&self.runs).now
    }

    fn is_over(&self) -> bool {
        self.far.borrow().as_ref().is_none_or(HowNew::is_over)
    }

    /// Whether a program has to be started for it. One at a time, and one that brings it already is enough, or a window, as
    /// long as neither has said how it went.
    fn begins(&self, press: bool, now: bool) -> bool {
        let mut runs = crate::lock(&self.runs);
        let (over, unknown) = (self.is_over(), self.far.borrow().is_none());
        let goes_on = !over && (runs.program == Some(true) || runs.window.is_some());
        runs.pressed |= press && !goes_on;
        if over && (press || unknown) {
            // Whoever pressed must not hear how the one before went, and whoever asks hears at once that somebody is there.
            self.far.send_replace(Some(HowNew::Looks));
        }
        // Said for the update that is under way or begins with it, never for a later one. After the last word of one its
        // program can still be there for a moment.
        runs.now = runs.now && !over || now && (runs.pressed || goes_on);
        let starts = runs.program.is_none() && (runs.pressed || unknown);
        if starts {
            runs.program = Some(std::mem::take(&mut runs.pressed));
        }
        starts
    }

    /// What the program says that runs now. After a press it is about nothing any more. True: a window has to do it.
    fn hears(&self, far: HowNew) -> bool {
        let mut runs = crate::lock(&self.runs);
        if runs.pressed {
            return false;
        }
        if matches!(far, HowNew::Opens { .. }) {
            runs.window = Some(Instant::now());
            return true;
        }
        self.says(&mut runs, far);
        false
    }

    /// What the window says that has it.
    fn window_says(&self, far: HowNew) {
        let mut runs = crate::lock(&self.runs);
        if runs.window.is_some() {
            self.says(&mut runs, far);
        }
    }

    fn says(&self, runs: &mut Runs, far: HowNew) {
        if far.is_over() {
            (runs.window, runs.now) = (None, false);
        }
        self.far.send_replace(Some(far));
    }

    /// It has ended. Whether another one starts, for a press meanwhile.
    fn ended(&self) -> bool {
        let mut runs = crate::lock(&self.runs);
        runs.program = std::mem::take(&mut runs.pressed).then_some(true);
        if runs.program.is_none() && self.is_over() {
            runs.now = false;
        }
        runs.program.is_some()
    }

    /// True when the window that has it has been gone for too long.
    fn alone(&self, is_here: bool) -> bool {
        let mut runs = crate::lock(&self.runs);
        let Some(since) = &mut runs.window else { return false };
        if is_here {
            *since = Instant::now();
            return false;
        }
        let gone = since.elapsed() > BACK && runs.program.is_none();
        if gone {
            (runs.window, runs.program) = (None, Some(true));
        }
        gone
    }

    /// This engine makes room now. Its last word to whoever follows it.
    pub fn leaves(&self) {
        let far = match &*self.far.borrow() {
            Some(HowNew::Waits { version, .. } | HowNew::Opens { version } | HowNew::Getting { version, .. }) => {
                HowNew::Changes { version: version.clone() }
            }
            _ => return,
        };
        self.far.send_replace(Some(far));
    }
}

impl Host {
    /// Only for another computer of the person: `from` is its public id. A phone that shows a page of Nova is none.
    pub(crate) async fn asked_for_newest(
        self: &Arc<Self>,
        mut ask: Newest,
        ear: &mut Ear,
        line: &Line,
        (from, active): (&str, &(dyn Fn() -> bool + Send + Sync)),
    ) {
        if self.core().devices.iter().any(|it| it.id == from && it.name == nova_model::TAB) {
            return;
        }
        let mut news = self.newest.far.subscribe();
        let mut said = None;
        loop {
            if !active() {
                return;
            }
            let unknown = news.borrow_and_update().is_none();
            if ask.begins || ask.now || unknown {
                self.starts_newest(ask);
            }
            ask = Newest::default();
            if self.newest.alone(self.core().windows.values().any(crate::Window::is_here)) {
                self.runs_newest();
            }
            let far = news.borrow_and_update().clone();
            let looks = far.as_ref().is_some_and(|far| !far.is_over());
            if let Some(far) = far.map(|far| self.with_names(far))
                && said.as_ref() != Some(&far)
            {
                say(line, &HowFar { host: self.me.clone(), far: far.clone() });
                said = Some(far);
            }
            tokio::select! {
                next = ear.next() => match next {
                    Ok(next) => ask = next,
                    Err(_) => return,
                },
                Ok(()) = news.changed() => {}
                () = sleep(LOOK), if looks => {}
            }
        }
    }

    /// What it waits for, by name.
    fn with_names(self: &Arc<Self>, far: HowNew) -> HowNew {
        let HowNew::Waits { version, .. } = far else { return far };
        let (works, terminals) = {
            let core = self.core();
            (core.workers.keys().copied().collect::<Vec<_>>(), self.terminals.alive.receiver_count())
        };
        let names = self.write(nova_store::Keep::Soon, |w| {
            works
                .iter()
                .filter_map(|id| w.thing(*id).transpose())
                .map(|it| Ok(it?.name))
                .collect::<nova_store::Result<_>>()
        });
        let mut sessions: Vec<String> = names.unwrap_or_default();
        sessions.sort();
        HowNew::Waits { version, sessions, terminals: terminals as u32 }
    }

    fn starts_newest(self: &Arc<Self>, ask: Newest) {
        if self.limits.newest.is_none() {
            self.newest.far.send_replace(Some(HowNew::Cannot));
        } else if self.newest.begins(ask.begins, ask.now) {
            self.runs_newest();
        }
    }

    /// It goes on when whoever asked has gone.
    fn runs_newest(self: &Arc<Self>) {
        let Some(brings) = self.limits.newest else { return };
        let host = self.clone();
        self.spawn(async move {
            loop {
                let begins = crate::lock(&host.newest.runs).program == Some(true);
                if begins {
                    host.newest.far.send_replace(Some(HowNew::Looks));
                }
                match host.carries(brings(&host.folder, begins)).await {
                    Ok(true) => host.hands_newest(None),
                    how if host.newest.is_over() => drop(how),
                    how => {
                        let why =
                            how.err().map_or("It was interrupted".into(), |why| format!("It was interrupted: {why}"));
                        host.newest.hears(HowNew::Refused { why });
                    }
                }
                if !host.newest.ended() {
                    return;
                }
            }
        });
    }

    /// A window that is open here gets it, the one with this number or any. A large one, when there is one.
    pub(crate) fn hands_newest(&self, only: Option<u64>) {
        if crate::lock(&self.newest.runs).window.is_none() {
            return;
        }
        let core = self.core();
        let here = core.windows.iter().filter(|(id, it)| it.is_here() && only.is_none_or(|only| only == **id));
        if let Some((_, window)) = here.min_by_key(|(id, it)| (it.small, **id)) {
            say(&window.line, &Down::ComesNewest);
        }
    }

    /// The window with this number says how far it is.
    pub(crate) fn heard_newest(&self, id: u64, far: HowNew) {
        if self.core().windows.get(&id).is_some_and(crate::Window::is_here) {
            self.newest.window_says(far);
        }
    }

    /// True when the program found a window, which has to do it then.
    async fn carries(self: &Arc<Self>, mut run: Command) -> std::io::Result<bool> {
        run.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // Without a console, and no key that ends this engine ends it too.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0200);
        // It outlives this engine, also where a group is ended as one.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut run, 0);
        let mut child = nova_first::alone(|| tokio::process::Command::from(run).spawn())?;
        let out = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let mut lines = BufReader::new(out).lines();
        let mut window = false;
        while let Some(line) = lines.next_line().await? {
            if let Ok(far) = serde_json::from_str::<HowNew>(&line) {
                window |= self.newest.hears(far);
            }
        }
        child.wait().await.map(|_| window)
    }
}
