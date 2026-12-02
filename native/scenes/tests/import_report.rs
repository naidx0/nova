//! 1039 ("Nothing new to import" showed with Claude Code and Codex chats on the Mac): Import everything, on a real
//! profile, says per agent what it looked at and what it found, 0 included. The import runs for real through the
//! Import page's own button against a throwaway home this test owns: fixture transcripts only. CLAUDE_CONFIG_DIR and
//! CODEX_HOME always name folders under that home (1068), so no case can reach the person's own agent folders.

use gpui::{px, size, Font, FontStyle, FontWeight, Modifiers, TestAppContext, TextRun, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_MIN_W, WINDOW_W};
use nova_scenes::pages::foundations::settings as stored;
use nova_scenes::pages::settings::state;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::path::{Path, PathBuf};

/// The cases share the process's HOME: one at a time.
static HOME: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// What these tests point at their own folders, put back as it was when each test ends (pass or panic), so a later test
/// in the same process never inherits a swept HOME (`cargo test --test-threads=1`).
const ENV: &[&str] = &["HOME", "USERPROFILE", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "SEQUENCE_DATA"];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sessions").join(name)
}

fn plant(home: &Path, rel: &str, from: &str) {
    let p = home.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::copy(fixture(from), p).unwrap();
}

fn junk(at: &Path, rel: &str) {
    let p = at.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, "{\"secret\":\"sk-live-SHOULD-NOT-SHOW\"}\n").unwrap();
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
}

fn open<'a>(cx: &'a mut TestAppContext, tag: &str, fill: impl Fn(&Path)) -> &'a mut VisualTestContext {
    open_with(cx, tag, &[], WINDOW_W, fill).0
}

/// `env`: agent folders moved by their variable (a folder under the fixture home, or an absolute path when it starts
/// with '/'). Unnamed ones point at their default folder under the fixture home, never the person's.
fn open_with<'a>(cx: &'a mut TestAppContext, tag: &str, env: &[(&str, &str)], w: f32, fill: impl Fn(&Path)) -> (&'a mut VisualTestContext, PathBuf) {
    cx.executor().allow_parking();
    nova_kit::motion::set_rest(true);
    let booted = nova_data::testing::boot_fakes(tag);
    let home = booted.paths.home.clone();
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("USERPROFILE", &home);
    std::env::set_var("CLAUDE_CONFIG_DIR", home.join(".claude"));
    std::env::set_var("CODEX_HOME", home.join(".codex"));
    for (k, v) in env {
        let p = if v.starts_with('/') { PathBuf::from(v) } else { home.join(v) };
        std::env::set_var(k, p);
    }
    std::env::set_var("SEQUENCE_DATA", &booted.paths.data);
    stored::enable_for_this_test();
    stored::set(state::IMPORT_DONE, "false");
    fill(&home);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("import".into()), Chrome::Mac));
    cx.simulate_resize(size(px(w), px(WINDOW_H)));
    frame(cx);
    (cx, home)
}

/// Clicks Import everything, waits for it to end; the result line and the per-agent lines.
fn import(cx: &mut VisualTestContext) -> (Option<String>, Vec<String>) {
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
    cx.update(|_, cx| {
        let u = state::ui(cx);
        (u.import_line.as_ref().map(|l| l.to_string()), u.import_report.iter().map(|r| r.1.clone()).collect())
    })
}

/// No line names the home folder, a path outside it in full, or anything a file held.
fn private(report: &[String], home: &Path) {
    let user = home.to_string_lossy().to_string();
    for l in report {
        assert!(!l.contains(&user), "absolute home path in {l:?}");
        assert!(!l.contains("sk-live"), "file content in {l:?}");
        assert!(!l.contains(" /"), "absolute path in {l:?}");
    }
}

fn shown(cx: &mut VisualTestContext) -> bool {
    ["claude", "codex", "cursor"].iter().all(|id| cx.debug_bounds(Box::leak(format!("import-report-{id}").into_boxed_str())).is_some())
}

