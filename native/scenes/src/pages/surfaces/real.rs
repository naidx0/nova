//! The pane on the person's data (nova-data `Real`): the thread's folder (its own worktree, else its project), its
//! changes (the back end's worktree diff, else `git diff` of the folder with new files), and what the preview shows
//! (the local app a turn announced, else the thread's newest page). Kept live on the thread's run events, with no
//! polling: an event for the thread reads again once the burst settles.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, Entity, SharedString};
use nova_data::sequence_core::process::{run_bounded, BoundedOutput};
use nova_data::sequence_core::artifacts::ThreadOutputs;
use nova_data::{seq_shell, serde_json::Value, Api, AppEvent};

use super::data::{patch_changes, Change, Hunk};
use super::parse::{DiffLine, LineKind};
use super::PaneState;

/// What the preview shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The local app a turn's reply announced (`App: http://localhost:3000/`).
    App(String),
    /// The thread's newest html artifact: its title and content.
    Html(SharedString, String),
    /// The thread's newest Page (an artifact of kind `page`): its title and its `{title, blocks}`, drawn natively.
    Doc(SharedString, Arc<Value>),
    /// The newest html artifact could not be read: its title and why.
    Failed(SharedString, String),
}

pub struct Real {
    pub api: Arc<Api>,
    pub thread_id: i64,
    pub title: SharedString,
    /// The breadcrumb's first part: the lead thread's title ("#name" for a channel), else the folder's name.
    pub channel: SharedString,
    /// The thread it came from (a channel, a Pilot's DM): the press on its name opens it. A deleted channel leaves
    /// none (its coding threads go on alone), so no name of a gone thread is drawn.
    pub from: Option<i64>,
    pub folder: Option<PathBuf>,
    /// The project's tile for the name pill (plan section 14); `None` when the thread has no project.
    pub tile: Option<nova_kit::project_tile::ProjectTile>,
    /// The thread works in its own git worktree (Merge lands it).
    pub worktree: bool,
    /// Where the thread came from and where it stands: the line over its chat.
    pub origin: super::origin::Origin,
    /// The computer the thread runs on, named only when it isn't this one (new-thread plan slice 4).
    pub computer: Option<SharedString>,
    /// The pull request the session's run left, and its last read state: drawn before `gh` answers.
    pub pr: Option<SharedString>,
    pub pr_state: Option<SharedString>,
    /// The last `thread_pr_status` answer (`{state, ...}`); `None` until the first read ends.
    pub pr_status: Option<Value>,
    /// `None` until the first read ends.
    pub changes: Option<Result<Arc<Vec<Change>>, String>>,
    pub page: Option<Page>,
    /// The Pilot's browser as its last `browser` step left it (the Browser tab), `None` until it browses.
    pub browser: Option<Frame>,
    /// Monotonic sequence number for async browser screenshot decodes so stale frames never overwrite newer ones.
    browser_seq: u64,
    /// Whether a browser is running for this thread (`browser_status`'s "running"): a frame event marks it, a landed
    /// Stop clears it.
    pub browser_running: bool,
    /// What the thread and its project's other threads made (T52), as last read.
    pub outputs: Arc<nova_data::sequence_core::artifacts::ThreadOutputs>,
    /// The folder is not a Git repository: Changes lists the files the thread touched instead of a diff.
    pub plain: bool,
    reading: bool,
    again: bool,
    soon: bool,
}

