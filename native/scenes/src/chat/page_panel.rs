//! Pages beside any chat (docs/plans/pages-share-plan.md, slice 3): a Page a Pilot made in a DM or a group chat opens
//! in the conversation's own side pane, the chat kept on the left. A Pilot thread is a conversation, never a code view
//! (BRAND.md 10), so the pane holds the Page alone: no tabs, no diff, no terminal. An HTML artifact opens in the same
//! pane in a web view wearing the app's look; a build with no web view says it cannot show it, never the outside browser.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window, prelude::FluentBuilder};
use nova_data::serde_json::Value;

use nova_kit::ActiveTheme;

use super::view::ThreadView;

/// The pane's width before it is dragged: room for a Page's reading column.
pub const PANEL_W: f32 = 560.0;

/// The Page open beside the conversation: its thread and key (to send it on), title, blocks and the folder its files
/// sit in.
#[derive(Clone, Debug, PartialEq)]
pub struct PagePanel {
    pub thread_id: i64,
    pub key: String,
    pub title: SharedString,
    pub page: Arc<Value>,
    pub folder: Option<PathBuf>,
    /// An HTML artifact's own markup (`page` is null then): the pane shows it in a web view with the app's tokens.
    pub html: Option<Arc<str>>,
    /// An HTML page shown as its markup (Source) rather than drawn (Page).
    pub source: bool,
}


/// What a chip for artifact `key` of thread `id` does in a conversation: a Page or an HTML page opens beside it,
/// anything else is not this pane's (`None`).
pub enum Beside {
    Page(PagePanel),
}

/// Reads the newest version of artifact `key` in thread `id` (the store) and says where it opens.
pub fn beside(id: i64, key: &str, cx: &App) -> Option<Beside> {
    let api = nova_data::api(cx)?;
    let (a, folder) = {
        let s = api.store.lock().ok()?;
        let a = s
            .artifacts(id)
            .ok()?
            .into_iter()
            .filter(|a| a.key == key)
            .max_by_key(|a| a.version)?;
        let folder = s
            .thread(id)
            .ok()
            .flatten()
            .and_then(|t| t.project)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        (a, folder)
    };
    match a.kind.as_str() {
        "page" => {
            let page: Value = crate::json_from_str(&a.content).ok()?;
            Some(Beside::Page(PagePanel {
                thread_id: id,
                key: a.key,
                title: a.title.into(),
                page: Arc::new(page),
                folder,
                html: None,
                source: false,
            }))
        }
        "html" => Some(Beside::Page(html_panel(id, a.key, a.title, &a.content, folder))),
        _ => None,
    }
}

/// The pane for an HTML artifact: its markup kept as written (the tokens are put in when it is drawn, in the theme of
/// the moment).
pub fn html_panel(id: i64, key: String, title: String, html: &str, folder: Option<PathBuf>) -> PagePanel {
    PagePanel {
        thread_id: id,
        key,
        title: title.into(),
        page: Arc::new(Value::Null),
        folder,
        html: Some(html.into()),
        source: false,
    }
}

/// The canonical page `path` names when its target is itself a regular html page; symlinks are followed only this far,
/// never read under their link's extension.
pub fn canonical_page(path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    (real.is_file() && matches!(super::products::kind_of(&real.to_string_lossy()), Some((_, "Page")))).then_some(real)
}

/// Opens chip `key` (an `artifact/...` chip) of conversation `view` beside it, when it is a Page or a page; `false`
/// leaves the chip to its usual way.
pub fn open(view: &Entity<ThreadView>, key: &str, cx: &mut App) -> bool {
    if let Some(path) = key.strip_prefix("file/") {
        return open_file(view, path, cx);
    }
    let Some(k) = key.strip_prefix("artifact/") else {
        return false;
    };
    let Some(id) = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id) else {
        return false;
    };
    match beside(id, k, cx) {
        Some(Beside::Page(p)) => {
            view.update(cx, |v, cx| v.open_page_panel(p, cx));
            true
        }
        None => false,
    }
}