#[gpui::test]
fn a_profile_with_sessions_and_tool_files_says_what_each_agent_held(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let cx = open(cx, "import-report-1039-some", |home| {
        plant(home, ".claude/projects/-Users-sam-app/0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl", "claude-session.jsonl");
        plant(home, ".claude/projects/-Users-sam-app/1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl", "claude-session.jsonl");
        plant(home, ".codex/sessions/2026/03/05/rollout-2026-03-05T09-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl", "codex-rollout.jsonl");
        std::fs::write(home.join(".claude.json"), "{}").unwrap();
    });
    let (line, report) = import(cx);
    assert_eq!(line.as_deref(), Some("Imported 3 sessions"));
    assert_eq!(
        report,
        vec![
            "Claude Code: found 2 sessions in ~/.claude/projects; ~/.claude.json found",
            "Codex: found 1 session in ~/.codex/sessions; ~/.codex/config.toml not found",
            "Cursor: ~/.cursor/mcp.json not found",
        ]
    );
    assert!(shown(cx), "each agent's line is on the page");
    // A second look finds the same files: nothing new, and the page says why.
    let (line, report) = import(cx);
    assert_eq!(line.as_deref(), Some("Nothing new to import"));
    assert_eq!(report[0], "Claude Code: found 2 sessions in ~/.claude/projects; ~/.claude.json found");
}

#[gpui::test]
fn an_empty_profile_says_it_found_0_sessions_where_it_looked(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let cx = open(cx, "import-report-1039-empty", |_| {});
    let (line, report) = import(cx);
    assert_eq!(line.as_deref(), Some("Nothing new to import"));
    assert_eq!(
        report,
        vec![
            "Claude Code: found 0 sessions in ~/.claude/projects; ~/.claude.json not found",
            "Codex: found 0 sessions in ~/.codex/sessions; ~/.codex/config.toml not found",
            "Cursor: ~/.cursor/mcp.json not found",
        ]
    );
    assert!(shown(cx), "the zero lines are on the page");
}

// Reviewer cases from PR 1066 (rev1066), adopted in 1068.

#[gpui::test]
fn claude_config_dir_moved_with_non_session_files(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, home) = open_with(cx, "import-report-1068-claude", &[("CLAUDE_CONFIG_DIR", "work/cc")], WINDOW_W, |home| {
        let cc = home.join("work/cc");
        plant(&cc, "projects/-Users-sam-app/0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl", "claude-session.jsonl");
        plant(&cc, "projects/-Users-sam-app/1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl", "claude-session.jsonl");
        // Not sessions: wrong names, a folder named like one, a session at the projects root.
        junk(&cc, "projects/-Users-sam-app/notes.txt");
        junk(&cc, "projects/-Users-sam-app/short.jsonl");
        junk(&cc, "projects/-Users-sam-app/2b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.json");
        std::fs::create_dir_all(cc.join("projects/-Users-sam-app/3b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl")).unwrap();
        junk(&cc, "projects/4b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl");
        // The default folder holds one that must not be counted while the variable is set.
        plant(home, ".claude/projects/-x/5b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl", "claude-session.jsonl");
    });
    let (line, report) = import(cx);
    assert_eq!(line.as_deref(), Some("Imported 2 sessions"), "{report:?}");
    assert_eq!(report[0], "Claude Code: found 2 sessions in ~/work/cc/projects; ~/.claude.json not found");
    private(&report, &home);
}

#[gpui::test]
fn codex_home_moved_with_non_session_files(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, home) = open_with(cx, "import-report-1068-codex", &[("CODEX_HOME", "cx")], WINDOW_W, |home| {
        let cx = home.join("cx");
        plant(&cx, "sessions/2026/03/05/rollout-2026-03-05T09-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl", "codex-rollout.jsonl");
        junk(&cx, "sessions/2026/03/05/rollout-2026-03-05T09-00-00-aa.json");
        junk(&cx, "sessions/2026/03/05/history.jsonl");
        junk(&cx, "sessions/notdated/03/05/rollout-2026-03-05T09-00-00-bb.jsonl");
        junk(&cx, "sessions/rollout-2026-03-05T09-00-00-cc.jsonl");
        junk(&cx, "config.toml");
        plant(home, ".codex/sessions/2026/03/06/rollout-2026-03-06T09-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl", "codex-rollout.jsonl");
    });
    let (line, report) = import(cx);
    assert_eq!(report[1], "Codex: found 1 session in ~/cx/sessions; ~/cx/config.toml found");
    assert!(line.as_deref().is_some_and(|l| l.contains("1 session")), "{line:?}");
    private(&report, &home);
}

