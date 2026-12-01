//! Local UI settings: one small JSON file in the app's data folder (`SEQUENCE_DATA`, else
//! `~/.sequence`, as the core's `data_dir`), `ui-settings.json`. It holds what the front end alone
//! decides: whether onboarding has run, and a flat string map the Settings store, the shell and the
//! root view share (keys agreed in native/README.md "Local UI settings").
//!
//! Reads come from an in-memory copy loaded once; every `set` writes the whole file (encode first,
//! then a temp file renamed over the old one). Nothing touches the data folder until the app calls
//! [`enable`] at launch, so tests and scene renders never read or write the person's settings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use serde_json::Value;

pub const FILE: &str = "ui-settings.json";

type Map = BTreeMap<String, Value>;

static ENABLED: AtomicBool = AtomicBool::new(false);
/// The copy loaded at first use, with the folder it was read from: a different folder (a test that moved
/// `SEQUENCE_DATA`) reads its own file, never the last folder's keys written into it.
static CACHE: Mutex<Option<(PathBuf, Map)>> = Mutex::new(None);

/// The cached copy of `dir`'s file, read again when the cache holds another folder's.
fn cached<'a>(c: &'a mut Option<(PathBuf, Map)>, dir: &Path) -> &'a mut Map {
    if c.as_ref().is_none_or(|(d, _)| d != dir) {
        *c = Some((dir.to_path_buf(), read_map(dir)));
    }
    &mut c.as_mut().expect("just filled").1
}

/// How many times the store was switched on: an [`enable_for_this_test`] off-switch only turns off its own switch-on.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The app at launch: read and write the person's settings from now on.
pub fn enable() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    ENABLED.store(true, Ordering::Relaxed);
}

/// A test's [`enable`]: on until this test's thread ends, pass or panic (libtest runs each test on a thread of its own),
/// so a later test in the same process (`cargo test --test-threads=1`) never inherits the store switched on, writing
/// into a folder that is not its own (a remembered settings page opened Providers where General was expected). A
/// later switch-on is left alone even when this thread's end runs after it.
pub fn enable_for_this_test() {
    struct Off(u64);
    impl Drop for Off {
        fn drop(&mut self) {
            if GENERATION.load(Ordering::Relaxed) == self.0 {
                isolate();
            }
        }
    }
    thread_local! {
        static OFF: std::cell::RefCell<Option<Off>> = const { std::cell::RefCell::new(None) };
    }
    enable();
    let generation = GENERATION.load(Ordering::Relaxed);
    OFF.with(|o| *o.borrow_mut() = Some(Off(generation)));
}

/// Scene renders: never read or write the person's settings (the default; kept explicit).
pub fn isolate() {
    ENABLED.store(false, Ordering::Relaxed);
}

/// The data folder: `SEQUENCE_DATA`, else `<home>/.sequence`.
pub fn data_dir() -> Option<PathBuf> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    if let Some(d) = std::env::var_os("SEQUENCE_DATA").filter(|v| !v.is_empty()) {
        return Some(d.into());
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".sequence"))
}

fn read_map(dir: &Path) -> Map {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|s| crate::json_from_str::<Map>(&s).ok()).unwrap_or_default()
}

fn write_map(dir: &Path, map: &Map) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut body = crate::json_to_string_pretty(map).map_err(std::io::Error::other)?.into_bytes();
    body.push(b'\n');
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, dir.join(FILE))
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The value of `key` in `dir`'s file.
pub fn get_in(dir: &Path, key: &str) -> Option<String> {
    read_map(dir).get(key).and_then(as_text)
}

/// Sets `key` to `value` in `dir`'s file, keeping every other key.
pub fn set_in(dir: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let mut map = read_map(dir);
    map.insert(key.to_string(), Value::String(value.to_string()));
    write_map(dir, &map)
}

/// The value of `key` (from the copy loaded at first use).
pub fn get(key: &str) -> Option<String> {
    let dir = data_dir()?;
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cached(&mut c, &dir).get(key).and_then(as_text)
}

/// `get(key) == "true"`, else `default`.
pub fn flag(key: &str, default: bool) -> bool {
    get(key).map(|v| v == "true").unwrap_or(default)
}

