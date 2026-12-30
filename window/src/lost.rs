//! The graphics card went away: a new driver, or a laptop that changes from one card to the other. The kit draws nothing
//! more in this program then, so Nova opens itself again. Its engine is a program of its own and works on meanwhile.

use std::cell::RefCell;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use stencil_ui::gfx::{GpuInfo, RenderOptions};
use stencil_window::GpuPolicy;
use stencil_window::system::{MessageBox, MessageKind};

use crate::nova::Nova;
use crate::over::larges::all_close;

/// When it goes away again so soon, Nova waits for as long before it opens itself once more: a session that changes between
/// Remote Desktop and the screen can take it twice. The third time in a row a person decides, or it would go on for ever.
pub const SOON: Duration = Duration::from_secs(10);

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
        Self { since: Instant::now(), now: None, before: BEFORE.load(Relaxed), most: None }
    }
}

impl GpuPolicy for Lost {
    fn lost(&mut self, _: &GpuInfo, _: Option<&str>) {
        self.now = Some(match self.since.elapsed() < SOON {
            false => Now::Opens,
            true if self.before > MOST => Now::Waits,
            true => Now::Asks,
        });
    }

    fn render_options(&mut self) -> RenderOptions {
        RenderOptions { max_fps: self.most, ..RenderOptions::default() }
    }
}

/// So many in a row, for the Nova that opens because of them.
const ROW: &str = "NOVA_LOST";
const MOST: u32 = 2;
static BEFORE: AtomicU32 = AtomicU32::new(0);

/// The first thing in `main`: how many there were before this Nova.
///
/// # Safety
/// No other thread runs yet.
pub unsafe fn heard() {
    BEFORE.store(std::env::var(ROW).ok().and_then(|it| it.parse().ok()).unwrap_or(0), Relaxed);
    // What this one starts is not the next Nova.
    // SAFETY: promised by the caller.
    unsafe { std::env::remove_var(ROW) };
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
    reopens(nova, 0);
}

/// The same because the card went away, so many times in a row by now.
pub fn reopens(nova: &mut Nova, row: u32) {
    AGAIN.set(std::env::current_exe().ok().map(|me| again(&me, row)));
    all_close(nova);
}

fn again(me: &std::path::Path, row: u32) -> Command {
    let mut again = Command::new(me);
    again.args(words(std::env::args().skip(1)));
    if row > 9 {
        again.env(ROW, row.to_string());
    }
    again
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

/// The engine, an agent or a terminal would hand it on, and a Nova that somebody starts in there begins with a count that is
/// not its own.
#[test]
fn how_often_the_card_went_away_is_told_to_the_next_nova_alone() {
    let told = |it: &Command| it.get_envs().find(|it| it.0 == ROW).and_then(|it| it.1?.to_str()?.parse::<u32>().ok());
    let me = std::path::Path::new("nova");
    assert_eq!([0, 1, 2].map(|row| told(&again(me, row))), [None, Some(1), Some(2)]);
    // SAFETY: a test has a process of its own, and reads nothing else of these at the same time.
    unsafe { std::env::set_var(ROW, "2") };
    // SAFETY: as above.
    unsafe { heard() };
    assert_eq!(Lost::default().before, 2);
    assert!(std::env::var_os(ROW).is_none(), "all that this one starts would have it");
}
