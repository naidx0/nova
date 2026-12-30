//! The graphics card went away: a new driver, or a laptop that changes from one card to the other. The kit draws nothing
//! more in this program then, so Nova opens itself again. Its engine is a program of its own and works on meanwhile.

use std::cell::RefCell;
use std::process::Command;
use std::time::{Duration, Instant};

use stencil_ui::gfx::{GpuInfo, RenderOptions};
use stencil_window::GpuPolicy;
use stencil_window::system::{MessageBox, MessageKind};

use crate::nova::Nova;
use crate::over::larges::all_close;

/// When it goes away again so soon, a person decides. Nova would open itself for ever otherwise.
const SOON: Duration = Duration::from_secs(10);

pub struct Lost {
    since: Instant,
    pub now: Option<Now>,
    /// So many went away one soon after the other, and this Nova opened because of the last.
    pub before: u32,
    /// Pictures a second at the most, see `Rate::most`.
    pub most: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    Opens,
    /// Opens as well, once it had time to come to rest.
    Waits,
    Asks,
}

impl Default for Lost {
    fn default() -> Self {
        Self { since: Instant::now(), now: None, before: 0, most: None }
    }
}

impl GpuPolicy for Lost {
    fn lost(&mut self, _: &GpuInfo, _: Option<&str>) {
        self.now = Some(if self.since.elapsed() < SOON { Now::Asks } else { Now::Opens });
    }

    fn render_options(&mut self) -> RenderOptions {
        RenderOptions { max_fps: self.most, ..RenderOptions::default() }
    }
}

/// The system draws this one, so it can be seen.
pub fn question() -> MessageBox {
    MessageBox {
        kind: MessageKind::Warning,
        title: Some("Nova".into()),
        message: "Nova cannot draw its window, because the graphics card stopped.".into(),
        detail: Some("Your agents work on.".into()),
        buttons: vec!["Open Nova again".into(), "Close".into()],
        default: 0,
        cancel: Some(1),
        checkbox: None,
    }
}

thread_local! {
    /// To be started when the last window is gone and all they knew is on the disk.
    static AGAIN: RefCell<Option<Command>> = const { RefCell::new(None) };
}

/// All windows of this program close, and a new one opens them again.
pub fn reopen(nova: &mut Nova) {
    AGAIN.set(std::env::current_exe().ok().map(|me| {
        let mut again = Command::new(me);
        again.args(words(std::env::args().skip(1)));
        again
    }));
    all_close(nova);
}

/// After all that the windows had to keep.
pub fn start() {
    let Some(mut again) = AGAIN.take() else { return };
    // There is only one program for a folder, and that is the new one from now on.
    crate::setup::leaves();
    #[cfg(all(windows, feature = "harness"))]
    crate::setup::report_release("before restart");
    if let Err(why) = nova_first::alone(|| nova_first::lean(&mut again).spawn()) {
        eprintln!("Nova did not open again: {why}");
    }
}

impl Lost {
    #[cfg(test)]
    pub fn opened_before(&mut self, ago: Duration) {
        self.since = Instant::now().checked_sub(ago).unwrap();
    }
}

/// As this one was started. A test that drives this window holds its port until it is gone.
pub fn words(all: impl Iterator<Item = String>) -> Vec<String> {
    // A link was followed when this one opened.
    let mut all = all.filter(|it| !it.starts_with(crate::setup::LINK)).collect::<Vec<_>>();
    if cfg!(feature = "harness")
        && let Some(at) = all.iter().position(|it| it == "--control")
    {
        all.drain(at..all.len().min(at + 2));
    }
    crate::setup::known::on(all)
}
