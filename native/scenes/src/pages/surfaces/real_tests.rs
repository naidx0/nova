//! The pane on a store thread (nova-data `Real`), on a throwaway store and a temp git repository: its folder, its
//! changes from git or the back end's worktree diff, live on the thread's events, its preview, its terminal.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{div, Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_data::serde_json::json;
use nova_shell::Route;

use super::data::{DiskWorkspace, Workspace, IGNORED};
use super::parse::LineKind;
use super::real::{folder_changes, Page};
use super::{real_route, Open, PaneState};

fn git(dir: &Path, args: &[&str]) {
    let mut c = std::process::Command::new("git");
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        c.env_remove(k);
    }
    c.arg("-C").arg(dir).args(["-c", "user.name=Tester", "-c", "user.email=tester@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
    assert!(c.args(args).status().unwrap().success(), "git {args:?}");
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A committed project with build output git ignores, then the thread's work: an edit and a new file.
fn repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("surfaces-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(&dir, ".gitignore", "node_modules/\ntarget/\n");
    write(&dir, "src/main.rs", "fn main() {\n    println!(\"one\");\n}\n");
    write(&dir, "README.md", "# Site\n");
    write(&dir, "node_modules/left-pad/index.js", "module.exports = 1\n");
    write(&dir, "target/debug/out.txt", "built\n");
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    write(&dir, "src/main.rs", "fn main() {\n    println!(\"two\");\n}\n");
    write(&dir, "src/new.ts", "export const a = 1\n");
    dir
}

#[test]
fn a_folder_lists_without_build_output_and_its_changes_come_from_git() {
    let dir = repo("git");
    let ws = DiskWorkspace::folder(&dir);
    let root: Vec<String> = ws.list("").iter().map(|e| e.path.to_string()).collect();
    assert_eq!(root, ["src", ".gitignore", "README.md"], "folders first; .git, node_modules and target left out");
    assert!(IGNORED.iter().all(|i| !root.iter().any(|r| r == i)));
    assert!(ws.read("../outside").is_err());

    let all = folder_changes(&dir).unwrap();
    let paths: Vec<&str> = all.iter().map(|c| c.path.as_ref()).collect();
    assert_eq!(paths, ["src/main.rs", "src/new.ts"], "the edit and the new file, by path");
    let edit = &all[0];
    assert_eq!((edit.added, edit.removed), (1, 1));
    let h = &edit.hunks[0];
    assert!(h.header.starts_with("@@ -1,3 +1,3 @@"), "{}", h.header);
    let del = h.lines.iter().position(|l| l.kind == LineKind::Del).unwrap();
    assert_eq!((h.nums[del], h.lines[del].text.as_ref()), (2, "    println!(\"one\");"));
    assert_eq!((h.nums[del + 1], h.lines[del + 1].kind), (2, LineKind::Add), "old and new numbers as git counts them");
    assert_eq!((all[1].added, all[1].hunks[0].lines[0].text.as_ref()), (1, "export const a = 1"));

    // A thread working in a sub-folder sees paths from there.
    write(&dir, "src/lib/util.rs", "pub fn f() {}\n");
    let sub = folder_changes(&dir.join("src")).unwrap();
    assert!(sub.iter().any(|c| c.path.as_ref() == "main.rs") && sub.iter().any(|c| c.path.as_ref() == "lib/util.rs"));

    let plain = std::env::temp_dir().join(format!("surfaces-plain-{}", std::process::id()));
    std::fs::create_dir_all(&plain).unwrap();
    assert!(folder_changes(&plain).unwrap().is_empty(), "a folder outside git has nothing to compare");
}

/// An ACP agent (the fake, as Devin does) edits a file and says so with a `diff` in its tool call. The run's edit step
/// and the Changes tab agree: the same file, the same counts and the same changed lines.
#[test]
fn an_acp_agents_edit_is_its_step_and_shows_in_changes() {
    use seq_providers::Session;
    let dir = repo("acp");
    write(&dir, "src/main.rs", "fn main() {\n    println!(\"one\");\n}\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "work"]);
    assert!(folder_changes(&dir).unwrap().is_empty(), "control: nothing changed before the agent runs");

    let home = std::env::temp_dir().join(format!("surfaces-acp-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins").join(if cfg!(windows) { "fake-acp.cmd" } else { "fake-acp" });
    let env = vec![("HOME".to_string(), home.to_string_lossy().into_owned()), ("FAKE_ACP_FIDELITY".into(), "1".into()), ("FAKE_ACP_EDIT".into(), "src/main.rs".into())];
    let account = seq_providers::AccountEnv { account_id: "acc_gemini".into(), provider: "gemini".into(), config_dir: home.clone(), env: env.into() };
    let mut spec = seq_providers::SessionSpec::new(bin, account);
    spec.cwd = dir.clone();
    let evs = seq_shell::rt::block_on(async move {
        let mut s = seq_providers::acp::AcpSession::start(spec).await.unwrap();
        s.prompt("fix the greeting").await.unwrap();
        let mut seen = vec![];
        loop {
            let ev = s.events().recv().await.expect("event stream closed");
            let done = matches!(ev, nova_data::sequence_core::AgentEvent::Done { .. });
            seen.push(ev);
            if done {
                break;
            }
        }
        s.close().await;
        seen
    });
    let edit = evs.iter().find_map(|e| match e {
        nova_data::sequence_core::AgentEvent::Step { kind: nova_data::sequence_core::StepKind::Edit, target, added, removed, patch, .. } => Some((target.clone(), *added, *removed, patch.clone())),
        _ => None,
    });
    let (target, added, removed, patch) = edit.unwrap_or_else(|| panic!("the agent's edit is a step: {evs:?}"));
    assert!(target.replace('\\', "/").ends_with("src/main.rs"), "{target}");

    let all = folder_changes(&dir).unwrap();
    let paths: Vec<&str> = all.iter().map(|c| c.path.as_ref()).collect();
    assert_eq!(paths, ["src/main.rs"], "Changes shows the file the agent edited");
    let c = &all[0];
    assert_eq!((Some(c.added as u32), Some(c.removed as u32)), (added, removed), "the step's counts are git's");
    let shown: Vec<String> = c.hunks.iter().flat_map(|h| h.lines.iter()).filter_map(|l| match l.kind {
        LineKind::Add => Some(format!("+{}", l.text)),
        LineKind::Del => Some(format!("-{}", l.text)),
        _ => None,
    }).collect();
    let said: Vec<String> = patch.unwrap_or_default().lines().filter(|l| l.starts_with(['+', '-'])).map(String::from).collect();
    assert_eq!(shown, said, "the step's patch is the diff Changes draws");
    assert_eq!(said, ["-    println!(\"one\");", "+    println!(\"two\");"]);
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Draws the page of `route` and keeps its pane state.
struct Host {
    route: Route,
    pane: Option<Entity<PaneState>>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = super::page(&self.route, window, cx).expect("a pane page");
        self.pane = Some(super::state(&self.route, window, cx));
        div().size_full().child(page.body)
    }
}

fn boot(cx: &mut TestAppContext, tag: &str) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    // Reads run on seq-shell's runtime threads.
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp(tag), cx));
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn open(cx: &mut TestAppContext, route: Route) -> (Entity<Host>, &mut VisualTestContext) {
    let (host, cx) = cx.add_window_view(move |_, _| Host { route, pane: None });
    cx.run_until_parked();
    (host, cx)
}

fn pane(cx: &mut VisualTestContext, host: &Entity<Host>) -> Entity<PaneState> {
    host.read_with(cx, |h, _| h.pane.clone().unwrap())
}

/// Runs the foreground until `done` holds of the pane, at most 30 s.
fn wait(cx: &mut VisualTestContext, host: &Entity<Host>, what: &str, done: impl Fn(&PaneState) -> bool) {
    wait_for(cx, host, what, 30, done)
}

fn wait_for(cx: &mut VisualTestContext, host: &Entity<Host>, what: &str, secs: u64, done: impl Fn(&PaneState) -> bool) {
    for _ in 0..secs * 10 {
        // Test timers run on the executor's clock (the event debounce), reads on real threads.
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        let p = pane(cx, host);
        if p.read_with(cx, |p, _| done(p)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("{what}: not seen in {secs} s");
}

fn changed_paths(p: &PaneState) -> Vec<String> {
    match p.real.as_ref().and_then(|r| r.changes.clone()) {
        Some(Ok(all)) => all.iter().map(|c| c.path.to_string()).collect(),
        _ => Vec::new(),
    }
}

#[gpui::test]
fn a_store_thread_shows_its_folder_and_changes_live_on_its_events(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-pane");
    let dir = repo("pane");
    let id = api.create_thread("Fix the form".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_artifact(id, "landing", "Landing", "", "html", "html", "<h1>Hi</h1>").unwrap();
    }
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the first read", |p| p.real.as_ref().is_some_and(|r| r.changes.is_some()));
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        assert!(!p.sample, "no sample content on the person's data");
        assert!(p.file.is_empty() && p.editors.is_empty() && p.dirty.is_empty());
        let r = p.real.as_ref().unwrap();
        assert_eq!((r.title.as_ref(), r.folder.as_deref(), r.worktree), ("Fix the form", Some(dir.as_path()), false));
        assert_eq!(r.channel.as_ref(), dir.file_name().unwrap().to_str().unwrap(), "the project names the breadcrumb");
        assert_eq!(changed_paths(p), ["src/main.rs", "src/new.ts"]);
        assert_eq!(r.page, Some(Page::Html("Landing".into(), "<h1>Hi</h1>".into())), "the thread's page previews");
        #[cfg(feature = "terminal")]
        assert!(p.live.is_none(), "no shell until the Terminal tab opens");
    });
    // Another thread's run says nothing about this one.
    write(&dir, "README.md", "# Site, renamed\n");
    api.events.emit("thread://event", json!({ "thread_id": id + 1, "event": { "type": "step" } }));
    for _ in 0..15 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(100));
    }
    st.read_with(cx, |p, _| assert_eq!(changed_paths(p), ["src/main.rs", "src/new.ts"], "nothing re-read"));
    // This thread's run reads its changes again.
    api.events.emit("thread://event", json!({ "thread_id": id, "event": { "type": "step" } }));
    wait(cx, &host, "the edit after the run event", |p| changed_paths(p).len() == 3);
    st.read_with(cx, |p, _| assert_eq!(changed_paths(p), ["README.md", "src/main.rs", "src/new.ts"]));
    // A turn that announced its local app opens it in the preview.
    api.events.emit("thread://settlement", json!({ "thread_id": id, "app_url": "http://localhost:5173/" }));
    wait(cx, &host, "the announced app", |p| p.real.as_ref().unwrap().page == Some(Page::App("http://localhost:5173/".into())));

    // A file opens in the code view, read for drawing a screen at a time.
    st.update(cx, |p, _| p.open_file("src/main.rs".into()));
    cx.run_until_parked();
    let doc = super::source::load(&dir.join("src/main.rs"), "src/main.rs").unwrap();
    assert_eq!(doc.lines[1], "    println!(\"two\");");
}

