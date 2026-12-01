//! 770 (owner: "import all session history; one-click setups; get in, get out"): the first New thread offers Settings >
//! Import's Import everything when Import finds another agent's own files on this computer, in the notice row the
//! no-provider notice uses (101n). The import runs for real against a throwaway home: this test binary points HOME
//! there, since the core's import reads the process's home (`user_home`), never the person's own. The local UI settings
//! are on, in the boot's throwaway data folder, so the stored "imported" flag is the one the app keeps.

use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_MIN_W, WINDOW_W};
use nova_scenes::pages::foundations::settings as stored;
use nova_scenes::pages::settings::{clis, state};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The cases share the process's HOME and SEQUENCE_DATA: one at a time.
static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// What these tests point at their own folders, put back as it was when each test ends (pass or panic), so a later test
/// in the same process never inherits a swept HOME (`cargo test --test-threads=1`).
const ENV: &[&str] = &["HOME", "USERPROFILE", "CODEX_HOME", "SEQUENCE_DATA"];

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    // A refresh draws the cached page column again: the home's files changed under it.
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
}

/// Runs the app until `done`: the import and a turn run on the back end's own runtime. At most 10 s.
fn settle(cx: &mut VisualTestContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|_, cx| done(cx)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("never settled: {:?}", cx.update(|_, cx| state::ui(cx).import_line.clone()));
}

fn installed() -> clis::Cli {
    clis::Cli {
        kind: "claude".into(),
        name: "Claude Code".into(),
        path: Some(std::path::PathBuf::from("/x/claude")),
        version: None,
        sign_in: clis::SignIn::SignedIn,
        account: None,
        env: vec![],
        cwd: None,
        install: None,
    }
}

fn line(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| state::ui(cx).import_line.as_ref().map(|l| l.to_string()))
}

fn go(nova: &gpui::Entity<Nova>, to: Route, cx: &mut VisualTestContext) {
    nova.update(cx, |n, cx| {
        n.route = to;
        cx.notify();
    });
    frame(cx);
}

/// The row's parts all inside the row, and the row on the composer's column (no overflow at any width).
fn inside(cx: &mut VisualTestContext, parts: &[&'static str], composer: &'static str) {
    let row = cx.debug_bounds("import-offer").expect("the row");
    let c = cx.debug_bounds(composer).expect("the composer");
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= 1.;
    // Contract change (Max, Nov 27 walk, 03.png; was the composer's full span): the shelf stands TRAY_INSET in from
    // each side, as the Ask tray does, so its square foot hides behind the pill's round ends.
    let inset = px(nova_scenes::chat::items::TRAY_INSET);
    assert!(near(row.left(), c.left() + inset) && near(row.right(), c.right() - inset), "the row stands in from the composer's ends: {row:?} {c:?}");
    for p in parts {
        let b = cx.debug_bounds(p).unwrap_or_else(|| panic!("{p} is not drawn"));
        assert!(b.left() >= row.left() && b.right() <= row.right() && b.top() >= row.top() && b.bottom() <= row.bottom(), "{p} inside the row: {b:?} {row:?}");
    }
}

/// 853: only the person's own lines hide the offer. A Pilot's delegation and a teammate's synced line are
/// user/text rows too, but not theirs: the offer stays until the person writes.
#[gpui::test]
fn only_the_persons_own_lines_hide_the_import_offer(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    cx.executor().allow_parking();
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes("import-offer-853");
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::remove_var("CODEX_HOME");
    std::env::set_var("SEQUENCE_DATA", &data);
    stored::enable_for_this_test();
    let api = booted.api.clone();
    // A Pilot's delegation goal in its sub-thread and a teammate's synced line in a channel: user/text rows
    // authored by someone else (threadtools' thread_child, groupchat's begin_chat_turn).
    let crew = {
        let s = api.store.lock().unwrap();
        let sub = s.create_thread_as("Audit the signup flow", "claude", None, "handoff", None).unwrap();
        let crew = s.create_thread_as("Crew", "claude", None, "chat", None).unwrap();
        s.add_message_by(sub, "user", "text", "Audit the signup flow", Some("mate:ada")).unwrap();
        s.add_message_by(crew, "user", "text", "Standup: the fix ships Friday", Some("priya")).unwrap();
        crew
    };
    std::fs::write(home.join(".claude.json"), "{\"mcpServers\":{}}").unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        clis::set(cx, vec![installed()]);
    });
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    frame(cx);
    assert!(cx.debug_bounds("import-offer").is_some(), "a Pilot's or a teammate's line is not the person's");

    // The person's own line, as a chat stores it (member id `me`), hides the offer.
    api.store.lock().unwrap().add_message_by(crew, "user", "text", "Ship it", Some("me")).unwrap();
    go(&nova, Route::Home, cx);
    go(&nova, Route::NewThread, cx);
    assert!(cx.debug_bounds("import-offer").is_none(), "the person's own line hides it");
}

