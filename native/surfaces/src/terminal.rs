//! A live shell: alacritty_terminal's VT state machine and PTY (ConPTY on Windows), read back as
//! lines of coloured runs for GPUI to paint as text, the way Zed's terminal view does.

use std::borrow::Cow;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::task::{Poll, Waker};

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use gpui::{rgb, Hsla};

/// "The screen changed": a flag and the waker of the view waiting on it, so a quiet shell costs nothing.
#[derive(Default)]
struct Dirty {
    set: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

fn changed(d: Arc<Dirty>) -> impl Future<Output = ()> + 'static {
    std::future::poll_fn(move |cx| {
        if d.set.load(Ordering::Acquire) {
            return Poll::Ready(());
        }
        *d.waker.lock().unwrap() = Some(cx.waker().clone());
        if d.set.load(Ordering::Acquire) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
}

impl Dirty {
    fn mark(&self) {
        self.set.store(true, Ordering::Release);
        if let Some(w) = self.waker.lock().unwrap().take() {
            w.wake();
        }
    }
}

/// Events the terminal raises that the session answers on the UI side.
#[derive(Clone)]
struct Listener {
    dirty: Arc<Dirty>,
    exited: Arc<AtomicBool>,
    replies: mpsc::Sender<String>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => self.dirty.mark(),
            Event::PtyWrite(s) => {
                let _ = self.replies.send(s);
                self.dirty.mark();
            }
            Event::Exit | Event::ChildExit(_) => {
                self.exited.store(true, Ordering::Release);
                self.dirty.mark();
            }
            _ => {}
        }
    }
}

/// A run of cells with one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub fg: Hsla,
    pub bold: bool,
}

/// The visible screen: lines of runs and the cursor (line, column).
#[derive(Clone, Debug, Default)]
pub struct Screen {
    pub lines: Vec<Vec<Run>>,
    pub cursor: (usize, usize),
    pub exited: bool,
}

pub struct Session {
    term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    dirty: Arc<Dirty>,
    exited: Arc<AtomicBool>,
    replies: mpsc::Receiver<String>,
    size: (usize, usize),
}

fn window_size(cols: usize, rows: usize) -> WindowSize {
    WindowSize { num_lines: rows as u16, num_cols: cols as u16, cell_width: 8, cell_height: 18 }
}