/// A page file (`file/<path>` chip) side by side with conversation `view`,
/// on every surface, wherever the Pilot wrote it. It is copied into the thread's artifact store as a snapshot,
/// inside or outside the folder, so the web view never reads the file's neighbours. `false`: not a page, no stored
/// thread, no file there, or a file too big for the artifact store (the chip's usual way says so).
pub fn open_file(view: &Entity<ThreadView>, path: &str, cx: &mut App) -> bool {
    if !matches!(super::products::kind_of(path), Some((_, "Page"))) {
        return false;
    }
    let Some(id) = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id) else {
        return false;
    };
    let Some(api) = nova_data::api(cx) else {
        return false;
    };
    let folder = api.store.lock().ok().and_then(|s| s.thread(id).ok().flatten()).and_then(|t| t.worktree.map(|w| w.path).filter(|p| !p.is_empty()).or(t.project)).filter(|p| !p.is_empty()).map(PathBuf::from);
    let key = format!("file/{path}");
    let abs = match super::products::target(&key, folder.as_deref()) {
        super::products::Target::Page(p) | super::products::Target::System(p) => p,
        super::products::Target::Pane(_) if Path::new(path).is_absolute() => PathBuf::from(path),
        _ => return false,
    };
    let Some(real) = canonical_page(&abs) else {
        return false;
    };
    let html = match nova_data::sequence_core::fsx::read_capped(&real, nova_data::sequence_core::artifacts::MAX_BYTES) {
        nova_data::sequence_core::fsx::Capped::Bytes(bytes) => String::from_utf8(bytes).ok().filter(|h| !h.trim().is_empty()),
        _ => None,
    };
    let Some(html) = html else {
        return false;
    };
    let name = real.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let shown = real.to_string_lossy().into_owned();
    let kept = api.store.lock().ok().is_some_and(|s| s.add_artifact(id, &shown, &name, &shown, "html", "html", &html).is_ok());
    let panel = match kept.then(|| beside(id, &shown, cx)).flatten() {
        Some(Beside::Page(p)) => p,
        _ => html_panel(id, key, name, &html, folder),
    };
    view.update(cx, |v, cx| v.open_page_panel(panel, cx));
    true
}

/// The block a dropped file makes: a PDF, an image or a video; `None` for anything else.
pub fn drop_kind(p: &Path) -> Option<&'static str> {
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Some("image"),
        "mp4" | "mov" | "m4v" | "webm" => Some("video"),
        "pdf" => Some("pdf"),
        _ => None,
    }
}

/// Where a dropped file sits for its block: copied into `folder` under its own name (a number added when that name
/// already holds another file), so the Page finds it however the original moves, and named relative to the folder;
/// a file already inside the folder stays where it is. With no folder the block names the file where it is.
fn placed(file: &Path, folder: Option<&Path>) -> std::io::Result<String> {
    let Some(folder) = folder else {
        return Ok(file.to_string_lossy().into_owned());
    };
    if let Ok(rel) = file.strip_prefix(folder) {
        return Ok(rel.to_string_lossy().into_owned());
    }
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let bytes = std::fs::read(file)?;
    for n in 1.. {
        let candidate = if n == 1 { name.clone() } else { format!("{stem} {n}{ext}") };
        let to = folder.join(&candidate);
        match std::fs::read(&to) {
            Ok(there) if there == bytes => return Ok(candidate),
            Ok(_) => continue,
            Err(_) => {
                std::fs::create_dir_all(folder)?;
                std::fs::write(&to, &bytes)?;
                return Ok(candidate);
            }
        }
    }
    unreachable!()
}