/// Where a stored thread runs, for the line under its chat box.
fn origin_from(t: &nova_data::sequence_core::store::Thread, lead: Option<&nova_data::sequence_core::store::Thread>, tile: Option<nova_kit::project_tile::ProjectTile>) -> super::origin::Origin {
    let own = t.worktree.as_ref().map(|w| w.path.clone()).filter(|p| !p.is_empty());
    let mut origin = super::origin::Origin {
        kind: nova_shell::Kind::Code,
        // The channel only when the thread really hangs under one.
        from: lead.filter(|l| l.kind == "project").map(|l| (crate::real::thread_key(l.id).into(), l.title.clone().into())),
        folder: own.clone().or(t.project.clone()).filter(|p| !p.is_empty()).map(|p| (folder_name(Path::new(&p)).into(), p.into())),
        branch: t.worktree.as_ref().map(|w| w.branch.clone()).filter(|b| !b.is_empty()).map(Into::into),
        status: nova_shell::SessionStatus::from_thread(&t.status, false),
        worktree: None,
        tile,
    };
    // The strip's workspace and branch: the thread's own worktree, else the folder itself when it is a repository
    // (its current branch from HEAD, a file read; no git run on open).
    if own.is_some() {
        origin.worktree = Some(true);
    } else if let Some(p) = t.project.as_deref().filter(|p| !p.is_empty()) {
        let head = std::fs::read_to_string(Path::new(p).join(".git").join("HEAD")).ok();
        if let Some(head) = head {
            origin.worktree = Some(false);
            origin.branch = head.trim().strip_prefix("ref: refs/heads/").map(|b| b.to_string().into());
        }
    }
    origin
}

/// Where thread `thread_id` runs, read from the store: a sub-thread drawn beside its channel has no pane of its own
/// to say it.
pub fn origin_of(api: &Api, thread_id: i64) -> Option<super::origin::Origin> {
    let ui_store = api.ui_store();
    let s = ui_store.lock().ok()?;
    let t = s.thread(thread_id).ok()??;
    let lead = t.parent_id.and_then(|p| s.thread(p).ok().flatten());
    let rows = s.projects().unwrap_or_default();
    let tile = crate::project::thread_tile(t.project.as_deref().or(lead.as_ref().and_then(|l| l.project.as_deref())), &rows);
    Some(origin_from(&t, lead.as_ref(), tile))
}

impl Real {
    /// The pane of thread `thread_id`, `None` when the store has no such thread.
    pub fn open(api: Arc<Api>, thread_id: i64) -> Option<Real> {
        let ui_store = api.ui_store();
        let (t, lead, pr, pr_state, tile) = {
            let s = ui_store.lock().ok()?;
            let t = s.thread(thread_id).ok()??;
            let lead = t.parent_id.and_then(|p| s.thread(p).ok().flatten());
            let pr = s.session_pr(thread_id).ok().flatten();
            let pr_state = s.session_pr_state(thread_id).ok().flatten();
            let rows = s.projects().unwrap_or_default();
            let tile = crate::project::thread_tile(t.project.as_deref().or(lead.as_ref().and_then(|l| l.project.as_deref())), &rows);
            (t, lead, pr, pr_state, tile)
        };
        let own = t.worktree.as_ref().map(|w| w.path.clone()).filter(|p| !p.is_empty());
        let origin = origin_from(&t, lead.as_ref(), tile.clone());
        let folder = own.clone().or(t.project.clone()).filter(|p| !p.is_empty()).map(PathBuf::from);
        let from = lead.as_ref().map(|l| l.id);
        let channel = match (lead, &t.project) {
            (Some(l), _) if l.kind == "project" => nova_kit::typeface::channel_name(&l.title),
            (Some(l), _) => l.title,
            (None, Some(p)) if !p.is_empty() => folder_name(Path::new(p)),
            _ => "Threads".into(),
        };
        // The app a turn announced before a restart still opens.
        let page = api.thread_app_url(thread_id).map(Page::App);
        let computer = crate::computers::elsewhere_of_thread(&api, thread_id);
        Some(Real {
            api,
            thread_id,
            title: t.title.into(),
            channel: channel.into(),
            from,
            folder,
            tile,
            worktree: own.is_some(),
            origin,
            computer,
            pr: pr.map(Into::into),
            pr_state: pr_state.map(Into::into),
            pr_status: None,
            changes: None,
            page,
            browser: None,
            browser_seq: 0,
            browser_running: false,
            outputs: Default::default(),
            plain: false,
            reading: false,
            again: false,
            soon: false,
        })
    }
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// One step of the Pilot's browser: where it is, what it did, and the screenshot when the step took one.
#[derive(Clone)]
pub struct Frame {
    pub url: String,
    pub title: String,
    pub action: String,
    pub image: Option<Arc<gpui::RenderImage>>,
}

/// Decodes a `data:image/...;base64,` screenshot and swaps RGBA to GPUI's BGRA layout.
fn decode_browser_image(src: &str) -> Option<Arc<gpui::RenderImage>> {
    let (_, b) = src.split_once(";base64,")?;
    let bytes = unbase64(b)?;
    let mut rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
    // GPUI's RenderImage is BGRA.
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(rgba)])))
}