impl Session {
    /// Starts the user's shell in `cwd` on a `cols` x `rows` screen.
    pub fn spawn(cwd: Option<PathBuf>, cols: usize, rows: usize) -> std::io::Result<Session> {
        let (cols, rows) = (cols.max(10), rows.max(3));
        // macOS's default wraps the shell in /usr/bin/login, which forks: dropping the session HUPs only login, and
        // the orphaned shell stays stuck holding the pty slave, pinning its slot. Enough orphans fill the system's
        // pty table (kern.tty.ptmx_max) and every later spawn on the machine fails ENXIO. Spawning the shell
        // directly makes it the child drop reaps; `-l` keeps it a login shell, the role login's `exec -a` played.
        #[cfg(target_os = "macos")]
        let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).and_then(|program| {
            let name = program.rsplit('/').next().unwrap_or_default();
            matches!(name, "zsh" | "bash" | "fish" | "nu").then(|| tty::Shell::new(program, vec!["-l".into()]))
        });
        #[cfg(not(target_os = "macos"))]
        let shell: Option<tty::Shell> = None;
        let options = tty::Options { shell, working_directory: cwd, drain_on_exit: true, ..Default::default() };
        // openpty fails ENXIO (errno 6) while the pty table is momentarily full; other sessions end and free slots,
        // so wait briefly for one instead of failing the spawn at once.
        let mut pty = None;
        for attempt in 0..10 {
            match tty::new(&options, window_size(cols, rows), 0) {
                Ok(p) => {
                    pty = Some(p);
                    break;
                }
                Err(e) if cfg!(unix) && attempt < 9 && e.raw_os_error() == Some(6) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => return Err(e),
            }
        }
        let pty = pty.expect("the loop only ends with a pty or a returned error");
        let dirty = Arc::new(Dirty { set: AtomicBool::new(true), waker: Mutex::new(None) });
        let exited = Arc::new(AtomicBool::new(false));
        let (tx, replies) = mpsc::channel();
        let listener = Listener { dirty: dirty.clone(), exited: exited.clone(), replies: tx };
        let term = Arc::new(FairMutex::new(Term::new(Config::default(), &TermSize::new(cols, rows), listener.clone())));
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let notifier = Notifier(event_loop.channel());
        let _io = event_loop.spawn();
        Ok(Session { term, notifier, dirty, exited, replies, size: (cols, rows) })
    }

    /// Sends input to the shell.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.notifier.notify(bytes);
    }

    /// Takes the "redraw me" flag and answers any queries the shell made (cursor position,
    /// device attributes).
    pub fn take_dirty(&self) -> bool {
        while let Ok(reply) = self.replies.try_recv() {
            self.notifier.notify(reply.into_bytes());
        }
        self.dirty.set.swap(false, Ordering::AcqRel)
    }

    /// Resolves once the screen has changed since the last [`Session::take_dirty`] (at once if it already has), or
    /// the session is gone.
    pub fn changed(&self) -> impl Future<Output = ()> + 'static {
        changed(self.dirty.clone())
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(10), rows.max(3));
        if (cols, rows) == self.size {
            return;
        }
        self.size = (cols, rows);
        self.notifier.on_resize(window_size(cols, rows));
        self.term.lock().resize(TermSize::new(cols, rows));
    }

    /// The visible screen as styled runs.
    pub fn screen(&self) -> Screen {
        let term = self.term.lock();
        let content = term.renderable_content();
        let rows = term.screen_lines();
        let offset = content.display_offset as i32;
        let mut lines: Vec<Vec<Run>> = vec![Vec::new(); rows];
        let mut text: Vec<String> = vec![String::new(); rows];
        let _ = &mut text;
        for item in content.display_iter {
            let line = (item.point.line.0 + offset) as usize;
            if line >= rows || item.cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let fg = color(item.cell.fg, item.cell.flags.contains(Flags::DIM));
            let bold = item.cell.flags.contains(Flags::BOLD);
            let ch = if item.cell.c == '\t' { ' ' } else { item.cell.c };
            let runs = &mut lines[line];
            match runs.last_mut() {
                Some(r) if r.fg == fg && r.bold == bold => r.text.push(ch),
                _ => runs.push(Run { text: ch.to_string(), fg, bold }),
            }
        }
        // Trailing blanks carry no ink.
        for runs in &mut lines {
            while let Some(last) = runs.last_mut() {
                let trimmed = last.text.trim_end().len();
                if trimmed == 0 {
                    runs.pop();
                } else {
                    last.text.truncate(trimmed);
                    break;
                }
            }
        }
        let c = content.cursor.point;
        Screen { lines, cursor: ((c.line.0 + offset).max(0) as usize, c.column.0), exited: self.exited() }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
        // Whoever waits on `changed` hears that the session is gone.
        self.dirty.mark();
    }
}

/// The dark terminal palette (COMPONENTS G "Terminal surface": text `#e8e8ec`, dim `#7a7a82`).
pub fn color(c: Color, dim: bool) -> Hsla {
    const ANSI: [u32; 16] = [
        0x1c1c20, 0xe5484d, 0x4f9a64, 0xd9a85a, 0x5b8def, 0xb3a6da, 0x5fb3b3, 0xe8e8ec, 0x7a7a82, 0xff6b6b, 0x7eb89c, 0xe5c07b, 0x7aa2f7,
        0xc4b5fd, 0x8cc2aa, 0xffffff,
    ];
    let h: Hsla = match c {
        Color::Named(NamedColor::Foreground) | Color::Named(NamedColor::BrightForeground) => rgb(0xe8e8ec).into(),
        Color::Named(NamedColor::DimForeground) => rgb(0x7a7a82).into(),
        Color::Named(n) if (n as usize) < 16 => rgb(ANSI[n as usize]).into(),
        Color::Named(_) => rgb(0xe8e8ec).into(),
        Color::Indexed(i) if (i as usize) < 16 => rgb(ANSI[i as usize]).into(),
        Color::Indexed(i) if i >= 232 => {
            let v = 8 + (i as u32 - 232) * 10;
            rgb((v << 16) | (v << 8) | v).into()
        }
        Color::Indexed(i) => {
            let i = i as u32 - 16;
            let step = |v: u32| if v == 0 { 0 } else { 55 + v * 40 };
            rgb((step(i / 36) << 16) | (step((i / 6) % 6) << 8) | step(i % 6)).into()
        }
        Color::Spec(rgbv) => rgb(((rgbv.r as u32) << 16) | ((rgbv.g as u32) << 8) | rgbv.b as u32).into(),
    };
    if dim {
        h.opacity(0.6)
    } else {
        h
    }
}

