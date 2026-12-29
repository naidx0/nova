//! Every picture of the window as a line of a file, so that a script can
//! read them. Only with the feature `measure`, and only with `NOVA_FRAMES=<file>`.
//!
//! The kit tells nobody when the screen showed a picture. What is written is when its work began and when it was handed to
//! the graphics card.

use std::fs::File;
use std::io::{LineWriter, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct Meter {
    out: LineWriter<File>,
    /// The same moment on both clocks.
    from: (Instant, f64),
    count: u64,
    now: Option<Picture>,
}

struct Picture {
    began: Instant,
    /// All is placed, and what is left is to paint it.
    placed: Option<Instant>,
    ended: Instant,
    steps: u8,
}

impl Meter {
    pub fn start() -> Option<Self> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self::open(std::env::var_os("NOVA_FRAMES")?, NEXT.fetch_add(1, Ordering::Relaxed))
    }

    fn open(mut path: std::ffi::OsString, window: usize) -> Option<Self> {
        // The companion opens after the main window. It must not truncate or overwrite earlier draws.
        if window != 0 {
            path.push(format!(".{window}"));
        }
        let out = LineWriter::new(File::create(path).ok()?);
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
        Some(Self { out, from: (Instant::now(), epoch), count: 0, now: None })
    }

    pub fn begins(&mut self) {
        self.ends();
        let now = Instant::now();
        self.now = Some(Picture { began: now, placed: None, ended: now, steps: 0 });
    }

    /// The first time all of it is placed, the second time it was handed over. What comes later belongs to a key.
    pub fn goes_on(&mut self) {
        if let Some(it) = self.now.as_mut().filter(|it| it.steps < 2) {
            it.steps += 1;
            it.ended = Instant::now();
            it.placed.get_or_insert(it.ended);
        }
    }

    fn ends(&mut self) {
        let Some(it) = self.now.take() else { return };
        let Some(placed) = it.placed else { return };
        self.count += 1;
        let at = |at: Instant| self.from.1 + (at - self.from.0).as_secs_f64();
        let ms = |from: Instant, to: Instant| (to - from).as_secs_f64() * 1000.0;
        let _ = writeln!(
            self.out,
            "frame {} Drawn {:.6} {:.6} 0 {:.3} {:.3} 0 0 - 0 0{} {}",
            self.count,
            at(it.began),
            at(it.ended),
            ms(it.began, placed),
            ms(placed, it.ended),
            " 0".repeat(11),
            ADDED.take(),
        );
    }
}

#[cfg(windows)]
pub mod edit;

/// Every picture that was really handed to the system, in seconds: `<NOVA_FRAMES>.shown`.
#[cfg(windows)]
static SHOWN: std::sync::LazyLock<Option<std::sync::Mutex<LineWriter<File>>>> = std::sync::LazyLock::new(|| {
    let at = std::path::PathBuf::from(std::env::var_os("NOVA_FRAMES")?).with_extension("shown");
    Some(std::sync::Mutex::new(LineWriter::new(File::create(at).ok()?)))
});

/// Which refresh of the screen showed which picture, as Windows counts both: `<NOVA_FRAMES>.screen`, and at which moment.
#[cfg(windows)]
fn seen(chain: *mut std::ffi::c_void) {
    use windows::{Win32::Graphics::Dxgi::*, core::Interface};
    static SEEN: std::sync::LazyLock<Option<std::sync::Mutex<LineWriter<File>>>> = std::sync::LazyLock::new(|| {
        let at = std::path::PathBuf::from(std::env::var_os("NOVA_FRAMES")?).with_extension("screen");
        Some(std::sync::Mutex::new(LineWriter::new(File::create(at).ok()?)))
    });
    let mut it = DXGI_FRAME_STATISTICS::default();
    // SAFETY: the chain that was just presented, borrowed for one question.
    let said = unsafe { IDXGISwapChain::from_raw_borrowed(&chain).map(|chain| chain.GetFrameStatistics(&mut it)) };
    if let (Some(Ok(())), Some(Ok(mut out)), Ok(now)) =
        (said, SEEN.as_ref().map(|out| out.lock()), SystemTime::now().duration_since(UNIX_EPOCH))
    {
        let _ =
            writeln!(out, "{:.6} {} {} {}", now.as_secs_f64(), it.PresentCount, it.PresentRefreshCount, it.SyncQPCTime);
    }
}

