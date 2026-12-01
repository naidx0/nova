//! 836 (owner: "import all session history"): Import everything brings each agent's past sessions in as read-only
//! threads. The import runs for real, through the Import page's own button, against a throwaway home this test owns
//! (the boot's own): fake fixture transcripts only, never the person's sessions or store.

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::pages::foundations::settings as stored;
use nova_scenes::pages::settings::state;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::path::{Path, PathBuf};

/// The cases share the process's HOME: one at a time.
static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// What these tests point at their own folders, put back as it was when each test ends (pass or panic), so a later test
/// in the same process never inherits a swept HOME (`cargo test --test-threads=1`).
const ENV: &[&str] = &["HOME", "USERPROFILE", "CODEX_HOME", "CLAUDE_CONFIG_DIR", "SEQUENCE_DATA"];

const CLAUDE: [&str; 3] = ["0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f", "1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f", "2b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f"];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sessions").join(name)
}

fn claude_at(home: &Path, id: &str) -> PathBuf {
    let p = home.join(format!(".claude/projects/-Users-sam-app/{id}.jsonl"));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    p
}

fn claude(home: &Path, id: &str) {
    std::fs::copy(fixture("claude-session.jsonl"), claude_at(home, id)).unwrap();
}

fn codex(home: &Path) {
    let p = home.join(".codex/sessions/2026/03/05/rollout-2026-03-05T09-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::copy(fixture("codex-rollout.jsonl"), p).unwrap();
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
}

/// Boots on a throwaway home that `plant` filled and opens Settings > Import. Returns the window and the data folder.
fn open<'a>(cx: &'a mut TestAppContext, tag: &str, plant: impl Fn(&Path)) -> (&'a mut VisualTestContext, PathBuf) {
    cx.executor().allow_parking();
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes(tag);
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::remove_var("CODEX_HOME");
    std::env::remove_var("CLAUDE_CONFIG_DIR");
    std::env::set_var("SEQUENCE_DATA", &data);
    stored::enable_for_this_test();
    stored::set(state::IMPORT_DONE, "false");
    plant(&home);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("import".into()), Chrome::Mac));
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    frame(cx);
    (cx, data)
}

/// Clicks Import everything and waits for the import to end; the line it left.
fn import(cx: &mut VisualTestContext) -> Option<String> {
    let all = cx.debug_bounds("import-all").expect("Import everything on the Import page");
    cx.simulate_click(all.center(), Modifiers::none());
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|_, cx| state::ui(cx).import_run != state::ImportRun::Running) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frame(cx);
    cx.update(|_, cx| state::ui(cx).import_line.as_ref().map(|l| l.to_string()))
}

/// The store's imported threads, by id.
fn imported(cx: &mut VisualTestContext) -> Vec<i64> {
    cx.update(|_, cx| {
        let api = nova_data::api(cx).unwrap();
        let ids: Vec<i64> = api.list_threads().unwrap().into_iter().map(|t| t.id).collect();
        let s = api.store.lock().unwrap();
        ids.into_iter().filter(|id| s.imported_key(*id).unwrap().is_some()).collect()
    })
}

#[gpui::test]
fn every_agents_past_sessions_come_in_as_threads_and_never_twice(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, data) = open(cx, "import-sessions-836-all", |home| {
        claude(home, CLAUDE[0]);
        claude(home, CLAUDE[1]);
        codex(home);
    });
    assert!(cx.debug_bounds("history-claude-count").is_some(), "the row counts Claude Code's sessions");
    assert!(cx.debug_bounds("history-claude-later").is_none(), "and no longer says they come in a later update");
    assert_eq!(import(cx).as_deref(), Some("Imported 3 sessions"));
    assert_eq!(imported(cx).len(), 3, "two Claude Code sessions and one Codex session, each a thread");
    assert_eq!(cx.update(|_, cx| state::ui(cx).import_run), state::ImportRun::Done);
    assert_eq!(stored::get_in(&data, state::IMPORT_DONE).as_deref(), Some("true"));
    assert!(cx.debug_bounds("history-claude-imported").is_some() && cx.debug_bounds("history-codex-imported").is_some(), "each row says Imported");
    // A second click: the same three threads, and nothing new said to have come in.
    assert_eq!(import(cx).as_deref(), Some("Nothing new to import"));
    assert_eq!(imported(cx).len(), 3, "no session comes in twice");
}