/// `artifact {open: true}` (`thread://open`): the pane opens on what the Pilot published, a page in Preview (over an
/// app a turn announced) and anything else in the Files tab's outputs. Another thread's open leaves it alone.
#[gpui::test]
fn a_pilot_can_open_what_it_published_in_the_pane(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-open");
    let id = api.create_thread("Tiers".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().set_kv(&nova_data::seq_shell::live::app_url_key(id), "http://localhost:4391/").unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    let st = pane(cx, &host);
    api.store.lock().unwrap().add_artifact(id, "tiers", "Tiers", "", "html", "html", "<h1>Tiers</h1>").unwrap();
    api.events.emit("thread://open", json!({ "thread_id": id + 1, "surface": "preview" }));
    cx.run_until_parked();
    st.read_with(cx, |p, _| assert_eq!(p.tab, super::Tab::Changes, "another thread's open is not this pane's"));
    api.events.emit("thread://open", json!({ "thread_id": id, "surface": "preview", "key": "tiers", "version": 1 }));
    wait(cx, &host, "the published page in Preview", |p| {
        p.open && p.tab == super::Tab::Preview && p.real.as_ref().unwrap().page == Some(Page::Html("Tiers".into(), "<h1>Tiers</h1>".into()))
    });
    api.events.emit("thread://open", json!({ "thread_id": id, "surface": "outputs" }));
    wait(cx, &host, "the outputs list", |p| p.tab == super::Tab::Files && p.outputs_list);
}

const PNG_4X2: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAEklEQVR4nGP4z8DwHxkzoAsAAA8hD/EEN8afAAAAAElFTkSuQmCC";

/// A `browser` widget event is a frame: address, title, step and its screenshot decoded; any other event is not.
#[test]
fn a_browser_step_is_a_frame_with_its_screenshot() {
    use super::real::{browser_frame, unbase64};
    assert_eq!(unbase64("aGk=").unwrap(), b"hi");
    assert_eq!(unbase64("aGk").unwrap(), b"hi", "padding is optional");
    assert!(unbase64("a!b").is_none());
    let ev = json!({"type": "widget", "kind": "browser", "data": {"action": "click", "url": "https://example.com/a", "title": "A", "src": format!("data:image/png;base64,{PNG_4X2}")}});
    let f = browser_frame(&ev).expect("a frame");
    assert_eq!((f.url.as_str(), f.title.as_str(), f.action.as_str()), ("https://example.com/a", "A", "click"));
    let img = f.image.expect("the screenshot decodes");
    assert_eq!((img.size(0).width.0, img.size(0).height.0), (4, 2));
    let read = json!({"type": "widget", "kind": "browser", "data": {"action": "read", "url": "https://example.com/", "title": "Home"}});
    assert!(browser_frame(&read).unwrap().image.is_none(), "a read step has no screenshot");
    assert!(browser_frame(&json!({"type": "widget", "kind": "checklist", "data": {}})).is_none());
    assert!(browser_frame(&json!({"type": "step"})).is_none());
}

/// The Browser tab shows where the Pilot's browser is: nothing before it browses, its last step's page after.
#[gpui::test]
fn the_browser_tab_shows_the_pilots_last_page(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-browser");
    let id = api.create_thread("Check the site".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Browser));
    assert!(cx.debug_bounds("browser-frame").is_none(), "no frame before the Pilot browses");
    let step = json!({"type": "widget", "kind": "browser", "data": {"action": "screenshot", "url": "https://example.com/", "title": "Example", "src": format!("data:image/png;base64,{PNG_4X2}")}});
    api.events.emit("thread://event", json!({ "thread_id": id, "event": step }));
    wait(cx, &host, "the Pilot's frame", |p| p.real.as_ref().unwrap().browser.as_ref().is_some_and(|f| f.url == "https://example.com/"));
    wait(cx, &host, "the Pilot's decoded screenshot", |p| p.real.as_ref().unwrap().browser.as_ref().is_some_and(|f| f.image.is_some()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("browser-frame").is_some(), "the screenshot is drawn");
    assert!(cx.debug_bounds("browser-open-outside").is_some(), "the person can open the page in their browser");
}

/// Each run's browser is a tab of the panel (seq-shell keeps one page per run): a run's first step opens a tab marked
/// with the agent that opened it, its next step lands in that tab, another run opens another, and a run's `close`
/// closes its tab. The person's own open tab stays open.
#[gpui::test]
fn each_runs_browser_is_a_tab_marked_with_its_agent(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-browser-tabs");
    let id = api.create_thread("Check the site".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Browser));
    let step = |run: &str, action: &str, url: &str| {
        let ev = json!({"type": "widget", "kind": "browser", "data": {"action": action, "url": url, "title": "", "run": run}});
        api.events.emit("thread://event", json!({ "thread_id": id, "event": ev }));
    };
    let tabs = |p: &PaneState| p.browser_tabs.list.iter().map(|t| (t.run.as_deref().unwrap_or("").to_string(), t.url.to_string())).collect::<Vec<_>>();
    step("t1-claude-1", "open", "https://a.example/");
    wait(cx, &host, "the run's tab", |p| tabs(p).len() == 1);
    let p = pane(cx, &host);
    let by = p.read_with(cx, |p, _| p.browser_tabs.list[0].by);
    assert_eq!(by, Some(crate::real::agent_mark("claude")), "the tab carries the agent that opened it");
    cx.run_until_parked();
    assert!(cx.debug_bounds("browser-tab-0-mark").is_some(), "its mark is drawn on the tab");
    step("t1-claude-1", "click", "https://a.example/next");
    wait(cx, &host, "the run's next step in its tab", |p| tabs(p) == [("t1-claude-1".to_string(), "https://a.example/next".to_string())]);
    step("t1-claude-2", "open", "https://b.example/");
    wait(cx, &host, "another run's own tab", |p| tabs(p).len() == 2 && p.browser_tabs.active == 1);
    step("t1-claude-1", "close", "");
    wait(cx, &host, "the first run's close", |p| tabs(p) == [("t1-claude-2".to_string(), "https://b.example/".to_string())]);
}