/// Extracts metadata, the run it came from (empty when it names none) and optional raw base64 `src` without decoding on
/// the caller's thread.
fn browser_frame_meta(event: &Value) -> Option<(Frame, String, Option<String>)> {
    if event["type"] != "widget" || event["kind"] != "browser" {
        return None;
    }
    let d = &event["data"];
    let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
    let src = d["src"].as_str().filter(|v| v.contains(";base64,")).map(str::to_string);
    Some((Frame { url: s("url"), title: s("title"), action: s("action"), image: None }, s("run"), src))
}

/// Who opens thread `id`'s browser tabs: its Pilot when it is a Pilot's chat, else the agent it runs on.
fn opener(api: &Api, id: i64) -> nova_kit::icons::Mark {
    if let Some(mate) = crate::real::dm_pilot(api, id) {
        if let Some(t) = api.teammates_list(None).ok().and_then(|ts| ts.into_iter().find(|t| t.id == mate)) {
            return crate::real::mark_of(&t);
        }
    }
    let agent = api.ui_store().lock().ok().and_then(|s| s.thread(id).ok().flatten()).map(|t| t.agent).unwrap_or_default();
    crate::real::agent_mark(&agent)
}

/// The frame a run event carries: a `widget` event of kind `browser` (seq-shell `browser::frame`), its screenshot a
/// `data:image/...;base64,` URL. `None` for every other event.
#[cfg(test)]
pub fn browser_frame(event: &Value) -> Option<Frame> {
    let (mut frame, _, src) = browser_frame_meta(event)?;
    frame.image = src.as_deref().and_then(decode_browser_image);
    Some(frame)
}

/// Standard base64 (padding optional, whitespace skipped); `None` on any other byte.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A stored Page's content as the preview's page, or why it cannot be read.
/// The page keeps its artifact `key` (unless it names its own), so a person's edit saves a new version of it.
pub fn doc_page(title: SharedString, key: &str, text: &str) -> Page {
    match crate::json_from_str::<Value>(text) {
        Ok(mut v) if v["blocks"].is_array() => {
            if !v["key"].is_string() {
                v["key"] = Value::from(key);
            }
            Page::Doc(title, Arc::new(v))
        }
        Ok(_) => Page::Failed(title, "the page has no blocks".into()),
        Err(e) => Page::Failed(title, e.to_string()),
    }
}

/// The topics after which the pane reads the thread again, when they name it.
pub fn moves(ev: &AppEvent, thread_id: i64) -> bool {
    matches!(ev.topic.as_str(), "thread://event" | "thread://worktree" | "thread://report" | "thread://settlement" | "thread://done" | "thread://open" | "thread://renamed")
        && ev.payload["thread_id"].as_i64() == Some(thread_id)
}