/// A folder where the tools file belongs, or a file the person cannot open, is "not readable", never "found".
#[cfg(unix)]
#[gpui::test]
fn config_that_is_a_folder_or_unreadable_says_not_readable(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let (cx, home) = open_with(cx, "import-report-1068-cfg", &[], WINDOW_W, |home| {
        std::fs::create_dir_all(home.join(".claude.json")).unwrap();
        junk(home, ".cursor/mcp.json");
        std::fs::set_permissions(home.join(".cursor/mcp.json"), std::fs::Permissions::from_mode(0o000)).unwrap();
    });
    let (_, report) = import(cx);
    let _ = std::fs::set_permissions(home.join(".cursor/mcp.json"), std::fs::Permissions::from_mode(0o644));
    assert_eq!(report.len(), 3, "one line per agent even when a file cannot be read");
    assert_eq!(report[0], "Claude Code: found 0 sessions in ~/.claude/projects; ~/.claude.json not readable");
    assert_eq!(report[2], "Cursor: ~/.cursor/mcp.json not readable");
    private(&report, &home);
}

#[gpui::test]
fn moved_folder_outside_home_shows_only_its_last_two_parts(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let out = std::env::temp_dir().join("import-report-1068-outside").join("cc");
    std::fs::create_dir_all(out.join("projects")).unwrap();
    let o: &'static str = Box::leak(out.to_string_lossy().to_string().into_boxed_str());
    let (cx, home) = open_with(cx, "import-report-1068-out", &[("CLAUDE_CONFIG_DIR", o)], WINDOW_W, |_| {});
    let (_, report) = import(cx);
    assert_eq!(report[0], "Claude Code: found 0 sessions in \u{2026}/cc/projects; ~/.claude.json not found");
    private(&report, &home);
}

/// Every report line stays inside its row at the least window, with a long moved folder and a 4-digit count: it is
/// cut to an ellipsis, never drawn past the row's inset.
#[gpui::test]
fn report_lines_clip_inside_their_row_at_720(cx: &mut TestAppContext) {
    let _one = HOME.lock().unwrap_or_else(|e| e.into_inner());
    let _env = nova_data::testing::EnvGuard::new(ENV);
    let deep = "Library/Application Support/Claude Work Profile/config";
    let (cx, _home) = open_with(cx, "import-report-1068-fit", &[("CLAUDE_CONFIG_DIR", deep)], WINDOW_W, |home| {
        let p = home.join(deep).join("projects/-Users-sam-some-long-project");
        std::fs::create_dir_all(&p).unwrap();
        for i in 0..1234 {
            std::fs::write(p.join(format!("00000000-0000-4000-8000-{i:012}.jsonl")), "").unwrap();
        }
    });
    let (_, report) = import(cx);
    assert_eq!(report.len(), 3, "one line per agent: {report:?}");
    // The person narrows the window to its least width with the result on screen.
    cx.simulate_resize(size(px(WINDOW_MIN_W), px(WINDOW_H)));
    frame(cx);
    // Good Company: settings rows are plain, so a line may run to the row's own edge (the inset was 16).
    let pad = 0.0 * nova_kit::units::zoom();
    for (i, id) in ["claude", "codex", "cursor"].iter().enumerate() {
        let row = cx.debug_bounds(Box::leak(format!("import-report-{id}").into_boxed_str())).unwrap_or_else(|| panic!("{id}'s row at 720: {report:?}"));
        let clip = cx.debug_bounds(Box::leak(format!("import-report-{id}-clip").into_boxed_str())).expect("the line is clipped to its row");
        let room = f32::from(row.right()) - pad;
        assert!(f32::from(clip.right()) <= room + 0.5, "{id}: line ends at {:?}, past the row's inset {room}", clip.right());
        if i == 0 {
            let text = report[0].clone();
            let w = cx.update(|window, _| {
                let font = Font { family: nova_kit::typeface::UI.into(), features: nova_kit::typeface::ui_features(), fallbacks: None, weight: FontWeight::NORMAL, style: FontStyle::Normal };
                let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
                let size = nova_kit::units::u(nova_kit::typeface::scaled(12.0));
                f32::from(window.text_system().shape_line(text.clone().into(), size, &[run], None).width)
            });
            assert!(w > f32::from(clip.size.width), "the long line is wider than its row, so this case proves the cut: {w} vs {:?}", clip.size.width);
        }
    }
}