/// A Pilot that browses while the Browser panel is not drawn lets each replaced screenshot go at once;
/// nothing holds the old pictures until the panel draws again.
#[gpui::test]
fn replaced_browser_shots_are_let_go_with_the_panel_hidden(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-browser-hidden");
    let id = api.create_thread("Check the site".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    let mut seen: Vec<std::sync::Weak<gpui::RenderImage>> = Vec::new();
    for n in 0..5 {
        let url = format!("https://example.com/{n}");
        let step = json!({"type": "widget", "kind": "browser", "data": {"action": "screenshot", "url": url, "title": "", "run": "t1-claude-1", "src": format!("data:image/png;base64,{PNG_4X2}")}});
        api.events.emit("thread://event", json!({ "thread_id": id, "event": step }));
        let fresh = |p: &PaneState| {
            let f = p.browser_tabs.list.first().and_then(|t| t.frame.as_ref());
            f.filter(|f| f.url == url).and_then(|f| f.image.as_ref()).is_some_and(|i| seen.iter().all(|w| w.as_ptr() != std::sync::Arc::as_ptr(i)))
        };
        wait(cx, &host, "the step's decoded screenshot", fresh);
        let img = pane(cx, &host).read_with(cx, |p, _| p.browser_tabs.list[0].frame.as_ref().and_then(|f| f.image.clone()).unwrap());
        seen.push(std::sync::Arc::downgrade(&img));
    }
    cx.run_until_parked();
    assert!(cx.debug_bounds("browser-frame").is_none(), "control: the Browser panel is not drawn");
    let held = seen[..seen.len() - 1].iter().filter(|w| w.upgrade().is_some()).count();
    assert_eq!(held, 0, "{held} replaced screenshots still held with the panel hidden");
}

/// A Pilot's next browser step replaces the drawn screenshot: the app itself drops the old one from the GPU atlas.
#[gpui::test]
fn a_replaced_browser_shot_leaves_the_atlas(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-browser-atlas");
    let id = api.create_thread("Check the site".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Browser));
    let step = |url: &str| {
        let ev = json!({"type": "widget", "kind": "browser", "data": {"action": "screenshot", "url": url, "title": "", "run": "t1-claude-1", "src": format!("data:image/png;base64,{PNG_4X2}")}});
        api.events.emit("thread://event", json!({ "thread_id": id, "event": ev }));
    };
    let shot = |p: &PaneState, url: &str| p.browser_tabs.list.first().and_then(|t| t.frame.as_ref()).filter(|f| f.url == url).and_then(|f| f.image.clone());
    step("https://example.com/1");
    wait(cx, &host, "the first decoded screenshot", |p| shot(p, "https://example.com/1").is_some());
    cx.run_until_parked();
    let first = pane(cx, &host).read_with(cx, |p, _| shot(p, "https://example.com/1")).unwrap();
    assert!(cx.update(|window, _| window.has_image_atlas_entry(&first)), "control: the drawn screenshot is in the atlas");
    step("https://example.com/2");
    wait(cx, &host, "the next decoded screenshot", |p| shot(p, "https://example.com/2").is_some_and(|i| !std::sync::Arc::ptr_eq(&i, &first)));
    cx.run_until_parked();
    assert!(!cx.update(|window, _| window.has_image_atlas_entry(&first)), "the replaced screenshot stayed in the GPU atlas");
}