/// Hears the bus: a turn's announced app opens in the preview at once; the rest reads again after the burst.
pub fn heard(st: &mut PaneState, ev: &AppEvent, cx: &mut Context<PaneState>) {
    let Some(r) = st.real.as_mut() else { return };
    if !moves(ev, r.thread_id) {
        return;
    }
    if ev.topic == "thread://worktree" {
        if let Some(now) = Real::open(r.api.clone(), r.thread_id) {
            (r.folder, r.worktree, r.pr, r.pr_state, r.origin) = (now.folder, now.worktree, now.pr, now.pr_state, now.origin);
        }
    }
    // Where it stands follows the run: one read of the thread's own row.
    if let Some(t) = r.api.ui_store().lock().ok().and_then(|s| s.thread(r.thread_id).ok().flatten()) {
        let status = nova_shell::SessionStatus::from_thread(&t.status, false);
        if r.origin.status != status {
            r.origin.status = status;
            cx.notify();
        }
        // Renamed in its own top bar, the title follows.
        if r.title.as_ref() != t.title {
            r.title = t.title.into();
            cx.notify();
        }
    }
    if let Some(url) = ev.payload["app_url"].as_str() {
        r.page = Some(Page::App(url.to_string()));
        cx.notify();
    }
    // The Pilot's browser moved: apply metadata now, decode base64/PNG + BGRA swizzle off the UI thread.
    if let Some((mut f, run, src)) = browser_frame_meta(&ev.payload["event"]) {
        r.browser_seq = r.browser_seq.wrapping_add(1);
        let seq = r.browser_seq;
        // Preserve the previous screenshot until the new decode completes when a new image is incoming.
        if src.is_some() {
            f.image = r.browser.as_ref().and_then(|prev| prev.image.clone());
        }
        let old_browser = r.browser.replace(f.clone()).and_then(|prev| prev.image);
        if let Some(old) = old_browser.filter(|o| f.image.as_ref().is_none_or(|n| !Arc::ptr_eq(n, o))) {
            cx.drop_image(old, None);
        }
        r.browser_running = true;
        // The run's own tab follows it; its first page opens one, marked with who opened it.
        if src.is_some() {
            f.image = st.browser_tabs.list.iter().find(|t| t.run.as_deref() == Some(run.as_str())).and_then(|t| t.frame.as_ref()?.image.clone());
        }
        let who = st.real.as_ref().map(|r| (r.api.clone(), r.thread_id));
        if let Some(old) = st.browser_tabs.step(&run, || who.map_or(nova_kit::icons::Mark::Lead, |(api, id)| opener(&api, id)), f, seq) {
            cx.drop_image(old, None);
        }
        st.tabs_moved();
        cx.notify();
        if let Some(src) = src {
            let decode = cx.background_executor().spawn(async move { decode_browser_image(&src) });
            cx.spawn(async move |this, cx| {
                let image = decode.await;
                let _ = this.update(cx, |st, cx| {
                    let (mut moved, old) = st.browser_tabs.shot(&run, seq, image.clone());
                    if let Some(old) = old {
                        cx.drop_image(old, None);
                    }
                    if let Some(r) = st.real.as_mut() {
                        if r.browser_seq == seq {
                            if let Some(frame) = r.browser.as_mut() {
                                let old = std::mem::replace(&mut frame.image, image.clone());
                                if let Some(old) = old.filter(|o| image.as_ref().is_none_or(|n| !Arc::ptr_eq(n, o))) {
                                    cx.drop_image(old, None);
                                }
                                moved = true;
                            }
                        }
                    }
                    if moved {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
    // The Pilot asked to show what it published (`artifact {open: true}`): the pane opens on it.
    if ev.topic == "thread://open" {
        if let Some(open) = ev.payload["surface"].as_str().and_then(super::Open::parse) {
            st.show(open);
            cx.notify();
        }
        let Some(r) = st.real.as_mut() else { return };
        // A newer page replaces an announced app only when the Pilot asked to show it.
        if matches!(r.page, Some(Page::App(_))) && ev.payload["surface"] == "preview" {
            r.page = None;
        }
    }
    let Some(r) = st.real.as_mut() else { return };
    if r.soon {
        return;
    }
    r.soon = true;
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_millis(1000)).await;
        this.update(cx, |st, cx| {
            if let Some(r) = st.real.as_mut() {
                r.soon = false;
            }
            refresh(st, cx)
        })
        .ok();
    })
    .detach();
}

/// What a pane's read holds, for a test that says why a page is not drawn: the page, whether a read is out or asked
/// again, and whether the changes came.
#[cfg(test)]
pub(crate) fn read_state(st: &PaneState) -> String {
    match st.real.as_ref() {
        Some(r) => format!("tab {:?}, page {:?}, reading {}, again {}, soon {}, changes {}", st.tab, r.page.as_ref().map(|p| match p { Page::Html(t, _) => format!("Html({t})"), Page::Doc(t, _) => format!("Doc({t})"), Page::App(u) => format!("App({u})"), Page::Failed(t, e) => format!("Failed({t}: {e})") }), r.reading, r.again, r.soon, r.changes.is_some()),
        None => format!("tab {:?}, no real thread", st.tab),
    }
}

/// Reads the changes and the page off the foreground, one read at a time; a request while one runs reads once more
/// after it.
pub fn refresh(st: &mut PaneState, cx: &mut Context<PaneState>) {
    let Some(r) = st.real.as_mut() else { return };
    if r.reading {
        r.again = true;
        return;
    }
    r.reading = true;
    let (api, id, folder, worktree, want_pr) = (r.api.clone(), r.thread_id, r.folder.clone(), r.worktree, r.worktree || r.pr.is_some());
    // A browser event that lands while this read is out is newer than what the read saw: the read never undoes it.
    let seq_at_read = r.browser_seq;
    // A shot draws in one synchronous pass, so its seeded thread is read before the frame.
    if super::made_page_shot::reads_now() {
        let read = seq_shell::rt::block_on(load(&api, id, folder, worktree, want_pr));
        return apply(st, read, seq_at_read, cx);
    }
    cx.spawn(async move |this, cx| {
        let read = seq_shell::rt::spawn(async move { load(&api, id, folder, worktree, want_pr).await }).await;
        let read = read.unwrap_or_else(|e| (Err(e.to_string()), None, Default::default(), None, false));
        this.update(cx, |st, cx| apply(st, read, seq_at_read, cx)).ok();
    })
    .detach();
}

type Read = (Result<(Vec<Change>, bool), String>, Option<Page>, ThreadOutputs, Option<Value>, bool);

fn apply(st: &mut PaneState, read: Read, seq_at_read: u64, cx: &mut Context<PaneState>) {
    let (changes, page, outputs, pr_status, running) = read;
    let Some(r) = st.real.as_mut() else { return };
    r.plain = matches!(&changes, Ok((_, true)));
    r.changes = Some(changes.map(|(c, _)| Arc::new(c)));
    if let Some(v) = pr_status {
        r.pr_status = Some(v);
    }
    r.outputs = Arc::new(outputs);
    if r.browser_seq == seq_at_read {
        r.browser_running = running;
    }
    // A page the run announced stays until a newer turn names another.
    if !matches!(r.page, Some(Page::App(_))) {
        r.page = page;
    }
    r.reading = false;
    let again = std::mem::take(&mut r.again);
    cx.notify();
    if again {
        refresh(st, cx);
    }
}

async fn load(api: &Api, id: i64, folder: Option<PathBuf>, worktree: bool, want_pr: bool) -> Read {
    let (since, title) = {
        let ui = api.ui_store();
        let s = ui.lock().ok();
        let since = s.as_ref().and_then(|s| s.thread_created_at(id).ok().flatten()).unwrap_or(i64::MAX);
        (since, s.as_ref().and_then(|s| s.thread(id).ok().flatten()).map(|t| t.title).unwrap_or_default())
    };
    // What changed in the folder since the chat began, whatever wrote it: read once per refresh, credited to no one.
    let touched = match folder.clone() {
        Some(f) => seq_shell::rt::spawn_blocking(move || (in_git(&f), touched_since(&f, since))).await.unwrap_or((true, Vec::new())),
        None => (true, Vec::new()),
    };
    let changes = match (worktree, folder.clone()) {
        (true, _) => api.worktree_diff(id).await.map(|v| (worktree_changes(&v), false)),
        (false, Some(f)) if !touched.0 => Ok((touched_changes(&f, &touched.1), true)),
        (false, Some(f)) => seq_shell::rt::spawn_blocking(move || folder_changes(&f)).await.unwrap_or_else(|e| Err(e.to_string())).map(|c| (c, false)),
        (false, None) => Ok((Vec::new(), false)),
    };
    let mut outputs = api.ui_store().lock().ok().and_then(|s| s.thread_outputs(id).ok()).unwrap_or_default();
    if let Some(f) = &folder {
        made_in_folder(&mut outputs, f, &touched.1, id, &title);
    }
    // The PR read goes through `gh` only when a PR could exist: a worktree's branch, or a stored URL.
    let pr_status = match want_pr {
        true => api.thread_pr_status(id).await.ok(),
        false => None,
    };
    // The Browser tab's Stop shows while a browser runs.
    let running = api.browser_status().await.ok().and_then(|v| v["running"].as_bool()).unwrap_or(false);
    (changes, newest_page(api, &outputs).await, outputs, pr_status, running)
}

/// A file the thread's run left in its folder: its path in the folder, when it last changed (ms) and whether it was
/// made after the thread began.
#[derive(Clone, Debug, PartialEq)]
pub struct Touched {
    pub path: String,
    pub at: i64,
    pub made: bool,
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// The files of `dir` changed after `since` (ms), newest first: four folders deep, hidden and build folders skipped,
/// at most 4000 entries looked at.
pub fn touched_since(dir: &Path, since: i64) -> Vec<Touched> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut seen = 0usize;
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 4000 {
                break;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || super::data::IGNORED.contains(&name.as_str()) {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth < 3 {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            let at = ms(m.modified());
            if at <= since {
                continue;
            }
            let Ok(rel) = e.path().strip_prefix(dir).map(|r| r.to_string_lossy().replace('\\', "/")) else { continue };
            out.push(Touched { path: rel, at, made: ms(m.created()) > since });
        }
    }
    nova_data::sequence_core::sort::by(&mut out, &|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    out
}

/// Whether `dir` is inside a Git work tree.
fn in_git(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--is-inside-work-tree"]).is_ok_and(|o| o.success())
}

/// A folder outside Git has no diff: the files the thread touched, a file it made with every line added.
pub fn touched_changes(dir: &Path, touched: &[Touched]) -> Vec<Change> {
    let mut budget = 512 * 1024;
    let mut out: Vec<Change> = touched
        .iter()
        .take(200)
        .map(|t| match t.made {
            true => new_file(dir, &t.path, &mut budget),
            false => Change { path: t.path.clone().into(), added: 0, removed: 0, hunks: Vec::new(), uncommitted: false },
        })
        .collect();
    nova_data::sequence_core::sort::by(&mut out, &|a, b| a.path.cmp(&b.path));
    out
}

/// Adds to the thread's outputs the products the run left in its folder that no write of it recorded (a page a shell
/// command or a script wrote), newest first with the rest.
pub fn made_in_folder(outputs: &mut ThreadOutputs, dir: &Path, touched: &[Touched], id: i64, title: &str) {
    let canon = dir.canonicalize().ok();
    let rel = |p: &str| -> String {
        let p = Path::new(p);
        [Some(dir), canon.as_deref()]
            .into_iter()
            .flatten()
            .find_map(|d| p.strip_prefix(d).ok())
            .map_or_else(|| p.to_string_lossy().into_owned(), |r| r.to_string_lossy().replace('\\', "/"))
    };
    let known: Vec<String> = outputs.here.iter().filter(|o| !o.path.is_empty()).map(|o| rel(&o.path)).collect();
    for t in touched {
        let Some((_, word)) = crate::chat::products::kind_of(&t.path) else { continue };
        if known.contains(&t.path) {
            continue;
        }
        let stem = Path::new(&t.path).file_stem().map_or_else(|| t.path.clone(), |s| s.to_string_lossy().into_owned());
        outputs.here.push(nova_data::sequence_core::artifacts::ThreadOutput {
            artifact_id: 0,
            thread_id: id,
            thread_title: title.to_string(),
            key: t.path.clone(),
            title: stem,
            path: dir.join(&t.path).to_string_lossy().into_owned(),
            kind: if word == "Page" { "html".into() } else { "file".into() },
            by: String::new(),
            at: t.at,
        });
    }
    nova_data::sequence_core::sort::by(&mut outputs.here, &|a, b| b.at.cmp(&a.at));
}

/// The Browser tab's Stop (`browser_stop`): every run of this thread loses its page and cannot open another; the
/// button drops once it lands. A stop that errs keeps the button.
pub fn stop_browser(st: &Entity<PaneState>, cx: &mut App) {
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    let st2 = st.clone();
    cx.spawn(async move |cx| {
        let done = seq_shell::rt::spawn(async move { api.browser_stop(id).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            if done.is_ok() {
                st2.update(cx, |st, cx| {
                    if let Some(r) = st.real.as_mut() {
                        r.browser_running = false;
                    }
                    cx.notify();
                });
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The thread's newest page: an html artifact or Page it published or wrote, else a page it left in its folder.
async fn newest_page(api: &Api, outputs: &ThreadOutputs) -> Option<Page> {
    let pages = || outputs.here.iter().filter(|o| o.kind == "html" || o.kind == "page");
    let o = pages().find(|o| o.artifact_id != 0).or_else(|| pages().next())?;
    let title: SharedString = o.title.clone().into();
    if o.artifact_id == 0 {
        return Some(match std::fs::read_to_string(&o.path) {
            Ok(html) if !html.trim().is_empty() => Page::Html(title, html),
            Ok(_) => Page::Failed(title, "the page is empty".into()),
            Err(e) => Page::Failed(title, e.to_string()),
        });
    }
    Some(match api.artifact_content(o.artifact_id).await {
        Ok(Some(text)) if o.kind == "page" => doc_page(title, &o.key, &text),
        Ok(Some(html)) if !html.trim().is_empty() => Page::Html(title, html),
        Ok(_) => Page::Failed(title, "the page is empty".into()),
        Err(e) => Page::Failed(title, e),
    })
}

/// The back end's worktree diff (`worktree_diff`): its files with git's counts, each with its hunks from the patch.
pub fn worktree_changes(v: &Value) -> Vec<Change> {
    let mut patched = patch_changes(v["patch"].as_str().unwrap_or(""));
    let files = v["files"].as_array().cloned().unwrap_or_default();
    files
        .iter()
        .filter_map(|f| {
            let path = f["path"].as_str()?;
            let hunks = patched.iter_mut().find(|c| c.path.as_ref() == path).map(|c| std::mem::take(&mut c.hunks)).unwrap_or_default();
            let n = |k: &str| f[k].as_u64().unwrap_or(0) as usize;
            Some(Change { path: path.to_string().into(), added: n("added"), removed: n("removed"), hunks, uncommitted: f["uncommitted"].as_bool().unwrap_or(false) })
        })
        .collect()
}

/// `git diff HEAD` of `dir` (paths relative to it) and its new files, by path; nothing for a folder outside git.
pub fn folder_changes(dir: &Path) -> Result<Vec<Change>, String> {
    if !git(dir, &["rev-parse", "--is-inside-work-tree"])?.success() {
        return Ok(Vec::new());
    }
    let mut out = if git(dir, &["rev-parse", "--verify", "--quiet", "HEAD"])?.success() {
        let d = git(dir, &["diff", "HEAD", "--relative", "-M", "--no-color", "--no-ext-diff"])?;
        patch_changes(&String::from_utf8_lossy(&d.stdout))
    } else {
        Vec::new()
    };
    let others = git(dir, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let mut budget = 512 * 1024;
    for p in others.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).take(200) {
        out.push(new_file(dir, &String::from_utf8_lossy(p), &mut budget));
    }
    nova_data::sequence_core::sort::by(&mut out, &|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// A file git does not track yet, every line added (text files while the budget lasts).
fn new_file(dir: &Path, path: &str, budget: &mut usize) -> Change {
    let text = std::fs::read(dir.join(path)).ok().filter(|b| b.len() <= *budget && !b.contains(&0));
    let lines: Vec<DiffLine> = text
        .as_deref()
        .map(String::from_utf8_lossy)
        .map(|t| t.lines().map(|l| DiffLine { kind: LineKind::Add, text: l.to_string().into() }).collect())
        .unwrap_or_default();
    *budget -= text.map(|b| b.len()).unwrap_or(0);
    let n = lines.len();
    let hunks = if n == 0 { Vec::new() } else { vec![Hunk { header: format!("@@ -0,0 +1,{n} @@").into(), nums: (1..=n).collect(), lines }] };
    Change { path: path.to_string().into(), added: n, removed: 0, hunks, uncommitted: false }
}

/// `git <args>` in `dir`, bounded, with no inherited repository variables.
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<BoundedOutput, String> {
    let mut c = std::process::Command::new("git");
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX"] {
        c.env_remove(k);
    }
    // GIT_OPTIONAL_LOCKS: a read never refreshes the person's index.
    c.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C").arg("-C").arg(dir);
    c.args(["-c", "core.quotepath=false", "-c", "core.longpaths=true", "-c", "core.autocrlf=false"]).args(args);
    let out = run_bounded(c, Duration::from_secs(10), 8 << 20).map_err(|e| format!("git is not available: {e}"))?;
    if out.timed_out {
        return Err("git took too long".into());
    }
    Ok(out)
}