/// Sets `key` and saves the file.
pub fn set(key: &str, value: &str) {
    let Some(dir) = data_dir() else { return };
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = cached(&mut c, &dir);
    if map.get(key).and_then(as_text).as_deref() == Some(value) {
        return;
    }
    map.insert(key.to_string(), Value::String(value.to_string()));
    if let Err(e) = write_map(&dir, map) {
        eprintln!("could not save {}: {e}", dir.join(FILE).display());
    }
}

/// True once onboarding finished (or was skipped to the end) in `dir`.
pub fn onboarded_in(dir: &Path) -> bool {
    matches!(read_map(dir).get("onboarded"), Some(Value::Bool(true)))
}

/// Records that onboarding ran, keeping the other keys.
pub fn set_onboarded_in(dir: &Path) -> std::io::Result<()> {
    let mut map = read_map(dir);
    map.insert("onboarded".into(), Value::Bool(true));
    write_map(dir, &map)
}

pub fn onboarded() -> bool {
    data_dir().is_some_and(|d| onboarded_in(&d))
}

pub fn set_onboarded() {
    if let Some(d) = data_dir() {
        if let Err(e) = set_onboarded_in(&d) {
            eprintln!("could not save {}: {e}", d.join(FILE).display());
        }
        let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((dir, m)) = c.as_mut() {
            if *dir == d {
                m.insert("onboarded".into(), Value::Bool(true));
            }
        }
    }
}

/// The theme the person chose in Settings > General: System follows the OS while the app runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Light,
    Dark,
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System];

    pub fn word(self) -> &'static str {
        match self {
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::System => "System",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.word().eq_ignore_ascii_case(s.trim()))
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(2)
    }

    /// The mode it draws in when the OS looks like `appearance`.
    pub fn mode(self, appearance: gpui::WindowAppearance) -> nova_kit::Mode {
        use gpui::WindowAppearance as A;
        match self {
            ThemeChoice::Light => nova_kit::Mode::Light,
            ThemeChoice::Dark => nova_kit::Mode::Dark,
            ThemeChoice::System => match appearance {
                A::Dark | A::VibrantDark => nova_kit::Mode::Dark,
                _ => nova_kit::Mode::Light,
            },
        }
    }
}

struct Chosen(ThemeChoice);
impl gpui::Global for Chosen {}

/// The chosen theme: this session's pick, else the saved `settings.theme`, else System (the app
/// launches on the OS look). Renders and tests have no saved file: there the drawn mode stands in.
pub fn theme_choice(cx: &gpui::App) -> ThemeChoice {
    use nova_kit::ActiveTheme;
    if let Some(c) = cx.try_global::<Chosen>() {
        return c.0;
    }
    match get("settings.theme").and_then(|s| ThemeChoice::parse(&s)) {
        Some(c) => c,
        None if data_dir().is_some() => ThemeChoice::System,
        None if cx.theme().mode == nova_kit::Mode::Dark => ThemeChoice::Dark,
        None => ThemeChoice::Light,
    }
}

/// Picks `choice`: the app redraws in it now, and it is saved for the next launch.
pub fn choose_theme(choice: ThemeChoice, window: &mut gpui::Window, cx: &mut gpui::App) {
    cx.set_global(Chosen(choice));
    set("settings.theme", choice.word());
    nova_kit::theme::set_mode(choice.mode(window.appearance()), cx);
}

/// Applies `choice` from an app-wide event (`settings://changed`) without a specific window handle: updates the active
/// mode across open windows and persists `settings.theme` for the next launch.
pub fn apply_theme(choice: ThemeChoice, cx: &mut gpui::App) {
    cx.set_global(Chosen(choice));
    set("settings.theme", choice.word());
    let mode = match choice {
        ThemeChoice::Light => nova_kit::Mode::Light,
        ThemeChoice::Dark => nova_kit::Mode::Dark,
        ThemeChoice::System => cx
            .windows()
            .into_iter()
            .find_map(|w| w.update(cx, |_, window, _| choice.mode(window.appearance())).ok())
            .unwrap_or(nova_kit::Mode::Light),
    };
    nova_kit::theme::set_mode(mode, cx);
}