#[gpui::test]
fn the_first_new_thread_offers_import_everything_until_an_import_or_a_send(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    cx.executor().allow_parking();
    // Pages open at rest: the bounds below are read right after a page opens, not mid-rise.
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes("import-offer-770");
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::remove_var("CODEX_HOME");
    std::env::set_var("SEQUENCE_DATA", &data);
    // A profile has its Documents: Windows' default Documents is `%USERPROFILE%\Documents`, and it is not there for a
    // throwaway home, so the chat had no default folder (`default_folder`) and the send's turn was refused (the Windows
    // runner; a Documents moved elsewhere, as to OneDrive, hid it).
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    stored::enable_for_this_test();
    let api = booted.api.clone();
    // Onboarding's Pilot and its DM, with the Pilot's words in it and none of the person's: a thread, no message sent.
    let mate = api.teammate_save(nova_data::sequence_core::teammates::Draft { name: "Pilot".into(), agent: "claude".into(), ..Default::default() }, None, None).expect("a pilot");
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
    api.store.lock().unwrap().add_message(dm, "agent", "text", "Hi, I am your Pilot.").unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        clis::set(cx, vec![installed()]);
    });
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    frame(cx);
    let composer_sel: &'static str = Box::leak(format!("composer-{}-box", cx.update(|_, cx| nova_scenes::chat::thread("new", cx).read(cx).model.key.clone())).into_boxed_str());
    let b = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s);
    // The row reads the home and the store as a page opens, not on every frame: open the New thread again.
    let reopen = |cx: &mut VisualTestContext| {
        go(&nova, Route::Dm(mate.id.clone().into()), cx);
        go(&nova, Route::NewThread, cx);
    };

    // An empty home: nothing found, nothing drawn.
    assert!(cx.update(|_, cx| nova_scenes::pages::settings::importable(cx)).is_empty(), "the throwaway home has no agent's files");
    assert!(b(cx, "import-offer").is_none(), "nothing found, no row");
    let plain = b(cx, composer_sel).expect("the composer");

    // A Claude Code on this computer: its own file in the home. The Pilot's DM is there, the person has sent nothing.
    std::fs::write(home.join(".claude.json"), "{\"mcpServers\":{}}").unwrap();
    frame(cx);
    assert!(b(cx, "import-offer").is_none(), "the files are read as a page opens, not on every frame");
    reopen(cx);
    assert!(api.list_threads().unwrap().is_empty() && api.thread_messages(dm, None, None).unwrap().len() == 1, "a DM with the Pilot's words only");
    let row = b(cx, "import-offer").expect("the row on the first New thread: a thread, but nothing the person sent");
    let (said, all) = (b(cx, "import-offer-line").expect("what was found"), b(cx, "import-offer-all").expect("Import everything"));
    assert_eq!(cx.update(|_, cx| nova_scenes::pages::settings::importable(cx)), ["Claude Code"]);
    assert!(b(cx, "notice-glyph-download").is_some() && b(cx, "notice-glyph-plug").is_none(), "the import row leads with the download glyph");
    let composer = b(cx, composer_sel).expect("the composer");
    let near = |a: Pixels, e: f32| (f32::from(a) - e).abs() <= 1.;
    // UX batch 3: the sidebar is 280 and the chat column centred in what is left. Contract change (Max, Nov 25):
    // the column is 720, it was 680. Contract change (Max, Nov 25 walk): 880.
    // Contract change (Max, Nov 27 walk, 03.png; was 402.5 to 1282.5, the composer's span): TRAY_INSET in from each end.
    // Contract change (walk-r2 lane L, Reason 01): New's box is Reason's START_W (668), centred where the 880 was.
    let (mid, half) = ((402.5 + 1282.5) / 2.0, nova_scenes::chat::START_W / 2.0);
    assert!(near(row.left(), mid - half + nova_scenes::chat::items::TRAY_INSET) && near(row.right(), mid + half - nova_scenes::chat::items::TRAY_INSET), "the notice's span at {WINDOW_W} wide: {row:?}");
    assert!(said.right() <= all.left() && all.right() <= row.right(), "found on the left, the button on the right: {said:?} {all:?} {row:?}");
    // Contract change: the notice is a shelf the chat box sits on, as the goal tray is.
    // Contract change (owner: "you can tell transparency problems initially"): the box is
    // translucent, so the shelf's foot under it showed through. The shelf ends on the box's top edge; nothing of it lies
    // under the box. It was covered by the tray's overlap.
    assert!(row.top() < composer.top() && near(row.bottom(), f32::from(composer.top())), "the shelf stands on the box, none of it under: {row:?} {composer:?}");
    assert_eq!((composer.size, composer.left(), composer.right()), (plain.size, plain.left(), plain.right()), "the composer keeps its size and edges");

    // 101n's notice on the same thread: the same frame, the same gap, the same composer. One notice at a time.
    cx.update(|_, cx| drop(clis::set(cx, vec![])));
    frame(cx);
    let n = b(cx, "composer-no-provider").expect("the no-provider notice");
    assert!(b(cx, "import-offer").is_none(), "one notice row at a time: connecting comes first");
    assert!(b(cx, "notice-glyph-plug").is_some() && b(cx, "notice-glyph-download").is_none(), "the no-provider notice leads with the plug glyph");
    let composer_n: Bounds<Pixels> = b(cx, composer_sel).expect("the composer");
    assert_eq!((row, composer), (n, composer_n), "the row has the notice's bounds and gap, the composer the same bounds");
    cx.update(|_, cx| drop(clis::set(cx, vec![installed()])));
    frame(cx);

    // The narrowest window: the row stays in the composer's column, its line and button inside it.
    cx.simulate_resize(size(px(WINDOW_MIN_W), px(WINDOW_H)));
    frame(cx);
    inside(cx, &["import-offer-line", "import-offer-all"], composer_sel);
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    frame(cx);

    // While the core runs: the import's line in place of the button (the state Import everything sets as it starts).
    cx.update(|_, cx| {
        let u = cx.global_mut::<state::Ui>();
        (u.import_run, u.import_line) = (state::ImportRun::Running, Some("Reading Codex: 2 of 4".into()));
    });
    frame(cx);
    assert!(b(cx, "import-offer").is_some() && b(cx, "import-offer-all").is_none(), "the row stays while it runs, without its button");
    let status = b(cx, "import-offer-status").expect("the import's line in the button's place");
    assert!(status.right() <= b(cx, "import-offer").unwrap().right() && said.right() <= status.left(), "on the right, after what was found");
    // Owner, walk Nov 29 16:22, shot 28 ("show progress while importing"): the working mark before the line.
    let busy = b(cx, "import-offer-busy").expect("the working mark while it runs");
    assert!(said.right() <= busy.left() && busy.right() <= status.left(), "between what was found and the line: {busy:?} {status:?}");
    cx.update(|_, cx| {
        let u = cx.global_mut::<state::Ui>();
        (u.import_run, u.import_line) = (state::ImportRun::Idle, None);
    });
    frame(cx);

    // A failure stays on screen in words, with Try again. Planted: the core's skills scan needs the working folder.
    assert_eq!(line(cx), None);
    #[cfg(unix)]
    {
        let gone = home.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        std::env::set_current_dir(&gone).unwrap();
        std::fs::remove_dir(&gone).unwrap();
        let all = b(cx, "import-offer-all").expect("Import everything");
        cx.simulate_click(all.center(), Modifiers::none());
        assert!(line(cx).is_some(), "the click ran the import");
        settle(cx, |cx| state::ui(cx).import_run == state::ImportRun::Failed);
        std::env::set_current_dir(&home).unwrap();
        frame(cx);
        assert_eq!(line(cx).as_deref(), Some("Could not import: The working directory is not available"));
        assert!(b(cx, "import-offer").is_some() && b(cx, "import-offer-status").is_some(), "the failure stays on the row");
        assert_eq!(stored::get_in(&data, state::IMPORT_DONE), None, "a failed import is not remembered as done");
        cx.simulate_resize(size(px(WINDOW_MIN_W), px(WINDOW_H)));
        frame(cx);
        inside(cx, &["import-offer-line", "import-offer-status", "import-offer-retry"], composer_sel);
        cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
        frame(cx);
        reopen(cx);
        assert!(b(cx, "import-offer-status").is_some(), "the failure is still there on the next New thread");
        let again = b(cx, "import-offer-retry").expect("Try again");
        cx.simulate_click(again.center(), Modifiers::none());
    }
    #[cfg(not(unix))]
    {
        // Windows will not remove a working folder: the failure is not planted there.
        let all = b(cx, "import-offer-all").expect("Import everything");
        cx.simulate_click(all.center(), Modifiers::none());
        assert!(line(cx).is_some(), "the click ran the import");
    }

    // It worked: the result in the button's place, remembered across launches; the row goes on the next New thread.
    settle(cx, |cx| state::ui(cx).import_run == state::ImportRun::Done);
    frame(cx);
    assert_eq!(line(cx).as_deref(), Some("Nothing new to import"));
    assert!(b(cx, "import-offer").is_some() && b(cx, "import-offer-all").is_none() && b(cx, "import-offer-retry").is_none(), "the result on the row, no button");
    assert!(b(cx, "import-offer-status").is_some(), "the result line");
    assert_eq!(stored::get_in(&data, state::IMPORT_DONE).as_deref(), Some("true"), "kept in the local UI settings file");
    reopen(cx);
    assert!(b(cx, "import-offer").is_none(), "gone after the import, on the next New thread");

    // The next launch reads the stored flag: no offer, though the person has sent nothing yet.
    let relaunch = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| drop(cx.remove_global::<state::Ui>()));
        reopen(cx);
    };
    relaunch(cx);
    assert!(b(cx, "import-offer").is_none(), "an import that worked is offered once");
    stored::set(state::IMPORT_DONE, "false");
    relaunch(cx);
    assert!(b(cx, "import-offer").is_some(), "without the flag the first New thread offers it again");

    // The person's first message, in the Pilot's DM (no chat thread made): the row goes.
    let composer = cx.update(|_, cx| nova_scenes::chat::thread(&format!("dm:{}", mate.id), cx).read(cx).composer.clone());
    composer.update(cx, |c, cx| {
        c.set_text("Morning, the signup draft is up", cx);
        c.send(cx);
    });
    for _ in 0..1000 {
        cx.run_until_parked();
        if api.store.lock().unwrap().asker_of(dm).is_ok_and(|a| a.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The send's turn, as the DM keeps it, when it never ran.
    let kept: Vec<String> = api.thread_messages(dm, None, None).unwrap().iter().map(|m| format!("{}/{}: {}", m.role, m.kind, m.body)).collect();
    let toasts: Vec<String> = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect());
    let ready = cx.update(|_, cx| clis::any_ready(cx));
    let left = cx.update(|_, cx| composer.read(cx).text(cx));
    let shown: Vec<String> = cx.update(|_, cx| nova_scenes::chat::thread(&format!("dm:{}", mate.id), cx).read(cx).model.items.iter().rev().take(4).map(|i| format!("{i:?}")).collect());
    assert!(api.store.lock().unwrap().asker_of(dm).is_ok_and(|a| a.is_some()), "the send ran a turn: {kept:?}, toasts {toasts:?}, a CLI ready {ready:?}, left in the box {left:?}, the chat shows {shown:?}");
    assert!(api.list_threads().unwrap().is_empty(), "a DM is not a chat thread: thread existence would miss it");
    reopen(cx);
    assert!(b(cx, "new-composer").is_some(), "a New thread again");
    assert!(b(cx, "import-offer").is_none(), "gone after the first send");

    // An import that fails later (Settings > Import's button sets the same state) still shows here: never silently gone.
    cx.update(|_, cx| {
        let u = cx.global_mut::<state::Ui>();
        (u.import_run, u.import_line) = (state::ImportRun::Failed, Some("Could not import: The working directory is not available".into()));
    });
    frame(cx);
    assert!(b(cx, "import-offer-status").is_some() && b(cx, "import-offer-retry").is_some(), "a failure shows after the first send too");

    // 836: past sessions on disk for Claude Code and Codex, Cursor's own file found. The row names what Import everything
    // brings (each agent's own file): no session count it would not bring yet, no agent that has sessions only, and the
    // New thread lists no session (Settings > Import counts them, off the UI thread). At the narrowest window the line,
    // the error and Try again stay inside the row (835).
    let projects = home.join(".claude").join("projects").join("-work-site");
    let rollouts = home.join(".codex").join("sessions").join("2026").join("11").join("10");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::create_dir_all(&rollouts).unwrap();
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    std::fs::write(home.join(".cursor").join("mcp.json"), "{\"mcpServers\":{}}").unwrap();
    for i in 0..214 {
        std::fs::write(projects.join(format!("00000000-0000-4000-8000-{i:012}.jsonl")), "").unwrap();
    }
    for i in 0..96 {
        std::fs::write(rollouts.join(format!("rollout-2026-11-10T09-00-00-{i:04}.jsonl")), "").unwrap();
    }
    reopen(cx);
    assert_eq!(cx.update(|_, cx| nova_scenes::pages::settings::importable(cx)), ["Claude Code", "Cursor"]);
    assert!(cx.update(|_, cx| state::ui(cx).sessions.is_none() && !state::ui(cx).counting), "the New thread counts no sessions");
    cx.simulate_resize(size(px(WINDOW_MIN_W), px(WINDOW_H)));
    frame(cx);
    inside(cx, &["import-offer-line", "import-offer-status", "import-offer-retry"], composer_sel);
    let (said, row) = (b(cx, "import-offer-line").unwrap(), b(cx, "import-offer").unwrap());
    assert!(f32::from(said.size.height) < 28., "\"Found Claude Code, Cursor\" is one line at 720 px: {said:?} {row:?}");
}

