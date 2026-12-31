//! Bringing this computer to the newest Nova when its person says so at another one of theirs. The engine knows nothing of
//! versions and where they lie: a program that the application gives does it, says a line of JSON for each step, and lives
//! on when this engine makes room for the new one.

use crate::{Host, say};
use nova_link::{Ear, Line};
use nova_model::{Down, HowFar, HowNew, Newest};
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::watch,
    time::sleep,
};

/// How often the names of what works are looked at, only while somebody watches.
const LOOK: Duration = Duration::from_millis(500);

/// The program for this folder of work. `true`: the person pressed it. `false`: it only says how far it is.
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

    /// Whether a program has to be started for it. One at a time, and one that brings it already is enough, as long as it
    /// has not said how it went.
    fn begins(&self, press: bool, now: bool) -> bool {
        let mut runs = crate::lock(&self.runs);
        let over = self.far.borrow().as_ref().is_none_or(HowNew::is_over);
        runs.pressed |= press && (over || runs.program != Some(true));
        if over && (press || self.far.borrow().is_none()) {
            // Whoever pressed must not hear how the one before went, and whoever asks hears at once that somebody is there.
            self.far.send_replace(Some(HowNew::Looks));
        }
        // Said for the update that is under way or begins with it, never for a later one. After the last word of one its
        // program can still be there for a moment.
        runs.now = runs.now && !over || now && (runs.pressed || !over && runs.program == Some(true));
        runs.program.is_none() && {
            runs.program = Some(std::mem::take(&mut runs.pressed));
            true
        }
    }

    /// What the program says that runs now. After a press it is about nothing any more.
    fn hears(&self, far: HowNew) {
        let runs = crate::lock(&self.runs);
        if !runs.pressed {
            self.far.send_replace(Some(far));
        }
    }

    /// It has ended. Whether another one starts, for a press meanwhile.
    fn ended(&self) -> bool {
        let mut runs = crate::lock(&self.runs);
        if runs.pressed {
            *runs = Runs { program: Some(true), pressed: false, now: runs.now };
        } else {
            *runs = Runs::default();
        }
        runs.program.is_some()
    }
}

impl Host {
    /// Only for the person: a window here, or another computer of theirs.
    pub(crate) async fn asked_for_newest(
        self: &Arc<Self>,
        mut ask: Newest,
        ear: &mut Ear,
        line: &Line,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) {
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
            let far = news.borrow_and_update().clone();
            let waits = matches!(far, Some(HowNew::Waits { .. }));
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
                () = sleep(LOOK), if waits => {}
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

    /// It goes on when whoever asked has gone.
    fn starts_newest(self: &Arc<Self>, ask: Newest) {
        let Some(brings) = self.limits.newest else {
            self.newest.far.send_replace(Some(HowNew::Cannot));
            return;
        };
        if !self.newest.begins(ask.begins, ask.now) {
            return;
        }
        let host = self.clone();
        self.spawn(async move {
            loop {
                let begins = crate::lock(&host.newest.runs).program == Some(true);
                if begins {
                    host.newest.far.send_replace(Some(HowNew::Looks));
                }
                let why = host.carries(brings(&host.folder, begins)).await.err();
                let far = host.newest.far.borrow().clone();
                if far.is_none_or(|it| !it.is_over() && !matches!(it, HowNew::Opens { .. })) {
                    let why = why.map_or("The update broke off".into(), |why| format!("The update broke off: {why}"));
                    host.newest.hears(HowNew::Refused { why });
                }
                if !host.newest.ended() {
                    return;
                }
            }
        });
    }

    async fn carries(self: &Arc<Self>, mut run: Command) -> std::io::Result<()> {
        run.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0200);
        // It outlives this engine, also where a group is ended as one.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut run, 0);
        let mut child = nova_first::alone(|| tokio::process::Command::from(run).spawn())?;
        let out = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let mut lines = BufReader::new(out).lines();
        while let Some(line) = lines.next_line().await? {
            let Ok(far) = serde_json::from_str::<HowNew>(&line) else { continue };
            if matches!(far, HowNew::Opens { .. }) {
                let core = self.core();
                for window in core.windows.values().filter(|it| it.device.is_none() && it.guest.is_none()) {
                    say(&window.line, &Down::ComesNewest);
                }
            }
            self.newest.hears(far);
        }
        child.wait().await.map(|_| ())
    }
}