/// `page` with each droppable file of `files` added at its end as its block (in drop order); the count added. A file
/// that is no PDF, image or video, or cannot be read, is left out.
pub fn with_dropped(page: &Value, files: &[PathBuf], folder: Option<&Path>) -> (Value, usize) {
    let mut out = page.clone();
    let mut added = 0;
    if let Some(blocks) = out["blocks"].as_array_mut() {
        for f in files {
            let Some(kind) = drop_kind(f) else { continue };
            let Ok(path) = placed(f, folder) else { continue };
            blocks.push(nova_data::serde_json::json!({ "kind": kind, "data": { "path": path } }));
            added += 1;
        }
    }
    (out, added)
}

/// Files dropped on the Page in `host`'s pane go in as blocks and the Page is saved as its next version; the pane
/// shows that version at once. Nothing droppable: says what a Page takes.
pub fn drop_files(host: &Entity<ThreadView>, files: &[PathBuf], cx: &mut App) {
    let Some(panel) = host.read(cx).page_panel.clone().filter(|p| p.html.is_none()) else {
        return;
    };
    let (page, added) = with_dropped(&panel.page, files, panel.folder.as_deref());
    if added == 0 {
        return nova_kit::overlays::toast(nova_kit::overlays::Toast::error("A Page takes PDFs, images and videos"), cx);
    }
    let saved = nova_data::sequence_core::artifacts::check_page(&page).and_then(|_| {
        let api = nova_data::api(cx).ok_or("no store")?;
        let s = api.store.lock().map_err(|e| e.to_string())?;
        s.add_artifact(panel.thread_id, &panel.key, &panel.title, "", "page", "page", &page.to_string())
            .map_err(|e| e.to_string())
    });
    match saved {
        Ok(_) => host.update(cx, |v, cx| {
            if let Some(p) = v.page_panel.as_mut() {
                p.page = Arc::new(page);
            }
            cx.notify();
        }),
        Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(format!("Could not add it to the Page: {e}")), cx),
    }
}

/// The sample Page beside the sample DM (scene 221): the launch report, its media beside it.
pub fn sample() -> PagePanel {
    let page: Value =
        crate::json_from_str(include_str!("../../fixtures/pages/launch-report.json"))
            .expect("the sample page parses");
    let title = page["title"].as_str().unwrap_or_default().to_string();
    PagePanel {
        thread_id: 0,
        key: "launch-report".into(),
        title: title.into(),
        page: Arc::new(page),
        folder: Some(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures")
                .join("pages"),
        ),
        html: None,
        source: false,
    }
}