/// The bytes a key sends: text as typed, the named keys as the VT sequences shells expect.
pub fn key_bytes(key: &str, typed: Option<&str>, ctrl: bool, alt: bool) -> Option<Vec<u8>> {
    if ctrl && key.chars().count() == 1 {
        let c = key.chars().next()?.to_ascii_lowercase();
        if c.is_ascii_lowercase() {
            return Some(vec![(c as u8) & 0x1f]);
        }
    }
    let named: Option<&[u8]> = match key {
        "enter" => Some(b"\r"),
        "backspace" => Some(b"\x7f"),
        "tab" => Some(b"\t"),
        "escape" => Some(b"\x1b"),
        "up" => Some(b"\x1b[A"),
        "down" => Some(b"\x1b[B"),
        "right" => Some(b"\x1b[C"),
        "left" => Some(b"\x1b[D"),
        "home" => Some(b"\x1b[H"),
        "end" => Some(b"\x1b[F"),
        "delete" => Some(b"\x1b[3~"),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        _ => None,
    };
    if let Some(n) = named {
        return Some(n.to_vec());
    }
    let t = typed.filter(|t| !t.is_empty())?;
    let mut out = Vec::new();
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(t.as_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Polls a future on this thread until it is ready, parking between wakes.
    fn block_on<F: Future>(f: F) -> F::Output {
        struct Unpark(std::thread::Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut cx = std::task::Context::from_waker(&waker);
        let mut f = std::pin::pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            std::thread::park();
        }
    }

    #[test]
    fn a_waiter_sleeps_until_the_screen_changes() {
        let d = Arc::new(Dirty::default());
        let l = Listener { dirty: d.clone(), exited: Arc::new(AtomicBool::new(false)), replies: mpsc::channel().0 };
        let t = std::thread::spawn(move || block_on(changed(d)));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!t.is_finished(), "nothing changed: the waiter sleeps");
        l.send_event(Event::Wakeup);
        t.join().unwrap();
    }

    #[test]
    fn keys_map_to_vt_bytes() {
        assert_eq!(key_bytes("c", Some("c"), true, false), Some(vec![3]));
        assert_eq!(key_bytes("enter", None, false, false), Some(b"\r".to_vec()));
        assert_eq!(key_bytes("up", None, false, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(key_bytes("a", Some("a"), false, true), Some(vec![0x1b, b'a']));
        assert_eq!(key_bytes("f5", None, false, false), None);
    }

    #[test]
    fn the_palette_covers_named_indexed_and_true_colour() {
        let fg = color(Color::Named(NamedColor::Foreground), false);
        assert_eq!(fg, rgb(0xe8e8ec).into());
        assert_eq!(color(Color::Indexed(1), false), rgb(0xe5484d).into());
        assert_eq!(color(Color::Indexed(232), false), rgb(0x080808).into());
        assert!(color(Color::Named(NamedColor::Red), true).a < 1.0);
    }

    /// Runs a real shell through ConPTY / a PTY: wait for its prompt, echo a marker and find both
    /// the command and its output on the screen. The bounds are generous because a loaded machine
    /// (several builds at once) can take a long time to start PowerShell; the check is unchanged.
    #[test]
    fn a_shell_echoes_into_the_screen() {
        const MARK: &str = "nova-surfaces-ok";
        let bound = std::time::Duration::from_secs(120);
        // Wide enough that a long prompt and the command stay on one line; a wrap would still match
        // because the check reads the screen with its line breaks removed.
        let s = Session::spawn(None, 200, 24).expect("spawn the shell");
        let screen = |s: &Session| -> String {
            let _ = s.take_dirty();
            s.screen().lines.iter().map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>() + "\n").collect()
        };
        let wait = |what: &str, done: &dyn Fn(&str) -> bool| {
            let start = std::time::Instant::now();
            loop {
                let text = screen(&s);
                if done(&text) {
                    return start.elapsed();
                }
                assert!(
                    start.elapsed() < bound,
                    "{what}: not seen within {}s (the shell may be starved, or input was lost). Screen:\n{text}",
                    bound.as_secs()
                );
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        };
        let ready = wait("the shell's prompt", &|t: &str| !t.trim().is_empty());
        s.write(format!("echo {MARK}\r").into_bytes());
        let echoed = wait("the command and its output", &|t: &str| t.replace('\n', "").matches(MARK).count() >= 2);
        eprintln!("prompt after {ready:?}, echo after {echoed:?}");
    }
}