/// A Page with every block kind core accepts.
fn every_block_page() -> nova_data::serde_json::Value {
    json!({"title": "Launch report", "type": "Report", "updated": "Nov 20", "blocks": [
        {"kind": "heading", "data": {"text": "Where we are", "level": 2}},
        {"kind": "text", "data": {"text": "The **signup** page ships `Friday`.\n\n- one\n- two"}},
        {"kind": "controls", "data": {"label": "Range", "options": ["Week", "Month"]}},
        {"kind": "stats", "data": {"items": [{"k": "Signups", "v": "1,204", "d": "+12%", "bars": [1, 3, 2, 5]}]}},
        {"kind": "table", "data": {"cols": ["Plan", "Users"], "rows": [["Team", "12"], ["Free", "40"]]}},
        {"kind": "explorer", "data": {"name": "db", "tables": [{"name": "users", "rows": 2, "cols": [["id", "int"]], "sample": [["1"], ["2"]]}]}},
        {"kind": "chart", "data": {"title": "Weekly", "labels": ["W1", "W2"], "series": [{"name": "Signups", "color": "#2f6bff", "values": [3, 5]}]}},
        {"kind": "checklist", "data": {"title": "Launch", "items": [{"label": "Copy", "state": "done"}, {"label": "Deploy", "state": "todo"}]}},
        {"kind": "links", "data": {"items": [{"label": "Staging", "href": "https://example.com/"}]}},
        {"kind": "sources", "data": {"items": [{"n": 1, "label": "Analytics export"}]}},
        {"kind": "compare", "data": {"items": [{"label": "North", "value": 12}, {"label": "South", "value": 8, "shown": "8 h"}]}},
        {"kind": "rows", "data": {"cols": ["Plan", "Price"], "rows": [["Studio", "$84"]]}},
        {"kind": "chart", "data": {"type": "line", "labels": ["W1", "W2", "W3"], "series": [{"name": "Visits", "values": [2, 6, 4]}]}},
        {"kind": "image", "data": {"path": "assets/hero.png", "caption": "The hero"}},
        {"kind": "video", "data": {"path": "assets/demo.mp4", "caption": "The walkthrough"}},
        {"kind": "pdf", "data": {"path": "docs/spec.pdf"}},
        {"kind": "file", "data": {"path": "data/export.csv"}},
        {"kind": "web", "data": {"url": "http://localhost:4391/", "title": "The app"}},
        {"kind": "code", "data": {"language": "rust", "text": "fn main() {}"}},
        {"kind": "quote", "data": {"text": "Ship the small thing.", "by": "Ana"}},
        {"kind": "divider", "data": {}},
        {"kind": "drawing", "data": {"strokes": [{"color": "#2f6bff", "points": [[0, 0], [40, 30], [80, 10]]}]}}
    ]})
}

/// A Page (an artifact of kind `page`) opens in the pane's Preview and every block is drawn natively, with no web view.
#[gpui::test]
fn a_page_opens_beside_the_chat_and_draws_every_block(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-page");
    let id = api.create_thread("Report".into(), "claude".into(), None, None, None).unwrap();
    let page = every_block_page();
    api.store.lock().unwrap().add_artifact(id, "launch", "Launch report", "", "page", "page", &page.to_string()).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Preview(super::PreviewOf::Desktop)));
    wait(cx, &host, "the page", |p| matches!(p.real.as_ref().unwrap().page, Some(Page::Doc(..))));
    cx.run_until_parked();
    assert!(cx.debug_bounds("page-view").is_some(), "the page is drawn");
    for i in 0..page["blocks"].as_array().unwrap().len() {
        assert!(cx.debug_bounds(Box::leak(format!("page-block-{i}").into_boxed_str())).is_some(), "block {i} ({}) is drawn", page["blocks"][i]["kind"]);
    }
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        #[cfg(feature = "webview")]
        assert!(p.web.keys().is_empty(), "a Page needs no web view");
        let _ = p;
    });
}

/// The person draws on a Page: Draw opens a board, a press-and-drag is a stroke, Save keeps the page as its next
/// version with a drawing block at the end (the store's newest), and the preview shows it at once.
#[gpui::test]
fn a_person_draws_on_a_page_and_save_keeps_a_new_version(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-page-pen");
    let id = api.create_thread("Report".into(), "claude".into(), None, None, None).unwrap();
    let page = every_block_page();
    let n = page["blocks"].as_array().unwrap().len();
    api.store.lock().unwrap().add_artifact(id, "launch", "Launch report", "", "page", "page", &page.to_string()).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Preview(super::PreviewOf::Desktop)));
    wait(cx, &host, "the page", |p| matches!(p.real.as_ref().unwrap().page, Some(Page::Doc(..))));
    cx.run_until_parked();
    let draw = cx.debug_bounds("preview-draw").expect("a Page has Draw").center();
    cx.simulate_click(draw, gpui::Modifiers::none());
    cx.run_until_parked();
    let board = cx.debug_bounds("page-pen").expect("Draw opens the board");
    let at = |dx: f32, dy: f32| gpui::point(board.origin.x + gpui::px(dx), board.origin.y + gpui::px(dy));
    cx.simulate_mouse_down(at(20., 20.), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(at(60., 40.), Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    cx.simulate_mouse_move(at(120., 30.), Some(gpui::MouseButton::Left), gpui::Modifiers::none());
    cx.simulate_mouse_up(at(120., 30.), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    let st = pane(cx, &host);
    let strokes = st.read_with(cx, |p, _| p.pen.clone().unwrap());
    assert_eq!(strokes.len(), 1, "one stroke: {strokes:?}");
    // In the board's own points, measured inside its 1 px border, where the ink is drawn.
    let first = strokes[0][0];
    assert!((first.0 - 19.).abs() <= 1. && (first.1 - 19.).abs() <= 1., "points are the board's own: {first:?}");
    assert!(strokes[0].len() >= 3, "{strokes:?}");
    let save = cx.debug_bounds("preview-pen-save").expect("drawing shows Save").center();
    cx.simulate_click(save, gpui::Modifiers::none());
    cx.run_until_parked();
    let saved = api.store.lock().unwrap().artifacts(id).unwrap();
    let newest = saved.iter().filter(|a| a.key == "launch").max_by_key(|a| a.version).unwrap();
    assert_eq!(newest.version, 2, "Save is a new version");
    let v: nova_data::serde_json::Value = crate::json_from_str(&newest.content).unwrap();
    let blocks = v["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), n + 1);
    assert_eq!(blocks[n]["kind"], "drawing");
    assert_eq!(blocks[n]["data"]["strokes"][0]["points"][0], json!([first.0.round(), first.1.round()]));
    st.read_with(cx, |p, _| {
        assert!(p.pen.is_none(), "the board closes");
        assert!(matches!(&p.real.as_ref().unwrap().page, Some(Page::Doc(_, v)) if v["blocks"].as_array().unwrap().len() == n + 1), "the preview shows the new version");
    });
    assert!(cx.debug_bounds(Box::leak(format!("page-block-{n}").into_boxed_str())).is_some(), "the drawing is drawn");
}

/// The app a turn announced is kept by the store (`thread_app_url`), so the preview opens it again after a restart.
#[gpui::test]
fn the_announced_app_opens_again_after_a_restart(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-app-url");
    let id = api.create_thread("Phone app".into(), "claude".into(), None, None, None).unwrap();
    assert_eq!(super::real::Real::open(api.clone(), id).unwrap().page, None);
    api.store.lock().unwrap().set_kv(&nova_data::seq_shell::live::app_url_key(id), "http://localhost:4391/").unwrap();
    let again = super::real::Real::open(api.clone(), id).unwrap();
    assert_eq!(again.page, Some(Page::App("http://localhost:4391/".into())));
}

#[gpui::test]
fn a_thread_with_its_own_worktree_shows_the_back_ends_diff(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-worktree");
    let dir = repo("worktree");
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "work in the checkout"]);
    let id = api.create_thread("Side".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    let data = api.live.get().unwrap().data.clone();
    let wt = nova_data::sequence_core::worktree::create(&data, &dir, &id.to_string(), None).unwrap();
    api.store.lock().unwrap().set_thread_worktree(id, Some((&wt.path.to_string_lossy(), &dir.to_string_lossy()))).unwrap();
    write(&wt.path, "src/side.rs", "pub fn side() {}\n");
    write(&wt.path, "README.md", "# Site\nmore\n");

    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the worktree diff", |p| p.real.as_ref().is_some_and(|r| r.changes.is_some()));
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        let r = p.real.as_ref().unwrap();
        assert!(r.worktree && r.folder.as_deref() == Some(wt.path.as_path()), "the thread works in its own worktree");
        assert_eq!(changed_paths(p), ["README.md", "src/side.rs"], "{:?}", r.changes);
        let all = r.changes.clone().unwrap().unwrap();
        assert_eq!((all[0].added, all[0].removed), (1, 0));
        assert_eq!(all[0].hunks[0].lines.iter().filter(|l| l.kind == LineKind::Add).count(), 1);
    });
}