/// Max, Nov 27 walk (03.png, 04.png): on the first New thread, with the offer over the box, one press on the box takes
/// the typing, before and after a folder is picked, on the real back end (no staged moment).
#[gpui::test]
fn the_box_under_the_offer_takes_one_press(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    cx.executor().allow_parking();
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes("import-offer-press");
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::remove_var("CODEX_HOME");
    std::env::set_var("SEQUENCE_DATA", &data);
    stored::enable_for_this_test();
    std::fs::write(home.join(".claude.json"), "{\"mcpServers\":{}}").unwrap();
    let folder = home.join("site");
    std::fs::create_dir_all(&folder).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        clis::set(cx, vec![installed()]);
    });
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    cx.update(|w, _| w.activate_window());
    frame(cx);
    assert!(cx.debug_bounds("import-offer").is_some(), "the offer is over the box");
    let view = cx.update(|_, cx| nova_scenes::chat::thread("new", cx));
    let sel: &'static str = Box::leak(format!("composer-{}-box", cx.update(|_, cx| view.read(cx).model.key.clone())).into_boxed_str());
    let mut press_and_type = |cx: &mut VisualTestContext, words: &str| {
        let composer = cx.update(|_, cx| view.read(cx).composer.clone());
        composer.update(cx, |c, cx| c.set_text("", cx));
        cx.update(|w, cx| w.blur(cx));
        frame(cx);
        let at = cx.debug_bounds(sel).expect("the box").center();
        cx.simulate_click(at, Modifiers::none());
        frame(cx);
        cx.simulate_input(words);
        frame(cx);
        assert_eq!(cx.update(|_, cx| composer.read(cx).text(cx)), words, "one press, then the words land in the box");
    };
    press_and_type(cx, "hello");
    view.update(cx, |v, cx| v.set_new_folder("site".into(), folder.display().to_string(), cx));
    frame(cx);
    press_and_type(cx, "in the folder");
}