/// The OS look changed: with System chosen, the app follows it at once.
pub fn follow_system(appearance: gpui::WindowAppearance, cx: &mut gpui::App) {
    let choice = theme_choice(cx);
    if choice == ThemeChoice::System {
        nova_kit::theme::set_mode(choice.mode(appearance), cx);
    }
}

struct Watching(#[allow(dead_code)] gpui::Subscription);
impl gpui::Global for Watching {}

/// Whether the app follows the OS look (the root view started watching it).
pub fn watching(cx: &gpui::App) -> bool {
    cx.has_global::<Watching>()
}

/// Starts following the OS look for `window` (once per app; the root view calls it every frame).
pub fn watch_appearance<V: 'static>(window: &mut gpui::Window, cx: &mut gpui::Context<V>) {
    if cx.has_global::<Watching>() {
        return;
    }
    let sub = cx.observe_window_appearance(window, |_, window, cx| follow_system(window.appearance(), cx));
    cx.set_global(Watching(sub));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sequence-ui-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_flag_round_trips_in_its_own_folder() {
        let dir = scratch("flag");
        assert!(!onboarded_in(&dir), "a fresh folder has not onboarded");
        set_onboarded_in(&dir).unwrap();
        assert!(onboarded_in(&dir));
        std::fs::write(dir.join(FILE), "{\"onboarded\": false}").unwrap();
        assert!(!onboarded_in(&dir), "false reads as false");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keys_round_trip_and_keep_each_other() {
        let dir = scratch("keys");
        assert_eq!(get_in(&dir, "settings.theme"), None);
        set_in(&dir, "settings.theme", "Dark").unwrap();
        set_onboarded_in(&dir).unwrap();
        set_in(&dir, "marks.researcher", "lines,3,-45,1,0").unwrap();
        assert_eq!(get_in(&dir, "settings.theme").as_deref(), Some("Dark"), "onboarding keeps the other keys");
        assert_eq!(get_in(&dir, "marks.researcher").as_deref(), Some("lines,3,-45,1,0"));
        assert!(onboarded_in(&dir));
        assert_eq!(get_in(&dir, "onboarded").as_deref(), Some("true"));
        assert!(!dir.join(format!("{FILE}.tmp")).exists(), "the temp file is renamed away");
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(get_in(&dir, "settings.theme"), None, "a broken file reads as empty");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A test's switch-on ends with its thread, and a thread ending after a newer switch-on leaves that one on.
    #[test]
    fn a_tests_switch_on_ends_with_its_thread() {
        std::thread::spawn(enable_for_this_test).join().unwrap();
        assert!(!ENABLED.load(Ordering::Relaxed), "off once the test's thread ended");
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (on_tx, on_rx) = std::sync::mpsc::channel::<()>();
        let old = std::thread::spawn(move || {
            enable_for_this_test();
            on_tx.send(()).unwrap();
            rx.recv().unwrap();
        });
        on_rx.recv().unwrap();
        enable();
        tx.send(()).unwrap();
        old.join().unwrap();
        assert!(ENABLED.load(Ordering::Relaxed), "a newer switch-on outlives the older thread");
        isolate();
    }

    /// The cached copy belongs to the folder it was read from: a second folder reads its own file, and a key set in
    /// the first never shows in (or is written into) the second (import_failures' flag leaked into import_offer's
    /// folder under one process).
    #[test]
    fn the_cache_belongs_to_its_folder() {
        let (a, b) = (scratch("cache-a"), scratch("cache-b"));
        set_in(&a, "import.done", "false").unwrap();
        let mut c = None;
        assert_eq!(cached(&mut c, &a).get("import.done").and_then(as_text).as_deref(), Some("false"));
        assert_eq!(cached(&mut c, &b).get("import.done"), None, "another folder reads its own file");
        cached(&mut c, &b).insert("k".into(), Value::String("v".into()));
        assert_eq!(cached(&mut c, &b).get("k").and_then(as_text).as_deref(), Some("v"), "the same folder keeps its copy");
        for d in [a, b] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