#[gpui::test]
fn a_thread_that_is_not_in_the_store_shows_no_sample(cx: &mut TestAppContext) {
    let _api = boot(cx, "surfaces-missing");
    let (host, cx) = open(cx, real_route(999_999, &Open::Changes));
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        assert!(!p.sample && p.real.is_none());
        assert!(p.file.is_empty() && p.editors.is_empty());
    });
    assert!(cx.update(|_, cx| super::workspace(&st, cx).list("").is_empty()), "no folder: nothing listed");
}

/// The Terminal tab starts the person's shell in the thread's folder as it opens. A real shell (PowerShell here), as the
/// surfaces crate's own terminal test runs; a loaded machine can take long to start one.
#[cfg(feature = "terminal")]
#[gpui::test]
fn the_terminal_starts_in_the_threads_folder_when_its_tab_opens(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-terminal");
    let dir = std::env::temp_dir().join(format!("term-pane-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let id = api.create_thread("Shell".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Terminal));
    wait(cx, &host, "the shell", |p| p.live.is_some());
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let screen = |p: &PaneState| -> String {
        let l = p.live.as_ref().unwrap().borrow();
        l.session.screen().lines.iter().flatten().map(|r| r.text.as_str()).collect()
    };
    wait_for(cx, &host, "the folder in the prompt", 120, |p| screen(p).contains(&name));
    pane(cx, &host).read_with(cx, |p, _| assert!(p.ran.is_empty(), "no sample blocks: {:?}", p.ran.len()));
}

/// The thread's own page, or its pane route once `route` is set.
struct Swap {
    id: i64,
    route: Option<Route>,
    pane: Option<Entity<PaneState>>,
}

impl Render for Swap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.route {
            Some(r) => {
                let page = super::page(r, window, cx).expect("a pane page");
                self.pane = Some(super::state(r, window, cx));
                page.body
            }
            None => crate::chat::channel(&crate::real::thread_key(self.id), window, cx).body,
        };
        div().size_full().child(body)
    }
}

fn composer_width(cx: &mut VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds("composer-column").expect("the composer is drawn").size.width)
}

/// T88: minimising the preview gives the chat its own page's width back (it kept the pane's 429 column).
#[gpui::test]
fn minimising_the_preview_restores_the_chat_width(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-minimise");
    let id = api.create_thread("Ten subagents".into(), "claude".into(), None, None, None).unwrap();
    let (view, cx) = cx.add_window_view(move |_, _| Swap { id, route: None, pane: None });
    cx.run_until_parked();
    let before = composer_width(cx);
    view.update(cx, |v, cx| {
        v.route = Some(real_route(id, &Open::Preview(super::PreviewOf::Desktop)));
        cx.notify();
    });
    cx.run_until_parked();
    // Contract change (the pane usually takes up about 60% of the page): at its first 40% the
    // pane leaves this window's chat its whole column; widened to the room it had, it takes some of it.
    cx.update(super::widen_pane);
    cx.run_until_parked();
    let open = composer_width(cx);
    assert!(open < before, "the pane takes the right side: {open} against {before}");
    // The header's close (drawn by the shell, not in this body) sets the same state.
    let st = view.read_with(cx, |v, _| v.pane.clone().unwrap());
    st.update(cx, |s, cx| {
        s.open = false;
        cx.notify();
    });
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    // Contract change (B1 fluid motion): closing slides the pane out on the drawer token, where it was cut in one
    // frame; the slide runs out before the shut page is read.
    nova_kit::motion::run_out();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("pane-tabs").is_none(), "minimised");
    // Framed by its pane, the thread is a coding thread (BRAND 9, 10) and stays one minimised: it gets the coding
    // column back, never the pane's narrow one (a coding thread's column is 800 since Nov 24).
    assert_eq!(composer_width(cx), nova_kit::units::CODING_COLUMN.max(before), "the chat column is a coding thread's full width again");
}

