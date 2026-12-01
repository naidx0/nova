//! 852: Import everything says which skills it could not read, and an import that left any out is not remembered as
//! done, so it stays offered. The import runs for real against a throwaway home this test owns (the boot's own): HOME
//! points there, since the core's import reads the process's home, never the person's own. The unreadable skill is one
//! the core refuses: a file in it has a second name (a hard link), which the hardened open never copies (#907).

use gpui::{px, size, Modifiers, TestAppContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::pages::foundations::settings as stored;
use nova_scenes::pages::settings::{clis, real::import_result, state};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The two cases share the process's HOME: one at a time.
static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// What these tests point at their own folders, put back as it was when each test ends (pass or panic), so a later test
/// in the same process never inherits a swept HOME (`cargo test --test-threads=1`).
const ENV: &[&str] = &["HOME", "USERPROFILE", "CODEX_HOME", "SEQUENCE_DATA"];

struct Ran {
    line: Option<String>,
    run: state::ImportRun,
    done: Option<String>,
    retry: bool,
    home: std::path::PathBuf,
}

/// Boots on a throwaway home holding `skills` (name, readable) in `.agents/skills`, clicks the New thread's Import
/// everything and waits for the import to end.
fn import(cx: &mut TestAppContext, tag: &str, skills: &[(&str, bool)]) -> Ran {
    cx.executor().allow_parking();
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes(tag);
    let (home, data) = (booted.paths.home.clone(), booted.paths.data.clone());
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::remove_var("CODEX_HOME");
    std::env::set_var("SEQUENCE_DATA", &data);
    stored::enable_for_this_test();
    // The stored settings are cached for the process: the other case's flag never decides this one.
    stored::set(state::IMPORT_DONE, "false");
    // A Claude Code on this computer, so the row offers the import; no tools in it.
    std::fs::write(home.join(".claude.json"), "{\"mcpServers\":{}}").unwrap();
    std::fs::write(home.join("elsewhere.md"), "kept outside the skill").unwrap();
    for (name, readable) in skills {
        let dir = home.join(".agents").join("skills").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\ndescription: A planted skill\n---\nBody\n")).unwrap();
        if !readable {
            std::fs::hard_link(home.join("elsewhere.md"), dir.join("notes.md")).unwrap();
        }
    }
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
        clis::set(cx, vec![clis::Cli { kind: "claude".into(), name: "Claude Code".into(), path: Some("/x/claude".into()), version: None, sign_in: clis::SignIn::SignedIn, account: None, env: vec![], cwd: None, install: None }]);
    });
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.simulate_resize(size(px(WINDOW_W), px(WINDOW_H)));
    let frame = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        });
    };
    frame(cx);
    let all = cx.debug_bounds("import-offer-all").expect("Import everything on the first New thread");
    cx.simulate_click(all.center(), Modifiers::none());
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|_, cx| !matches!(state::ui(cx).import_run, state::ImportRun::Running | state::ImportRun::Idle)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frame(cx);
    Ran {
        line: cx.update(|_, cx| state::ui(cx).import_line.as_ref().map(|l| l.to_string())),
        run: cx.update(|_, cx| state::ui(cx).import_run),
        done: stored::get_in(&data, state::IMPORT_DONE),
        retry: cx.debug_bounds("import-offer-retry").is_some(),
        home,
    }
}

#[gpui::test]
fn a_skill_that_could_not_be_read_is_named_and_the_import_stays_offered(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let ran = import(cx, "import-failures-852-some", &[("alpha", true), ("broken", false), ("gamma", true)]);
    let got = |name: &str| ran.home.join(".claude").join("skills").join(name).join("SKILL.md").is_file();
    assert!(got("alpha") && got("gamma"), "the readable skills came in");
    assert!(!got("broken"), "the unreadable one did not");
    assert_eq!(ran.line.as_deref(), Some("Imported 2 skills; 1 could not be read: broken"));
    assert_ne!(ran.done.as_deref(), Some("true"), "an import that left a skill out is not remembered as done");
    assert_eq!(ran.run, state::ImportRun::Failed);
    assert!(ran.retry, "Try again stays on the row");
}

#[gpui::test]
fn when_every_skill_fails_the_row_says_so_and_the_import_stays_offered(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let ran = import(cx, "import-failures-852-all", &[("broken", false), ("torn", false)]);
    assert!(!ran.home.join(".claude").join("skills").join("broken").exists() && !ran.home.join(".claude").join("skills").join("torn").exists());
    assert_ne!(ran.line.as_deref(), Some("Nothing new to import"));
    assert_eq!(ran.line.as_deref(), Some("2 skills could not be read: broken, torn"));
    assert_ne!(ran.done.as_deref(), Some("true"), "nothing came in: not remembered as done");
    assert_eq!(ran.run, state::ImportRun::Failed);
    assert!(ran.retry, "Try again stays on the row");
}

/// The words: what came in first, then how many skills did not and at most three of them by name.
#[test]
fn the_result_line_counts_and_names_what_could_not_be_read() {
    let names = |n: usize| (1..=n).map(|i| format!("s{i}")).collect::<Vec<_>>();
    assert_eq!(import_result(2, 3, &[]), "Imported 2 tools and 3 skills");
    assert_eq!(import_result(0, 0, &[]), "Nothing new to import");
    assert_eq!(import_result(0, 3, &names(2)), "Imported 3 skills; 2 could not be read: s1, s2");
    assert_eq!(import_result(1, 0, &names(1)), "Imported 1 tool; 1 skill could not be read: s1");
    assert_eq!(import_result(0, 0, &names(1)), "1 skill could not be read: s1");
    assert_eq!(import_result(0, 1, &names(3)), "Imported 1 skill; 3 could not be read: s1, s2, s3");
    assert_eq!(import_result(0, 0, &names(5)), "5 skills could not be read: s1, s2, s3 and 2 more");
}

/// 836: the same line with the past sessions. What came in is one list; what could not be read is counted, the skills
/// by name too. With no session in or out it is the skills' own line.
#[test]
fn the_result_line_counts_the_sessions_that_came_in_and_those_that_could_not_be_read() {
    use nova_scenes::pages::settings::real::import_said;
    let names = |n: usize| (1..=n).map(|i| format!("s{i}")).collect::<Vec<_>>();
    assert_eq!(import_said(2, 3, &[], 214, 0), "Imported 2 tools, 3 skills and 214 sessions");
    assert_eq!(import_said(0, 0, &[], 1, 0), "Imported 1 session");
    assert_eq!(import_said(1, 0, &[], 2, 0), "Imported 1 tool and 2 sessions");
    assert_eq!(import_said(0, 3, &[], 2, 12), "Imported 3 skills and 2 sessions; 12 sessions could not be read");
    assert_eq!(import_said(0, 0, &[], 0, 1), "1 session could not be read");
    assert_eq!(import_said(0, 2, &names(1), 5, 12), "Imported 2 skills and 5 sessions; 1 skill and 12 sessions could not be read: s1");
    assert_eq!(import_said(0, 0, &names(5), 0, 2), "5 skills and 2 sessions could not be read: s1, s2, s3 and 2 more");
    assert_eq!(import_said(0, 1, &names(2), 4, 0), "Imported 1 skill and 4 sessions; 2 skills could not be read: s1, s2");
    for (t, k, f) in [(2, 3, 0), (0, 0, 0), (0, 3, 2), (1, 0, 1), (0, 0, 5)] {
        assert_eq!(import_said(t, k, &names(f), 0, 0), import_result(t, k, &names(f)), "no session in or out: the skills' own line");
    }
}