/// Owner, walk Nov 29 16:22, shot 28: "Where is memory?" Import everything also brings Claude Code's memory notes and
/// its CLAUDE.md rules into Memory, says so, and lists Memory among what came in.
#[gpui::test]
fn memory_comes_in_with_everything_and_says_where(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, _data) = open(cx, "import-sessions-p3-memory", |home| {
        claude(home, CLAUDE[0]);
        let mem = home.join(".claude/projects/-Users-sam-app/memory");
        std::fs::create_dir_all(&mem).unwrap();
        std::fs::write(mem.join("note.md"), "# Deploys\nShip on Tuesdays.").unwrap();
        std::fs::write(home.join(".claude/CLAUDE.md"), "Use tabs.").unwrap();
    });
    // The test owns a short work folder: core links a folder by its path, at most 120 characters, and this test's
    // temporary home is deeper than that.
    let work = std::env::temp_dir().join(format!("p3m-{}", std::process::id()));
    cx.update(|_, cx| cx.set_global(nova_scenes::pages::settings::setup::Home(work.clone())));
    let line = import(cx).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work);
    assert!(line.contains("into Memory"), "the line says memory came in: {line}");
    let came = cx.update(|_, cx| state::ui(cx).import_came.clone());
    assert!(came.iter().any(|c| c.0 == "Memory" && c.1 > 0 && c.2 == "memory"), "Memory is listed with a link: {came:?}");
    assert!(came.iter().any(|c| c.0 == "Threads" && c.1 == 1), "and the session: {came:?}");
}

/// The unreadable session is one the core refuses: its file has a second name (a hard link), never opened as a session.
#[cfg(unix)]
#[gpui::test]
fn a_session_that_could_not_be_read_is_counted_and_the_import_stays_offered(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, data) = open(cx, "import-sessions-836-failed", |home| {
        claude(home, CLAUDE[0]);
        std::fs::copy(fixture("claude-session.jsonl"), home.join("elsewhere.jsonl")).unwrap();
        std::fs::hard_link(home.join("elsewhere.jsonl"), claude_at(home, CLAUDE[2])).unwrap();
    });
    assert_eq!(import(cx).as_deref(), Some("Imported 1 session; 1 session could not be read"));
    assert_eq!(imported(cx).len(), 1, "the readable session came in");
    assert_eq!(cx.update(|_, cx| state::ui(cx).import_run), state::ImportRun::Failed);
    assert_ne!(stored::get_in(&data, state::IMPORT_DONE).as_deref(), Some("true"), "an import that left a session out is not remembered as done");
    assert!(cx.debug_bounds("history-claude-imported").is_none(), "the row does not say Imported");
}

#[gpui::test]
fn an_imported_thread_opens_with_its_messages_and_no_composer(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, _) = open(cx, "import-sessions-836-open", |home| claude(home, CLAUDE[0]));
    assert_eq!(import(cx).as_deref(), Some("Imported 1 session"));
    let id = *imported(cx).first().expect("the imported thread");
    let key = format!("t{id}");
    cx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::Channel(key.clone().into()), w, cx));
    frame(cx);
    let said = cx.update(|_, cx| format!("{:?}", nova_scenes::chat::thread(&key, cx).read(cx).model.items));
    assert!(said.contains("Why does the login page loop?") && said.contains("The redirect sends you back to /login."), "its turns are in the thread: {said}");
    assert!(cx.debug_bounds("imported-read-only").is_some(), "one quiet line says it is an imported session");
    let composer: &'static str = Box::leak(format!("composer-{key}-box").into_boxed_str());
    assert!(cx.debug_bounds(composer).is_none(), "no composer offers to send into it");
    // A thread made here keeps its composer.
    let own = cx.update(|_, cx| nova_data::api(cx).unwrap().store.lock().unwrap().create_thread("Mine", "claude", None).unwrap());
    let key = format!("t{own}");
    cx.update(|w, cx| nova_scenes::pages::settings::navigate(Route::Channel(key.clone().into()), w, cx));
    frame(cx);
    let composer: &'static str = Box::leak(format!("composer-{key}-box").into_boxed_str());
    assert!(cx.debug_bounds(composer).is_some() && cx.debug_bounds("imported-read-only").is_none(), "its composer is there");
}