/// A thread with a folder is a coding thread from the start; on its own page, before any pane frames it, its
/// column is the coding column (800). A thread with no folder is a chat and reads at 680.
#[gpui::test]
fn a_thread_with_a_folder_reads_in_the_coding_column_before_any_pane(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-folder-column");
    let folder = std::env::temp_dir().join(format!("surfaces-folder-column-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let coding = api.create_thread("Fix signup".into(), "claude".into(), None, Some(folder.display().to_string()), None).unwrap();
    let chat = api.create_thread("Plan the week".into(), "claude".into(), None, None, None).unwrap();
    let (_, cx) = cx.add_window_view(move |_, _| Swap { id: coding, route: None, pane: None });
    cx.run_until_parked();
    assert_eq!(composer_width(cx), nova_kit::units::CODING_COLUMN, "a thread with a folder codes from the start");
    let (_, cx) = cx.add_window_view(move |_, _| Swap { id: chat, route: None, pane: None });
    cx.run_until_parked();
    assert_eq!(composer_width(cx), nova_kit::units::CHAT_COLUMN, "a thread with no folder is a chat");
    let _ = std::fs::remove_dir_all(&folder);
}

/// T87: the preview of a thread's small page shows it (here, without the webview: its title and its text); a page that
/// cannot be opened says why in one plain line, never a black pane.
#[gpui::test]
fn the_preview_shows_a_small_page_or_says_why_it_cannot(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-preview");
    let id = api.create_thread("Ten agents".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().add_artifact(id, "ten", "Ten Agents, One Choice", "", "html", "html", "<h1>All chose 7</h1>").unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Preview(super::PreviewOf::Desktop)));
    wait(cx, &host, "the page", |p| p.real.as_ref().is_some_and(|r| r.page.is_some()));
    assert!(cx.debug_bounds("preview-page").is_some(), "the page is drawn");
    assert!(cx.debug_bounds("preview-failed").is_none());
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| assert_eq!(super::preview::stub_text(p.real.as_ref().unwrap().page.as_ref().unwrap()), ("Ten Agents, One Choice".to_string(), "All chose 7".to_string())));
}