/// A measured field edit, through the first actual Present after it. No controller or file time.
#[cfg(windows)]
pub fn presented(chain: *mut std::ffi::c_void, status: i32) {
    // The hidden desktop can report occlusion even when the application drew the whole picture.
    static RESULT: std::sync::LazyLock<Option<std::sync::Mutex<LineWriter<File>>>> = std::sync::LazyLock::new(|| {
        let at = std::path::PathBuf::from(std::env::var_os("NOVA_FRAMES")?).with_extension("present");
        Some(std::sync::Mutex::new(LineWriter::new(File::options().append(true).open(at).ok()?)))
    });
    static SCENE: std::sync::LazyLock<Option<std::sync::Mutex<LineWriter<File>>>> = std::sync::LazyLock::new(|| {
        let at = std::path::PathBuf::from(std::env::var_os("NOVA_FRAMES")?).with_extension("scene");
        Some(std::sync::Mutex::new(LineWriter::new(File::create_new(at).ok()?)))
    });
    let now = Instant::now();
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|at| at.as_secs_f64());
    let (hwnd, first, tag, edit) = edit::presented(chain as usize, status, now);
    seen(chain);
    if let Some(mut out) = SHOWN.as_ref().and_then(|out| out.lock().ok())
        && let Some(at) = wall
    {
        if let Some(mut result) = RESULT.as_ref().and_then(|out| out.lock().ok()) {
            let _ = writeln!(result, "{at:.6} {} {status}", u8::from(first));
        }
        if let Some(mut scene) = SCENE.as_ref().and_then(|out| out.lock().ok()) {
            let position = edit.as_ref().map_or(0, |it| it.position);
            let _ = writeln!(scene, "{at:.6} {hwnd} {tag} {position}");
        }
        let _ = writeln!(out, "{at:.6}");
    }
    if let Some(edit::Edit { at, count, .. }) = edit
        && let Some(path) = std::env::var_os("NOVA_FRAMES")
    {
        let append = |ext: &str| File::options().append(true).open(std::path::Path::new(&path).with_extension(ext));
        let ms = now.duration_since(at).as_secs_f64() * 1000.0;
        // A later animation may have appended to .shown before the reader sees .input.
        if let Some(stamp) = wall
            && let Ok(mut out) = append("pairs")
        {
            let _ = writeln!(out, "{stamp:.6} {ms} {count} {}", u8::from(first));
        }
        if let Ok(mut out) = append("input") {
            let _ = writeln!(out, "{ms}");
        }
    }
}

/// `NOVA_MOST`: so many pictures a second, for a screen that shows fewer than this one.
pub fn most() -> Option<u32> {
    std::env::var("NOVA_MOST").ok()?.parse().ok()
}

/// Where the lights of a talk are in this picture: `<NOVA_FRAMES>.light`. The second, what the kit takes for now, and the
/// place of the one along the line and of the one over the words.
pub fn lights(ui: &mut stencil_ui::Document) {
    static OUT: std::sync::LazyLock<Option<std::sync::Mutex<LineWriter<File>>>> = std::sync::LazyLock::new(|| {
        let at = std::path::PathBuf::from(std::env::var_os("NOVA_FRAMES")?).with_extension("light");
        Some(std::sync::Mutex::new(LineWriter::new(File::create(at).ok()?)))
    });
    use stencil_ui::css::{LengthContext, Property, Value};
    let Some(Ok(mut out)) = OUT.as_ref().map(|out| out.lock()) else { return };
    let Ok(at) = SystemTime::now().duration_since(UNIX_EPOCH) else { return };
    let _ = write!(out, "{:.6}\t{:.4}", at.as_secs_f64(), ui.now);
    for what in [".edge-light", ".talk-says"] {
        let it = ui.query_all(what).ok().and_then(|all| all.first().copied());
        let _ = match it {
            Some(it) => {
                let wide = ui.rect(it).raw().w;
                let style = &ui.node(it).style().computed;
                let Value::Positions(at) = style.get(Property::BackgroundPosition) else { return };
                // The light is 160 wide on the line. Over the words its place has no part of the whole in it.
                let place = at[0].x.resolve(&LengthContext { percent_base: wide - 160.0, ..Default::default() });
                write!(out, "\t{place:.4}")
            }
            None => write!(out, "\t"),
        };
    }
    let _ = writeln!(out);
}

thread_local! { pub static ADDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[test]
fn two_windows_leave_two_ordered_draw_logs() {
    let at = tempfile::tempdir().unwrap();
    let log = at.path().join("frames.log");
    let frame = |meter: &mut Meter| {
        meter.begins();
        meter.goes_on();
        meter.goes_on();
        meter.ends();
    };
    let mut one = Meter::open(log.clone().into_os_string(), 0).unwrap();
    frame(&mut one);
    let first = std::fs::read(&log).unwrap();
    assert!(first.starts_with(b"frame 1 Drawn "));
    let mut other = Meter::open(log.clone().into_os_string(), 1).unwrap();
    frame(&mut other);
    assert_eq!(std::fs::read(&log).unwrap(), first);
    frame(&mut one);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2);
    let second = std::fs::read_to_string(at.path().join("frames.log.1")).unwrap();
    assert!(second.starts_with("frame 1 Drawn "));
    assert_eq!(second.lines().count(), 1);
}