/// The pane: the Page's title, Send to and a close in its head, then the Page drawn natively at the pane's width.
pub fn pane(
    v: &ThreadView,
    host: &Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> Option<super::side::Pane> {
    let panel = v.page_panel.clone()?;
    // Send to: the Page goes to a Pilot's DM or a group chat as a copy (pages-share-plan slice 4).
    let slot = nova_kit::overlays::AnchorSlot::new();
    let (at, from) = (slot.clone(), panel.thread_id);
    let what = super::send_to::Payload::Artifact {
        from,
        key: panel.key.clone(),
    };
    let send = super::side::head_button(
        "page-panel-send",
        "share",
        super::send_to::LABEL,
        move |window, cx| {
            let Some(rect) = at.rect(cx) else { return };
            super::send_to::open(what.clone(), Some(from), rect, window, cx);
        },
        window,
        cx,
    )
    .child(slot.probe())
    .into_any_element();
    let host_view = host.clone();
    // An HTML page reads as its page or as its markup, one press apart.
    let mode = panel.html.is_some().then(|| {
        let host = host.clone();
        nova_kit::controls::Segmented::view("page-panel-mode", ["Page", "Source"], panel.source as usize)
            .on_change(move |i, _, cx| {
                host.update(cx, |v, cx| {
                    if let Some(p) = v.page_panel.as_mut() {
                        p.source = i == 1;
                    }
                    cx.notify();
                })
            })
            .into_any_element()
    });
    let mut buttons: Vec<gpui::AnyElement> = mode.into_iter().collect();
    if !panel.key.starts_with("file/") {
        buttons.push(send);
    }
    let host = host.clone();
    let head = super::side::head(
        "layout",
        panel.title.clone(),
        None,
        buttons,
        "page-panel-close",
        move |_, cx| host.update(cx, |v, cx| v.close_page_panel(cx)),
        window,
        cx,
    );
    let ctx = crate::pages::surfaces::doc::Ctx {
        folder: panel.folder.clone(),
        st: None,
        chat: None,
    };
    let inner = match panel.html.clone() {
        Some(html) if panel.source => div()
            .debug_selector(|| "page-panel-source".into())
            .size_full()
            .child(crate::pages::surfaces::text_view(&format!("page-source:{}:{}", panel.thread_id, panel.key), &html, "page.html", 12., cx))
            .into_any_element(),
        // The pane slides in on the page's ground; its web view opens once it is in place (`side::sliding`).
        Some(_) if super::side::sliding() => div().debug_selector(|| "page-panel-settling".into()).size_full().bg(cx.theme().bg).into_any_element(),
        Some(html) => web_body(&panel, &html, window, cx),
        None => {
            let doc = crate::pages::surfaces::doc::view(&panel.key, &panel.page, &ctx, cx).into_any_element();
            crate::pages::surfaces::files::after_frame(window, cx);
            doc
        }
    };
    // A PDF, image or video dropped on a Page goes in at its end.
    let (drop_host, html) = (host_view.clone(), panel.html.is_some());
    let over = cx.theme().hover;
    let body = div()
        .id("page-panel")
        .debug_selector(|| "page-panel".into())
        .size_full()
        // The web view is a native child that takes every press over it: it stands clear of the pane's grab strip
        // so the pane stays easy to move.
        .when(html, |d| d.pl(nova_kit::u(super::side::WEB_CLEAR)))
        .when(!html, |d| {
            d.drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(over))
                .on_drop(move |paths: &gpui::ExternalPaths, _, cx| drop_files(&drop_host, paths.paths(), cx))
        })
        .child(inner)
        .into_any_element();
    Some(super::side::Pane { head, body })
}

/// An HTML artifact in the pane's web view. The view lives in this window's keyed state, which a frame that does not
/// draw the pane drops, so leaving the chat or closing the pane takes the native view with it (it never floats over
/// another page). A new version is a new key, so the view reloads; a new theme is the same view, given the new tokens.
#[cfg(feature = "webview")]
fn web_body(panel: &PagePanel, html: &Arc<str>, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    use crate::pages::surfaces::web::{area, Slot};
    use std::cell::RefCell;
    use std::rc::Rc;
    let key = format!("page-web:{}:{}:{}", panel.thread_id, panel.key, html.len());
    let marked = crate::pages::surfaces::nova_css::with_tokens(html, cx.theme());
    let first = marked.clone();
    let slot = window.use_keyed_state(gpui::ElementId::Name(key.clone().into()), cx, move |_, _| {
        Rc::new(RefCell::new(Slot::new(key, nova_surfaces::webview::Source::Html(first))))
    });
    let slot = slot.read(cx).clone();
    // A theme change re-themes the open page in its own web view, once the switch has landed (a fade mixes two themes
    // every frame).
    if !nova_kit::theme::fading(cx) {
        slot.borrow_mut().set_source(nova_surfaces::webview::Source::Html(marked));
    }
    div().debug_selector(|| "page-panel-web".into()).size_full().child(area(slot, window, cx)).into_any_element()
}

/// No web view in this build: the pane says so. A page never falls back to the outside browser.
#[cfg(not(feature = "webview"))]
fn web_body(_panel: &PagePanel, _html: &Arc<str>, _window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    div()
        .debug_selector(|| "page-panel-web".into())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(nova_kit::typeface::label("This build cannot show web pages.", nova_kit::typeface::Role::BODY, t.text3))
        .into_any_element()
}