/// PR 994 review: the store is not held while an agent's session files are read. Another thread takes the store again
/// and again while Import everything runs over 300 fake sessions and counts the threads in it: a count strictly between
/// none and all of them is a store taken between two sessions. With the store held for the agent's whole import the
/// only counts there are to see are none and all. No time is measured.
#[gpui::test]
fn the_store_is_free_between_sessions_while_an_import_runs(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicBool, Ordering};
    const N: usize = 300;
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, _) = open(cx, "import-sessions-994-free", |home| (0..N).for_each(|i| claude(home, &format!("{i:08x}-1a2b-4c3d-8e9f-0a1b2c3d4e5f"))));
    let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
    let before = api.list_threads().unwrap().len();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let watcher = std::thread::spawn({
        let (api, stop) = (api.clone(), stop.clone());
        move || {
            let mut between = 0;
            while !stop.load(Ordering::Relaxed) {
                let n = api.list_threads().unwrap().len() - before;
                between += usize::from(n > 0 && n < N);
                // Leaves the store to the import between two looks (a lock is not handed over in turn).
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            between
        }
    });
    let said = import(cx);
    stop.store(true, Ordering::Relaxed);
    let between = watcher.join().unwrap();
    assert_eq!(said.as_deref(), Some("Imported 300 sessions"));
    assert_eq!(imported(cx).len(), N);
    assert!(between > 0, "the store was never taken between two sessions: it was held for the whole import");
}

/// PR 994 review: a click while an import runs starts no second import, so the line left is the first import's (a
/// second import finds nothing new and would say so last). Another thread holds the store until the second click is
/// in, so the first import cannot have ended before it (it lets go after five seconds whatever happens).
#[gpui::test]
fn a_click_while_an_import_runs_starts_no_second_import(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, _) = open(cx, "import-sessions-994-twice", |home| CLAUDE.iter().for_each(|id| claude(home, id)));
    let store = cx.update(|_, cx| nova_data::api(cx).unwrap().store.clone());
    let (held, on_held) = std::sync::mpsc::channel::<()>();
    let (free, on_free) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        let guard = store.lock().unwrap();
        held.send(()).unwrap();
        let _ = on_free.recv_timeout(std::time::Duration::from_secs(5));
        drop(guard);
    });
    on_held.recv().unwrap();
    let all = cx.debug_bounds("import-all").expect("Import everything on the Import page");
    cx.simulate_click(all.center(), Modifiers::none());
    assert_eq!(cx.update(|_, cx| state::ui(cx).import_run), state::ImportRun::Running, "the first import is running at the second click");
    cx.simulate_click(all.center(), Modifiers::none());
    free.send(()).unwrap();
    holder.join().unwrap();
    // Until the first import ends, and then a second one's time to end after it.
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|_, cx| state::ui(cx).import_run != state::ImportRun::Running) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for _ in 0..100 {
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frame(cx);
    assert_eq!(cx.update(|_, cx| state::ui(cx).import_line.as_ref().map(|l| l.to_string())).as_deref(), Some("Imported 3 sessions"), "the line is the first import's");
    assert_eq!(cx.update(|_, cx| state::ui(cx).import_run), state::ImportRun::Done);
    assert_eq!(imported(cx).len(), 3);
}