#[gpui::test]
fn a_preview_that_cannot_open_says_why_in_one_line(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-preview-failed");
    let empty = api.create_thread("Empty page".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().add_artifact(empty, "blank", "Blank", "", "html", "html", "  ").unwrap();
    let (host, cx) = open(cx, real_route(empty, &Open::Preview(super::PreviewOf::Desktop)));
    wait(cx, &host, "the read", |p| p.real.as_ref().is_some_and(|r| r.page.is_some()));
    assert!(cx.debug_bounds("preview-failed").is_some(), "one plain line says why");
    assert!(cx.debug_bounds("preview-page").is_none());
    pane(cx, &host).read_with(cx, |p, _| {
        assert_eq!(super::preview::failure_line(p.real.as_ref().unwrap().page.as_ref().unwrap()).as_deref(), Some("Could not open the preview: the page is empty"));
    });
}

/// Round 2b: the person's own app gets the URL bar the sample had: an address they can type over (a bare port opens the
/// local app on it) and a Desktop/Mobile toggle that draws the page at a phone's width. It had a label and no field.
#[gpui::test]
fn the_live_preview_takes_a_typed_address_and_a_phone_width(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-preview-url");
    let id = api.create_thread("Site".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Preview(super::PreviewOf::Desktop)));
    wait(cx, &host, "the pane", |p| p.real.is_some());
    let st = pane(cx, &host);
    st.update(cx, |p, cx| {
        p.real.as_mut().unwrap().page = Some(Page::App("http://localhost:5173/".into()));
        cx.notify();
    });
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview-url-field").is_some(), "the address is a field");
    assert!(cx.debug_bounds("preview-device-seg1").is_some(), "Desktop/Mobile is drawn");
    assert!(cx.debug_bounds("preview-mobile-frame").is_none(), "Desktop fills the well");
    let field = st.read_with(cx, |p, _| p.url_field.clone().expect("the field is made"));
    field.read_with(cx, |f, _| assert_eq!(f.text(), "localhost:5173/", "it shows the app's address"));

    // A bare port opens the local app on it, over the announced address.
    assert!(cx.update(|_, cx| super::preview::go_to(&st, "3000", cx)));
    assert!(!cx.update(|_, cx| super::preview::go_to(&st, "not an address", cx)), "spaces are not an address");
    st.read_with(cx, |p, _| assert_eq!(p.typed_url, Some(("http://localhost:5173/".into(), "http://localhost:3000/".into()))));
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    field.read_with(cx, |f, _| assert_eq!(f.text(), "localhost:3000/", "the field follows the page it opened"));

    // Mobile draws the page at a phone's width.
    let seg = cx.debug_bounds("preview-device-seg1").unwrap();
    cx.simulate_click(seg.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let frame = cx.debug_bounds("preview-mobile-frame").expect("the phone-width frame");
    assert_eq!(f32::from(frame.size.width), 390.0);

    // A turn that announces another app replaces what was typed.
    st.update(cx, |p, cx| {
        p.real.as_mut().unwrap().page = Some(Page::App("http://localhost:8080/".into()));
        cx.notify();
    });
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    field.read_with(cx, |f, _| assert_eq!(f.text(), "localhost:8080/"));
}

#[test]
fn a_typed_address_becomes_one_the_preview_opens() {
    use super::preview::typed_address;
    assert_eq!(typed_address("3000").as_deref(), Some("http://localhost:3000/"));
    assert_eq!(typed_address(":5173").as_deref(), Some("http://localhost:5173/"));
    assert_eq!(typed_address("localhost:3000/signup").as_deref(), Some("http://localhost:3000/signup"));
    assert_eq!(typed_address("https://example.com").as_deref(), Some("https://example.com"));
    assert_eq!(typed_address("  "), None);
    assert_eq!(typed_address("two words"), None);
    assert_eq!(typed_address(":abc"), None);
}

/// T27: a thread with nothing in it yet (a ticket's channel, "Bring my setup") shows its title as one line cut at the
/// column's width, with no description block under it (it wrapped to a giant title and a sentence before).
#[gpui::test]
fn an_empty_thread_shows_a_one_line_title_and_nothing_under_it(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-empty-thread");
    let long = "One-click 'Bring my setup' from Claude Code and Codex: memory, CLAUDE.md/AGENTS.md, skills, agents, MCP servers and recent sessions into a workspace";
    let id = api.create_thread(long.into(), "claude".into(), None, None, None).unwrap();
    let (_, cx) = cx.add_window_view(move |_, _| Swap { id, route: None, pane: None });
    cx.run_until_parked();
    let title = cx.debug_bounds("thread-empty-title").expect("the title is drawn");
    let page = cx.debug_bounds("composer-column").unwrap();
    assert!(title.left() >= page.left() && title.right() <= page.right(), "the title stays inside the column: {title:?} in {page:?}");
    assert!(f32::from(title.size.height) <= 30., "one line, not a wrapped block: {title:?}");
    assert!(cx.debug_bounds("thread-empty-note").is_none(), "no description block under the title");
}

/// T52 (the chat's artifacts, the media it created and its history need one place): the Files tab lists the
/// thread's outputs newest first with who made them, and an Earlier threads fold with the project's other threads'.
#[gpui::test]
fn the_files_tab_lists_the_threads_outputs_and_earlier_threads(cx: &mut TestAppContext) {
    let api = boot(cx, "surfaces-outputs");
    let dir = repo("outputs");
    let project = Some(dir.to_string_lossy().into_owned());
    let id = api.create_thread("Signup".into(), "claude".into(), None, project.clone(), None).unwrap();
    let other = api.create_thread("Roadmap".into(), "codex".into(), None, project, None).unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_artifact(id, "form", "Signup form", "", "html", "html", "<form></form>").unwrap();
        s.add_artifact(id, "notes", "Launch notes", "", "markdown", "markdown", "# Notes").unwrap();
        s.add_artifact(other, "tiers", "Roadmap notes", "", "markdown", "markdown", "# Tiers").unwrap();
    }
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the outputs", |p| p.real.as_ref().is_some_and(|r| r.outputs.here.len() == 2));
    let st = pane(cx, &host);
    // The tabs sit in the page header, which this host does not draw: Files, then Files again (the outputs), as its clicks do.
    cx.update(|w, cx| super::update(&st, w, cx, |p| {
        p.tab = super::Tab::Files;
        p.outputs_list = true;
    }));
    cx.run_until_parked();
    st.read_with(cx, |p, _| {
        assert!(p.outputs_list, "the second Files click shows the outputs");
        let o = &p.real.as_ref().unwrap().outputs;
        assert_eq!(o.here.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(), ["Launch notes", "Signup form"], "newest first");
        assert_eq!(o.earlier.iter().map(|x| (x.title.as_str(), x.thread_title.as_str())).collect::<Vec<_>>(), [("Roadmap notes", "Roadmap")]);
    });
    assert!(cx.debug_bounds("output-0").is_some() && cx.debug_bounds("output-1").is_some(), "both rows are drawn");
    assert!(cx.debug_bounds("output-earlier-0").is_none(), "the fold starts closed");
    let fold = cx.debug_bounds("outputs-earlier").expect("the Earlier threads fold");
    cx.simulate_click(fold.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("output-earlier-0").is_some(), "the other thread's output shows under Earlier threads");
    // A row opens its output: the page in the preview.
    let page = cx.debug_bounds("output-1").unwrap();
    cx.simulate_click(page.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    st.read_with(cx, |p, _| {
        assert_eq!(p.tab, super::Tab::Preview);
        assert_eq!(p.real.as_ref().unwrap().page, Some(Page::Html("Signup form".into(), "<form></form>".into())));
    });
}

fn files_tab<'a>(cx: &'a mut TestAppContext, tag: &str, setup: impl FnOnce(&Path)) -> (Entity<Host>, &'a mut VisualTestContext, Entity<PaneState>) {
    let api = boot(cx, tag);
    let dir = std::env::temp_dir().join(format!("surfaces-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    setup(&dir);
    let id = api.create_thread("Files".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the folder", |p| p.real.as_ref().is_some_and(|r| r.folder.is_some()));
    let st = pane(cx, &host);
    cx.update(|w, cx| super::update(&st, w, cx, |p| p.tab = super::Tab::Files));
    cx.run_until_parked();
    (host, cx, st)
}

/// B11 (Files shows that project's files, and a pick previews one): the Files tab
/// lists the thread's project folder as a tree, folders closed, newest change first; a markdown file previews rendered,
/// and a file nothing can show gives its name, size and an Open pill.
#[gpui::test]
fn the_files_tab_lists_the_project_folder_and_previews_the_selected_file(cx: &mut TestAppContext) {
    let (_host, cx, st) = files_tab(cx, "surfaces-project-files", |dir| {
        write(dir, "README.md", "# Site\n\nHello **there**.\n");
        write(dir, "src/main.rs", "fn main() {}\n");
        write(dir, "old.txt", "old\n");
        write(dir, "new.txt", "new\n");
        std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options().write(true).open(dir.join("old.txt")).unwrap().set_modified(old).unwrap();
    });
    st.read_with(cx, |p, _| assert!(!p.outputs_list, "the Files tab starts on the project's files"));
    for id in ["dir-src", "file-README.md", "file-old.txt", "file-new.txt", "file-blob.bin"] {
        assert!(cx.debug_bounds(id).is_some(), "{id} is listed");
    }
    assert!(cx.debug_bounds("file-src/main.rs").is_none(), "folders start closed");
    let mut y = |id: &str| f32::from(cx.debug_bounds(Box::leak(id.to_string().into_boxed_str())).unwrap().origin.y);
    let (d, n, o) = (y("dir-src"), y("file-new.txt"), y("file-old.txt"));
    assert!(d < n, "folders first");
    assert!(n < o, "newest change first within a folder");
    let md = cx.debug_bounds("file-README.md").unwrap();
    cx.simulate_click(md.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("md-read").is_some(), "the markdown file shows its rendered preview");
    assert!(cx.debug_bounds("file-tree").is_some(), "with the tree still beside it, to pick the next file");
    let blob = cx.debug_bounds("file-blob.bin").unwrap();
    cx.simulate_click(blob.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("md-read").is_none());
    assert!(cx.debug_bounds("file-other").is_some() && cx.debug_bounds("file-open").is_some(), "a file nothing can show: name, size and an Open pill");
}

/// A file list's long names ran out of the tree
/// and under its "M". A name longer than the tree ends in a clean ellipsis inside its row.
#[gpui::test]
fn a_long_file_name_ends_inside_its_tree_row(cx: &mut TestAppContext) {
    const NAME: &str = "a-very-long-file-name-that-runs-well-past-the-tree-column-of-the-pane-and-then-some.html";
    let (_host, cx, _st) = files_tab(cx, "surfaces-long-name", |dir| write(dir, NAME, "<h1>Long</h1>"));
    let row = cx.debug_bounds(Box::leak(format!("file-{NAME}").into_boxed_str())).expect("the file's row");
    let name = cx.debug_bounds(Box::leak(format!("file-{NAME}-name").into_boxed_str())).expect("the file's name");
    assert!(name.right() <= row.right(), "the name ends inside its row: {name:?} {row:?}");
}

/// B11: a folder of more than 500 entries lists the first 500 and a "Show all" row, which lists the rest.
#[gpui::test]
fn a_big_folder_lists_500_entries_then_a_show_all_row(cx: &mut TestAppContext) {
    let (_host, cx, st) = files_tab(cx, "surfaces-big-folder", |dir| {
        for i in 0..520 {
            write(dir, &format!("f{i:04}.txt"), "x");
        }
    });
    let rows = |cx: &mut VisualTestContext| (0..520).filter(|i| cx.debug_bounds(Box::leak(format!("file-f{i:04}.txt").into_boxed_str())).is_some()).count();
    assert_eq!(rows(cx), 500, "the cap");
    let tree = cx.debug_bounds("file-tree").unwrap();
    cx.simulate_event(gpui::ScrollEvent { position: tree.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-100000.))), ..Default::default() });
    cx.run_until_parked();
    let all = cx.debug_bounds("tree-show-all").expect("a Show all row closes the list");
    cx.simulate_click(all.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    st.read_with(cx, |p, _| assert!(p.tree_all));
    assert_eq!(rows(cx), 520, "Show all lists the rest");
    assert!(cx.debug_bounds("tree-show-all").is_none());
}

/// W1: a run in a plain folder (no git) writes a page; the panel lists it in Files, opens it in
/// Preview, and the result card's Open goes to Preview, not the file's source. The panel said "Nothing made in this thread
/// yet" and "No preview yet" beside a thread that had just made `tree-sketch.html`.
#[gpui::test]
fn a_page_a_run_writes_in_a_plain_folder_shows_in_files_and_preview(cx: &mut TestAppContext) {
    use crate::chat::data::Item;
    use crate::chat::view::ThreadView;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("w1-plain-page"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = std::env::temp_dir().join(format!("w1-plain-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(&dir, "notes.txt", "plain folder\n");
    let dir = dir.canonicalize().unwrap();
    let page = dir.join("tree-sketch.html");
    // The fake reports the Write; the real tool writes the file, so the test puts it on disk as the tool would.
    write(&dir, "tree-sketch.html", "<h1>Tree</h1>");
    let id = api.create_thread("Tree".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    let key = crate::real::thread_key(id);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(crate::chat::data::source(cx).thread(&key), cx));
    let input = json!({ "file_path": page.to_string_lossy(), "content": "<h1>Tree</h1>" });
    let composer = view.read_with(vcx, |v, _| v.composer.clone());
    composer.update(vcx, |c, cx| {
        c.set_text(&format!("Make a tree page\nTOOL Write {input}"), cx);
        c.send(cx);
    });
    for _ in 0..600 {
        vcx.run_until_parked();
        if view.read_with(vcx, |v, _| v.turn.is_idle()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let chip = view.read_with(vcx, |v, _| {
        v.model.items.iter().find_map(|i| match i {
            Item::Message { products, .. } => products.iter().find(|c| c.name.contains("tree-sketch")).cloned(),
            _ => None,
        })
    });
    let chip = chip.expect("the run's page is a result card in the thread");
    // Someone else's page, saved in the same folder after the run: listed as folder contents, never as the run's.
    std::thread::sleep(Duration::from_millis(20));
    write(&dir, "someone-else.html", "<h1>Other</h1>");
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the outputs", |p| p.real.as_ref().is_some_and(|r| r.outputs.here.len() == 2));
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        let r = p.real.as_ref().unwrap();
        let rows: Vec<_> = r.outputs.here.iter().map(|o| (o.title.as_str(), o.by.is_empty())).collect();
        assert_eq!(rows, [("someone-else", true), ("tree-sketch", false)], "Files credits the run only with what its own write made");
        assert_eq!(r.page, Some(Page::Html("tree-sketch".into(), "<h1>Tree</h1>".into())), "Preview opens the run's own page first");
    });
    assert_eq!(super::files::maker_line(""), "In the folder");
    assert_eq!(
        crate::chat::products::target(&chip.open, Some(&dir)),
        crate::chat::products::Target::Page(page.clone()),
        "the card's Open goes to Preview"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// W1 and W4: a page a shell command or script wrote (no Write call, so no artifact) still
/// shows: Files lists it, Preview opens it from the disk, and Changes in a folder outside Git says so plainly and lists
/// the files the thread touched, a new one with its lines. A file older than the thread is not the thread's.
#[gpui::test]
fn a_page_a_command_wrote_shows_in_files_and_preview_and_changes_says_no_git(cx: &mut TestAppContext) {
    let api = boot(cx, "w1-command-page");
    let dir = std::env::temp_dir().join(format!("w1-command-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(&dir, "old.html", "<h1>Before</h1>");
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(dir.join("old.html")).unwrap().set_modified(old).unwrap();
    let id = api.create_thread("Gallery".into(), "claude".into(), None, Some(dir.to_string_lossy().into_owned()), None).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    write(&dir, "tree-gallery.html", "<h1>Gallery</h1>\n<p>Trees</p>\n");
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the first read", |p| p.real.as_ref().is_some_and(|r| r.changes.is_some()));
    let st = pane(cx, &host);
    st.read_with(cx, |p, _| {
        let r = p.real.as_ref().unwrap();
        assert_eq!(r.outputs.here.iter().map(|o| (o.title.as_str(), o.by.as_str())).collect::<Vec<_>>(), [("tree-gallery", "")], "Files lists the page, not the older file, and credits no one");
        assert_eq!(r.page, Some(Page::Html("tree-gallery".into(), "<h1>Gallery</h1>\n<p>Trees</p>\n".into())), "Preview opens it");
        assert!(r.plain, "the folder is not a Git repository");
        assert_eq!(changed_paths(p), ["tree-gallery.html"], "Changes lists what the thread touched");
        assert_eq!(r.changes.as_ref().unwrap().as_ref().unwrap()[0].added, 2, "a new file shows its lines");
    });
    assert_eq!(super::code::plain_head(1), "Not a Git repository: 1 file changed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whatever is open or in use shows: like the browser, Terminal and Preview stand in the
/// row only while open or in use, a shell that ran or runs, a page loaded; otherwise they wait under More.
#[gpui::test]
fn terminal_and_preview_stand_in_the_row_only_while_in_use(cx: &mut TestAppContext) {
    use super::Tab;
    let api = boot(cx, "surfaces-in-use");
    let id = api.create_thread("Tiers".into(), "claude".into(), None, None, None).unwrap();
    let (host, cx) = open(cx, real_route(id, &Open::Changes));
    wait(cx, &host, "the pane on the thread", |p| p.real.is_some());
    let st = pane(cx, &host);
    let used = |cx: &mut VisualTestContext, which: Tab| st.read_with(cx, |p, _| super::frame::in_use(p, which));
    assert!(used(cx, Tab::Changes) && used(cx, Tab::Files), "control: Changes and Files always stand");
    assert!(!used(cx, Tab::Terminal), "no shell ran: Terminal waits under More");
    assert!(!used(cx, Tab::Preview), "no page: Preview waits under More");
    st.update(cx, |p, _| p.ran.push(super::data::Block { command: "ls".into(), ok: true, secs: 0, output: Vec::new() }));
    assert!(used(cx, Tab::Terminal), "a command ran: Terminal stands in the row");
    api.events.emit("thread://settlement", json!({ "thread_id": id, "app_url": "http://localhost:5173/" }));
    wait(cx, &host, "the announced app", |p| super::frame::in_use(p, Tab::Preview));
    st.update(cx, |p, _| {
        p.ran.clear();
        p.tab = Tab::Terminal;
    });
    assert!(used(cx, Tab::Terminal), "the open tab always stands");
}
