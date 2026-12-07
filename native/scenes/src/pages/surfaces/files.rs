//! The Files tab: one viewer per file kind, read from the workspace on disk. Markdown reader
//! (203), image (205), CSV grid (207), JSON tree and raw (208), code editor with the tree (209);
//! PDF, media and slides are in `media`.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, px, AnyElement, App, Div, ElementId, Entity, FontWeight, ImageSource,
    InteractiveElement, IntoElement, ParentElement, RenderImage, StatefulInteractiveElement,
    Styled, StyledText, Window,
};
use nova_data::sequence_core::artifacts::{ThreadOutput, ThreadOutputs};
use nova_kit::controls::{Button, Segmented};
use nova_kit::frame_cache::{Drawer, FrameCache};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_12, sp_16, sp_3, sp_4, sp_5, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};

use super::code::{code_view, editor};
use super::data::{Kind, Workspace};
use super::parse::{self, Block, Inline, Json};
use super::widgets::{notice, role, sub_toolbar, TEXT13};
use super::{media, source, tokens, update, PaneState};

/// The file path field in the sub-toolbar.
const PATH_FIELD_H: f32 = 30.0;
/// The Earlier outputs header row.
const OUTPUT_HEAD_H: f32 = 32.0;
/// A row of the file picker.
const PICKER_ROW_H: f32 = 28.0;
/// The reader's bullet row.
const READER_BULLET_H: f32 = 23.8;
/// A table row, and its header.
const CSV_ROW_H: f32 = 32.0;
/// The file picker list before it scrolls.
const PICKER_MAX_H: f32 = 380.0;

// The preview column's bottom pad.
const BODY_BOTTOM: f32 = 40.;
pub fn view(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (file, sample, folder) = {
        let s = st.read(cx);
        (
            s.file.clone(),
            s.sample,
            s.real.as_ref().is_some_and(|r| r.folder.is_some()),
        )
    };
    if st.read(cx).outputs_list {
        return outputs(st, window, cx);
    }
    if !sample && !folder {
        return nova_kit::controls::empty_state("folder", "No folder", None::<Div>, cx)
            .into_any_element();
    }
    // Nothing open yet: the tree.
    if !sample && file.is_empty() {
        return editor(st, ws, window, cx);
    }
    let kind = Kind::of(&file);
    let viewer = viewer(st, ws, kind, window, cx);
    if kind == Kind::Code {
        return viewer;
    }
    // The person's folder keeps its tree beside the file, to pick the next one.
    if !sample || st.read(cx).beside {
        let editors = st.read(cx).editors.clone();
        let tree = super::code::tree(st, ws, &file, &editors, window, cx);
        return div()
            .size_full()
            .flex()
            .flex_row()
            .child(tree)
            .child(div().flex_1().min_w(px(0.)).h_full().child(viewer))
            .into_any_element();
    }
    // The path in the sub-toolbar opens a list of the workspace's files.
    let open = st.read(cx).picker_open;
    let st2 = st.clone();
    div()
        .relative()
        .size_full()
        .child(viewer)
        .child(
            div()
                .id("file-path")
                .debug_selector(|| "file-path".into())
                .absolute()
                .left(u(10.))
                .top(u(5.))
                .w(u(320.))
                .h(u(PATH_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .cursor_pointer()
                .on_click(move |_, w, cx| {
                    update(&st2, w, cx, |s| {
                        // Each opening reads the workspace afresh.
                        s.picker_open = !s.picker_open;
                        s.picker_files = None;
                    })
                }),
        )
        .when(open, |d| d.child(picker(st, ws, &file, window, cx)))
        .into_any_element()
}

/// What the pane lists in the Files tab (T52): the person's store as last read, the sample's on fixture data.
pub fn outputs_of(st: &Entity<PaneState>, cx: &App) -> Arc<ThreadOutputs> {
    let s = st.read(cx);
    match &s.real {
        Some(r) => r.outputs.clone(),
        None if s.sample => Arc::new(sample_outputs(nova_data::now_ms())),
        None => Default::default(),
    }
}

/// The sample thread's outputs: three here, one from an earlier thread of the project.
pub fn sample_outputs(now: i64) -> ThreadOutputs {
    let o = |id: i64, thread: &str, title: &str, path: &str, by: &str, mins: i64| ThreadOutput {
        artifact_id: id,
        thread_id: 0,
        thread_title: thread.into(),
        key: path.into(),
        title: title.into(),
        path: path.into(),
        kind: "file".into(),
        by: by.into(),
        at: now - mins * 60_000,
    };
    ThreadOutputs {
        here: vec![
            o(
                3,
                "Signup form",
                "Launch plan",
                "docs/launch-plan.md",
                "Lead",
                12,
            ),
            o(
                2,
                "Signup form",
                "Hero image",
                "assets/hero.png",
                "Scout",
                48,
            ),
            o(
                1,
                "Signup form",
                "Launch checklist",
                "research/checklist.csv",
                "Lead",
                180,
            ),
        ],
        earlier: vec![o(
            0,
            "Brand refresh",
            "Brand guide",
            "docs/brand-guide.pdf",
            "Scout",
            60 * 26,
        )],
    }
}

/// The icon of an output: its file's kind, else what it was published as.
pub fn output_glyph(o: &ThreadOutput) -> &'static str {
    use super::tokens::glyph;
    if !o.path.is_empty() {
        return Kind::of(&o.path).glyph();
    }
    match o.kind.as_str() {
        "html" => glyph::SLIDES,
        "page" => "layout",
        "csv" => glyph::SHEET,
        "json" => glyph::JSON,
        "svg" | "image" => glyph::IMAGE,
        _ => glyph::DOC,
    }
}

/// Who made an output, as a name: a Pilot's, or the agent program's ("claude" reads "Claude Code"). A file no run's
/// own write made is credited to no one: it is only in the folder.
pub(crate) fn maker_line(by: &str) -> String {
    if by.is_empty() {
        return "In the folder".into();
    }
    nova_kit::catalog::Provider::parse(by).map_or(by.to_string(), |p| p.name().to_string())
}

/// The Files tab's list (T52): this thread's outputs newest first, each with its kind, name, who made it and when, and
/// an "Earlier threads" fold with the project's other threads' outputs. A row opens the output.
fn outputs(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let all = outputs_of(st, cx);
    let open_earlier = st.read(cx).earlier_open;
    let now = nova_data::now_ms();
    let row = |i: String, o: &ThreadOutput, earlier: bool, window: &mut Window, cx: &mut App| {
        let id = ElementId::Name(i.clone().into());
        let hs = nova_kit::controls::hover_state(id.clone(), window, cx);
        let k = nova_kit::controls::hover_mix(&hs, window, cx);
        let when = crate::pages::home::backend::since(o.at, now);
        let meta = match earlier {
            true => format!("{} in {}, {when}", maker_line(&o.by), o.thread_title),
            false => format!("{}, {when}", maker_line(&o.by)),
        };
        let (st, o2) = (st.clone(), o.clone());
        div()
            .id(id)
            .debug_selector(move || i.clone())
            .h(u(nova_kit::controls::card::TWO_LINE_ROW_H))
            .mx(u(8.))
            .px(u(sp_5))
            .rounded(u(nova_kit::units::radius::ROW))
            .flex()
            .items_center()
            .gap(u(10.))
            .cursor_pointer()
            .bg(nova_kit::controls::mix(t.hover.opacity(0.), t.hover, k))
            .on_hover(nova_kit::controls::row_fade_listener(hs))
            .on_click(move |_, w, cx| open_output(&st, &o2, w, cx))
            .child(
                div()
                    .flex_none()
                    .size(u(16.))
                    .child(icon(output_glyph(o), 16., t.text2)),
            )
            .child(
                nova_kit::controls::card::title_detail(
                    label(o.title.clone(), TEXT13, t.text1)
                        .whitespace_nowrap()
                        .text_ellipsis(),
                    Some(
                        label(meta, Role::META, t.text3)
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    ),
                )
                .flex_1()
                .min_w_0(),
            )
    };
    let mut list = div()
        .id("outputs-list")
        .debug_selector(|| "outputs-list".into())
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .pt(u(sp_3))
        .pb(u(sp_8));
    for (i, o) in all.here.iter().enumerate() {
        list = list.child(row(format!("output-{i}"), o, false, window, cx));
    }
    if !all.earlier.is_empty() {
        let st2 = st.clone();
        list = list.child(
            div()
                .id("outputs-earlier")
                .debug_selector(|| "outputs-earlier".into())
                .mt(u(10.))
                .mx(u(8.))
                .px(u(sp_5))
                .h(u(OUTPUT_HEAD_H))
                .flex()
                .items_center()
                .gap(u(6.))
                .cursor_pointer()
                .on_click(move |_, w, cx| update(&st2, w, cx, |s| s.earlier_open = !s.earlier_open))
                .child(icon(
                    if open_earlier {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    12.,
                    t.text3,
                ))
                .child(label(
                    format!("Earlier threads ({})", all.earlier.len()),
                    Role::META,
                    t.text2,
                )),
        );
        if open_earlier {
            for (i, o) in all.earlier.iter().enumerate() {
                list = list.child(row(format!("output-earlier-{i}"), o, true, window, cx));
            }
        }
    }
    let st3 = st.clone();
    let folder = Button::secondary("outputs-folder", "Folder")
        .on_click(move |_, w, cx| update(&st3, w, cx, |s| s.outputs_list = false));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(sub_toolbar(
            "folder",
            "Outputs",
            Some(folder.into_any_element()),
            cx,
        ))
        .child(div().flex_1().min_h_0().child(list))
        .into_any_element()
}

/// Opens an output: a file of the folder in the Files tab, a published page in the preview, anything else written out and
/// shown in the pane; one from another thread on that thread's pane.
fn open_output(st: &Entity<PaneState>, o: &ThreadOutput, window: &mut Window, cx: &mut App) {
    let here = st
        .read(cx)
        .real
        .as_ref()
        .map(|r| (r.api.clone(), r.thread_id));
    let Some((api, thread)) = here else {
        return update(st, window, cx, |s| s.open_file(o.path.clone().into()));
    };
    // A page the run left in the folder opens in Preview from the disk; any other file in Files.
    if o.artifact_id == 0 {
        let rel = st.read(cx).real.as_ref().and_then(|r| r.folder.clone()).and_then(|f| std::path::Path::new(&o.path).strip_prefix(f).ok().map(|p| p.to_string_lossy().replace('\\', "/")));
        if o.kind == "html" {
            let page = match std::fs::read_to_string(&o.path) {
                Ok(html) => super::real::Page::Html(o.title.clone().into(), html),
                Err(e) => super::real::Page::Failed(o.title.clone().into(), e.to_string()),
            };
            return update(st, window, cx, |s| {
                if let Some(r) = s.real.as_mut() {
                    r.page = Some(page);
                }
                s.tab = super::Tab::Preview;
                s.preview = super::PreviewOf::Desktop;
            });
        }
        let path = rel.unwrap_or_else(|| o.path.clone());
        return update(st, window, cx, |s| s.open_file(path.into()));
    }
    let a = api
        .store
        .lock()
        .ok()
        .and_then(|s| s.artifact(o.artifact_id).ok().flatten());
    let Some(a) = a else {
        return nova_kit::overlays::toast(
            nova_kit::overlays::Toast::error("That output is not in the store any more."),
            cx,
        );
    };
    if o.thread_id == thread && (a.kind == "html" || a.kind == "page") {
        let page = match a.kind.as_str() {
            "page" => super::real::doc_page(a.title.clone().into(), &a.key, &a.content),
            _ => super::real::Page::Html(a.title.clone().into(), a.content.clone()),
        };
        return update(st, window, cx, |s| {
            if let Some(r) = s.real.as_mut() {
                r.page = Some(page);
            }
            s.tab = super::Tab::Preview;
            s.preview = super::PreviewOf::Desktop;
        });
    }
    let path = match a.path.is_empty() {
        false if o.thread_id == thread || std::path::Path::new(&a.path).is_absolute() => {
            a.path.clone()
        }
        _ => {
            use crate::chat::products::{artifact_ext, artifact_file};
            match artifact_file(
                a.thread_id,
                &a.key,
                artifact_ext(&a.kind, &a.language),
                &a.content,
                cx,
            ) {
                Ok(p) => p.to_string_lossy().replace('\\', "/"),
                Err(e) => {
                    return nova_kit::overlays::toast(
                        nova_kit::overlays::Toast::error(e.to_string()),
                        cx,
                    )
                }
            }
        }
    };
    if o.thread_id == thread {
        return update(st, window, cx, |s| s.open_file(path.into()));
    }
    super::go(
        crate::chat::items::artifact_route(o.thread_id, &a.kind, std::path::Path::new(&path)),
        window,
        cx,
    );
}

/// Every file in the workspace, depth first, folders before files.
pub fn all_files(ws: &dyn Workspace) -> Vec<gpui::SharedString> {
    #[cfg(test)]
    WALKS.with(|c| c.set(c.get() + 1));
    let mut out = Vec::new();
    let mut stack: Vec<super::data::Entry> = ws.list("").into_iter().rev().collect();
    while let Some(e) = stack.pop() {
        if out.len() > 2000 {
            break;
        }
        if e.dir {
            stack.extend(ws.list(&e.path).into_iter().rev());
        } else {
            out.push(e.path);
        }
    }
    out
}

/// The workspace's files for the open list: read once when it opens (and again for another workspace), not on every
/// frame it is drawn.
fn picker_files(st: &Entity<PaneState>, ws: &dyn Workspace, cx: &mut App) -> Arc<[gpui::SharedString]> {
    let root = ws.abs("");
    if let Some((r, files)) = &st.read(cx).picker_files {
        if *r == root {
            return files.clone();
        }
    }
    let files: Arc<[gpui::SharedString]> = all_files(ws).into();
    st.update(cx, |s, _| s.picker_files = Some((root, files.clone())));
    files
}

/// The list of the workspace's files under the path: only the rows in view are built.
fn picker(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    current: &str,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let files = picker_files(st, ws, cx);
    let list_h = (files.len() as f32 * PICKER_ROW_H).min(PICKER_MAX_H - 2. * sp_3);
    let (st, current) = (st.clone(), gpui::SharedString::from(current.to_string()));
    let rows = gpui::uniform_list("file-picker-rows", files.len(), move |range, window, cx| {
        let t = cx.theme().clone();
        range
            .map(|i| {
                let path = files[i].clone();
                let (st2, p) = (st.clone(), path.clone());
                let on = path == current;
                super::widgets::hover_box(
                    ElementId::Name(format!("pick-{i}").into()),
                    t.hover,
                    window,
                    cx,
                )
                .debug_selector(move || format!("pick-{i}"))
                .h(u(PICKER_ROW_H))
                .px(u(sp_4))
                .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                .flex()
                .items_center()
                .when(on, |d| d.bg(t.hover))
                .on_click(move |_, w, cx| {
                    let p = p.clone();
                    update(&st2, w, cx, |s| {
                        s.picker_open = false;
                        s.picker_files = None;
                        s.open_file(p)
                    })
                })
                .child(icon(Kind::of(&path).glyph(), 14., t.text2))
                .child(label(path.clone(), TEXT13, t.text1).ml(u(8.)))
            })
            .collect::<Vec<_>>()
    })
    .h(u(list_h));
    let list = div()
        .id("file-picker")
        .debug_selector(|| "file-picker".into())
        .max_h(u(PICKER_MAX_H))
        .p(u(sp_3))
        .flex()
        .flex_col()
        .child(rows);
    nova_kit::controls::popover(cx)
        .absolute()
        .left(u(10.))
        .top(u(38.))
        .w(u(340.))
        .occlude()
        .child(list)
}

fn viewer(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    kind: Kind,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (file, sample) = {
        let s = st.read(cx);
        (s.file.clone(), s.sample)
    };
    match kind {
        Kind::Pdf | Kind::Media if !sample => native(st, ws, &file, kind, window, cx),
        Kind::Slides if !sample => with_toolbar(
            kind.glyph(),
            &file,
            None,
            notice(format!("Cannot show {file}"), cx),
            cx,
        ),
        Kind::Code => editor(st, ws, window, cx),
        Kind::Markdown => markdown(st, ws, &file, cx),
        Kind::Image => image(ws, &file, window, cx),
        Kind::Csv => csv(ws, &file, cx),
        Kind::Json => json(st, ws, &file, window, cx),
        Kind::Pdf => media::pdf(st, ws, &file, window, cx),
        Kind::Media => media::player(st, ws, &file, window, cx),
        Kind::Model => with_toolbar(kind.glyph(), &file, None, super::model::view(st, ws, &file, window, cx), cx),
        Kind::Slides => media::slides(st, &file, window, cx),
        Kind::Page => page(st, ws, &file, window, cx),
        Kind::Text if !sample && is_binary(ws, &file) => other(ws, &file, cx),
        Kind::Text => text(st, ws, &file, cx),
    }
}

/// The person's PDF or media file in the platform's own viewer: the lazy webview, opened as the file shows.
fn native(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    file: &str,
    kind: Kind,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let s = tokens(cx);
    #[cfg(feature = "webview")]
    {
        let key = format!("{}:{file}", if kind == Kind::Pdf { "pdf" } else { "video" });
        if let Some(slot) = super::web::slot(st, &key, cx) {
            return with_toolbar(
                kind.glyph(),
                file,
                None,
                super::web::area(slot, window, cx),
                cx,
            );
        }
        if let Some(p) = ws.abs(file) {
            let st = st.clone();
            cx.defer(move |cx| {
                super::web::open(&st, key, nova_surfaces::webview::Source::file(&p), cx)
            });
            return with_toolbar(kind.glyph(), file, None, div().size_full().bg(s.well), cx);
        }
    }
    let _ = (st, ws, &window);
    with_toolbar(
        kind.glyph(),
        file,
        None,
        notice(format!("Cannot show {file}"), cx).bg(s.well),
        cx,
    )
}

/// A web page or SVG (`Kind::Page`): drawn by the platform's web view from its file, so its relative links, styles and
/// images load as in a browser; "Source" shows its markup. Without a web view (tests, a build without it) the source.
fn page(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    file: &str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let source = st.read(cx).page_source;
    let st2 = st.clone();
    let seg = Segmented::view("page-mode", ["Page", "Source"], source as usize)
        .on_change(move |i, w, cx| update(&st2, w, cx, |s| s.page_source = i == 1))
        .into_any_element();
    if !source {
        #[cfg(feature = "webview")]
        {
            let key = format!("page:{file}");
            if let Some(slot) = super::web::slot(st, &key, cx) {
                let body = div()
                    .size_full()
                    .debug_selector(|| "page-view".into())
                    .child(super::web::area(slot, window, cx));
                return with_toolbar(Kind::Page.glyph(), file, Some(seg), body, cx);
            }
            if let Some(p) = ws.abs(file) {
                let st = st.clone();
                cx.defer(move |cx| {
                    super::web::open(&st, key, nova_surfaces::webview::Source::file(&p), cx)
                });
                return with_toolbar(
                    Kind::Page.glyph(),
                    file,
                    Some(seg),
                    div().size_full().bg(gpui::white()),
                    cx,
                );
            }
        }
    }
    let _ = &window;
    with_toolbar(
        Kind::Page.glyph(),
        file,
        Some(seg),
        lines(st, ws, file, "page-source", cx),
        cx,
    )
}

/// The file's lines: the sample's laid out whole, the person's a screen at a time.
fn lines(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    file: &str,
    id: &'static str,
    cx: &App,
) -> AnyElement {
    if !st.read(cx).sample {
        return match ws
            .abs(file)
            .ok_or_else(|| format!("Cannot read {file}"))
            .and_then(|p| source::load(&p, file))
        {
            Ok(doc) => source::view(&format!("{id}:{file}"), doc, 9., cx),
            Err(e) => notice(e, cx).into_any_element(),
        };
    }
    match read_text(ws, file) {
        Ok(text) => scroll(id)
            .pt(u(sp_5))
            .child(code_view(id, &text, cx))
            .into_any_element(),
        Err(e) => notice(e, cx).into_any_element(),
    }
}

/// A Markdown file's blocks, parsed once and kept while its size and time on disk stay the same (the Read view read
/// and parsed the whole file on every frame).
fn md_doc(ws: &dyn Workspace, file: &str) -> Result<Arc<Vec<Block>>, String> {
    type Cache = HashMap<std::path::PathBuf, (Option<std::time::SystemTime>, u64, Arc<Vec<Block>>)>;
    thread_local! {
        static CACHE: std::cell::RefCell<Cache> = Default::default();
    }
    let Some(path) = ws.abs(file) else {
        return read_text(ws, file).map(|text| Arc::new(parse::markdown(&text)));
    };
    let meta = std::fs::metadata(&path).map_err(|e| format!("Cannot read {file}: {e}"))?;
    let stamp = (meta.modified().ok(), meta.len());
    if let Some(d) = CACHE.with(|c| c.borrow().get(&path).filter(|v| (v.0, v.1) == stamp).map(|v| v.2.clone())) {
        return Ok(d);
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("Cannot read {file}: {e}"))?;
    let doc = Arc::new(parse::markdown(&String::from_utf8_lossy(&bytes)));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 16 {
            c.clear();
        }
        c.insert(path, (stamp.0, stamp.1, doc.clone()));
    });
    Ok(doc)
}

fn read_text(ws: &dyn Workspace, file: &str) -> Result<String, String> {
    ws.read(file)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .map_err(|e| format!("Cannot read {file}: {e}"))
}

fn with_toolbar(
    glyph: &'static str,
    file: &str,
    right: Option<AnyElement>,
    body: impl IntoElement,
    cx: &App,
) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(sub_toolbar(glyph, file.to_string(), right, cx))
        .child(div().flex_1().min_h(px(0.)).relative().child(body))
        .into_any_element()
}

fn scroll(id: &'static str) -> gpui::Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll()
}

// ---------------------------------------------------------------------------------------------
// Markdown (203): padding 33, H1 24/600, H2 17/600, body 14.5 text-2 on 24 px lines, bold leads
// text-1, inline code on `--code-inline` mono 13 radius 4.

/// A markdown file's body reads at the message role, its size and its line (Reason's 14 / 20; was 15 on 24).
const MD_BODY: f32 = Role::MESSAGE.size;

fn markdown(st: &Entity<PaneState>, ws: &dyn Workspace, file: &str, cx: &mut App) -> AnyElement {
    let source = st.read(cx).md_source;
    let st2 = st.clone();
    let seg = Segmented::view("md-mode", ["Read", "Source"], source as usize)
        .on_change(move |i, w, cx| update(&st2, w, cx, |s| s.md_source = i == 1))
        .into_any_element();
    let body: AnyElement = match md_doc(ws, file) {
        _ if source => lines(st, ws, file, "md-source", cx),
        Err(e) => notice(e, cx).into_any_element(),
        Ok(blocks) => scroll("md-read")
            .debug_selector(|| "md-read".into())
            .child(reader(&blocks, cx))
            .into_any_element(),
    };
    with_toolbar(Kind::Markdown.glyph(), file, Some(seg), body, cx)
}

/// Inline runs as text runs: Inter for prose (strong in 600 text-1), the mono face on the
/// `--code-inline` fill for code; `color` is the block's text colour.
fn inline_runs(runs: &[Inline], weight: FontWeight, color: gpui::Hsla, cx: &App) -> StyledText {
    use nova_kit::typeface::{ui_features, MONO, UI};
    let t = cx.theme();
    let s = tokens(cx);
    let font = |family: &'static str, weight: FontWeight| gpui::Font {
        family: family.into(),
        features: if family == UI {
            ui_features()
        } else {
            Default::default()
        },
        fallbacks: None,
        weight,
        style: gpui::FontStyle::Normal,
    };
    let mut text = String::new();
    let mut out = Vec::new();
    for r in runs {
        let start = text.len();
        let (f, c, bg) = match r {
            Inline::Text(x) => {
                text.push_str(x);
                (font(UI, weight), color, None)
            }
            Inline::Strong(x) => {
                text.push_str(x);
                (font(UI, FontWeight::SEMIBOLD), t.text1, None)
            }
            Inline::Code(x) => {
                // Thin spaces pad the code fill a little on each side.
                text.push('\u{2009}');
                text.push_str(x);
                text.push('\u{2009}');
                (font(MONO, FontWeight::NORMAL), t.text1, Some(s.code_inline))
            }
        };
        out.push(gpui::TextRun {
            len: text.len() - start,
            font: f,
            color: c,
            background_color: bg,
            underline: None,
            strikethrough: None,
            font_size: None,
        });
    }
    StyledText::new(text).with_runs(out)
}

fn reader(blocks: &[Block], cx: &App) -> Div {
    md_blocks("md-read", blocks, cx)
        .pl(u(sp_16))
        .pr(u(sp_16))
        .pt(u(sp_12))
        .pb(u(BODY_BOTTOM))
}

/// Markdown blocks laid out as the reader lays them, with no padding of their own (a Page's text block uses it too).
pub(super) fn md_blocks(key: &str, blocks: &[Block], cx: &App) -> Div {
    use nova_kit::selectable::selectable;
    let t = cx.theme();
    let mut col = div().flex().flex_col();
    let mut prev: Option<&Block> = None;
    for (i, b) in blocks.iter().enumerate() {
        // Each block's words select for Copy.
        let sel = |part: usize| format!("{key}:{i}:{part}");
        let gap = match (prev, b) {
            (None, _) => 0.0,
            (Some(_), Block::Heading(..)) => 20.0,
            (Some(Block::Heading(1, _)), _) => 9.0,
            (Some(Block::Heading(..)), _) => 5.0,
            _ => 10.0,
        };
        let el: AnyElement = match b {
            Block::Heading(level, runs) => {
                // A heading takes BRAND 5's sizes: display 26 for the title, the page title's 17 under it, each on its line.
                let size = if *level == 1 { 26.0 } else { 17.0 };
                let lh = nova_kit::typeface::line_of(Role { size, ..Role::PAGE_TITLE });
                div()
                    .text_size(u(size))
                    .line_height(u(lh))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text1)
                    .child(selectable(sel(0), inline_runs(runs, FontWeight::SEMIBOLD, t.text1, cx)))
                    .into_any_element()
            }
            Block::Paragraph(runs) => div()
                .text_size(u(MD_BODY))
                .line_height(u(nova_kit::typeface::line_of(Role::MESSAGE)))
                .text_color(t.text2)
                .child(selectable(sel(0), inline_runs(runs, FontWeight::NORMAL, t.text2, cx)))
                .into_any_element(),
            Block::Bullets(items) => {
                let mut list = div().flex().flex_col();
                for (j, item) in items.iter().enumerate() {
                    list = list.child(
                        div()
                            .flex()
                            .flex_row()
                            .child(
                                div()
                                    .w(u(27.))
                                    .h(u(READER_BULLET_H))
                                    .flex()
                                    .items_center()
                                    .pl(u(sp_4))
                                    .child(div().size(u(5.)).rounded_full().bg(t.text1)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(u(MD_BODY))
                                    .line_height(u(nova_kit::typeface::line_of(Role::MESSAGE)))
                                    .text_color(t.text2)
                                    .child(selectable(sel(j), inline_runs(item, FontWeight::NORMAL, t.text2, cx))),
                            ),
                    );
                }
                list.into_any_element()
            }
            Block::Code(code) => div()
                .rounded(u(nova_kit::units::radius::CARD))
                .bg(tokens(cx).code_inline)
                .p(u(sp_6))
                .text_size(u(nova_kit::typeface::Role::CODE.size))
                .line_height(u(22.))
                .font_family(nova_kit::typeface::MONO)
                .text_color(t.text1)
                .child(selectable(sel(0), StyledText::new(code.trim_end().to_string())))
                .into_any_element(),
        };
        col = col.child(div().mt(u(gap)).child(el));
        prev = Some(b);
    }
    col
}

// ---------------------------------------------------------------------------------------------
// Image (205): the image at its 2x size centred on the well, radius 6; fits the pane.

/// Decoded images kept beyond those drawn now; what a frame draws is never evicted ([`nova_kit::frame_cache`]).
const DECODED_BYTES: usize = 64 << 20;

thread_local! {
    static DECODED: std::cell::RefCell<FrameCache<std::path::PathBuf, Option<Arc<RenderImage>>>> = std::cell::RefCell::new(FrameCache::new(DECODED_BYTES));
}

/// An image file decoded once, kept while the view `by` draws it (and beyond, within [`DECODED_BYTES`]).
pub(super) fn decoded(path: &std::path::Path, by: Drawer) -> Option<Arc<RenderImage>> {
    let make = || {
        let mut rgba = crate::pictures::open(path)?.to_rgba8();
        // GPUI's RenderImage is BGRA.
        for p in rgba.pixels_mut() {
            p.0.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
    };
    nova_kit::frame_cache::read(&DECODED, path.to_path_buf(), by, make, |r| r.clone())
}

/// An image file as a GPUI image source plus its size in CSS px (2x assets: pixels / 2), for the view `by` draws.
pub fn picture(ws: &dyn Workspace, file: &str, by: Drawer) -> Option<(ImageSource, f32, f32)> {
    let path = ws.abs(file)?;
    let r = decoded(&path, by)?;
    let sz = r.size(0);
    Some((
        ImageSource::Render(r),
        sz.width.0 as f32 / 2.0,
        sz.height.0 as f32 / 2.0,
    ))
}

fn image(ws: &dyn Workspace, file: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let s = tokens(cx);
    let pic = picture(ws, file, Drawer::new(window, cx));
    let body: AnyElement = match pic {
        Some((src, w, h)) => div()
            .size_full()
            .bg(s.well)
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(src)
                    .w(u(w))
                    .h(u(h))
                    .max_w(gpui::relative(0.9))
                    .rounded(u(6.)),
            )
            .into_any_element(),
        None => notice(format!("Cannot show {file}"), cx)
            .bg(s.well)
            .into_any_element(),
    };
    let annotate = Button::secondary("image-annotate", "Annotate")
        .icon("pencil")
        .into_any_element();
    with_toolbar(Kind::Image.glyph(), file, Some(annotate), body, cx)
}

// ---------------------------------------------------------------------------------------------
// CSV (207): a grid 16 from the pane edges, header row 32 on `--table-head`, rows 32, row
// numbers 36 wide, hairline rules, numbers right-aligned.

fn csv(ws: &dyn Workspace, file: &str, cx: &mut App) -> AnyElement {
    let open = Button::secondary("csv-sheet", "Open as sheet")
        .icon("table")
        .into_any_element();
    let rows = match read_text(ws, file) {
        Ok(text) => parse::csv(&text),
        Err(e) => return with_toolbar(Kind::Csv.glyph(), file, Some(open), notice(e, cx), cx),
    };
    let Some((head, body)) = rows.split_first() else {
        return with_toolbar(
            Kind::Csv.glyph(),
            file,
            Some(open),
            notice("Empty file", cx),
            cx,
        );
    };
    let grid = grid("csv-table", head, body, true, cx);
    let body = scroll("csv-grid")
        .px(u(sp_8))
        .pt(u(sp_8))
        .pb(u(sp_12))
        .child(grid);
    with_toolbar(Kind::Csv.glyph(), file, Some(open), body, cx)
}

/// A sheet: a numbered header row and up to 2,000 rows, numeric columns right-aligned, hairlines between cells. A CSV's
/// last column (its notes) reads quieter (`quiet_last`); a JSON table's columns are all data. Each cell's words select
/// for Copy, as the runs `<id>:h:<column>` and `<id>:<row>:<column>`.
fn grid(id: &str, head: &[String], body: &[Vec<String>], quiet_last: bool, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let ncols = head.len();
    let last = if quiet_last { ncols.saturating_sub(1) } else { usize::MAX };
    let numeric: Vec<bool> = (0..ncols)
        .map(|c| {
            body.iter()
                .all(|r| r.get(c).map(|v| parse::numeric(v)).unwrap_or(true))
        })
        .collect();
    let cell = |text: String, row: Option<usize>, c: usize| {
        let is_head = row.is_none();
        let right = numeric[c] && !is_head;
        let key = match row {
            Some(i) => format!("{id}:{i}:{c}"),
            None => format!("{id}:h:{c}"),
        };
        let color = if is_head || c == last {
            t.text3
        } else {
            t.text1
        };
        let r = if is_head {
            TEXT13
        } else if c == last {
            role(12.5, FontWeight::NORMAL, false)
        } else {
            role(13.5, FontWeight::NORMAL, false)
        };
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .px(u(sp_7))
            .flex()
            .items_center()
            .when(right, |d| d.justify_end())
            .border_l(u(1.))
            .border_color(t.hairline)
            .overflow_hidden()
            // The words stay inside their cell (cut at its edge, as before), the selectable run with them.
            .child(
                nova_kit::typeface::styled(r, color)
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .child(nova_kit::selectable::selectable(key, StyledText::new(text)).w_full().overflow_hidden()),
            )
    };
    let num = |text: String| {
        div()
            .flex_none()
            .w(u(36.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(label(text, TEXT13, t.text3))
    };
    let mut grid = div()
        .flex()
        .flex_col()
        .border(u(1.))
        .border_color(t.hairline);
    let mut hr = div()
        .flex()
        .flex_row()
        .h(u(CSV_ROW_H))
        .bg(s.table_head)
        .child(num(String::new()));
    for (c, h) in head.iter().enumerate() {
        hr = hr.child(cell(h.clone(), None, c));
    }
    grid = grid.child(hr);
    // A sheet lays out every row: a long one shows its first rows.
    for (i, r) in body.iter().take(2000).enumerate() {
        let mut row = div()
            .flex()
            .flex_row()
            .h(u(CSV_ROW_H))
            .border_t(u(1.))
            .border_color(t.hairline)
            .child(num((i + 1).to_string()));
        for c in 0..ncols {
            row = row.child(cell(r.get(c).cloned().unwrap_or_default(), Some(i), c));
        }
        grid = grid.child(row);
    }
    grid
}

// ---------------------------------------------------------------------------------------------
// JSON (208): Tree shows the document pretty-printed (small objects of scalars on one line, as
// written) with a fold toggle on every container line; Raw shows the file as it is.

/// The table a JSON document reads as, when it is a list of records: a top-level array of objects, or an object whose
/// only field holds them (`{"items": [...]}`). The columns are the records' keys in first-seen order (at most 12);
/// a nested value shows inline. `None` for any other shape.
pub fn json_table(doc: &Json) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let records = match doc {
        Json::Arr(v) => v,
        // An envelope (`{"items": [...]}`) only: a config that holds a list among its settings stays a document.
        Json::Obj(fields) => match fields.as_slice() {
            [(_, Json::Arr(v))] => v,
            _ => return None,
        },
        _ => return None,
    };
    if records.is_empty() || !records.iter().all(|r| matches!(r, Json::Obj(_))) {
        return None;
    }
    let mut head: Vec<String> = Vec::new();
    for r in records {
        if let Json::Obj(f) = r {
            for (k, _) in f {
                if head.len() < 12 && !head.contains(k) {
                    head.push(k.clone());
                }
            }
        }
    }
    let cell = |j: &Json| match j {
        Json::Str(s) => s.clone(),
        Json::Null => String::new(),
        other => inline(other),
    };
    let rows = records
        .iter()
        .map(|r| {
            let Json::Obj(f) = r else { unreachable!() };
            head.iter().map(|k| f.iter().find(|(x, _)| x == k).map(|(_, j)| cell(j)).unwrap_or_default()).collect()
        })
        .collect();
    Some((head, rows))
}

/// One printed line: indent, text, and the path of the container it opens (foldable).
#[derive(Clone, Debug, PartialEq)]
pub struct JsonLine {
    pub indent: usize,
    pub text: String,
    pub opens: Option<String>,
}

fn scalar(j: &Json) -> bool {
    !matches!(j, Json::Arr(_) | Json::Obj(_))
}

fn inline(j: &Json) -> String {
    match j {
        Json::Obj(v) if v.is_empty() => "{}".into(),
        Json::Arr(v) if v.is_empty() => "[]".into(),
        Json::Obj(v) => format!(
            "{{ {} }}",
            v.iter()
                .map(|(k, x)| format!("\"{k}\": {}", inline(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Json::Arr(v) => format!("[{}]", v.iter().map(inline).collect::<Vec<_>>().join(", ")),
        other => other.summary(),
    }
}

/// Pretty-prints `j`: containers whose children are all scalars and fit in 60 columns stay on
/// one line; `folded` paths print as one line with their size.
pub fn json_lines(j: &Json, folded: &std::collections::HashSet<String>) -> Vec<JsonLine> {
    fn walk(
        key: Option<&str>,
        j: &Json,
        path: String,
        indent: usize,
        comma: bool,
        folded: &std::collections::HashSet<String>,
        out: &mut Vec<JsonLine>,
    ) {
        let prefix = key.map(|k| format!("\"{k}\": ")).unwrap_or_default();
        let tail = if comma { "," } else { "" };
        let children = j.children();
        let one_line = inline(j);
        if scalar(j)
            || (children.iter().all(|(_, c)| scalar(c))
                && one_line.len() + prefix.len() + indent * 2 <= 60
                && !children.is_empty())
            || children.is_empty()
        {
            out.push(JsonLine {
                indent,
                text: format!("{prefix}{one_line}{tail}"),
                opens: None,
            });
            return;
        }
        let (open, close) = if matches!(j, Json::Arr(_)) {
            ("[", "]")
        } else {
            ("{", "}")
        };
        if folded.contains(&path) {
            let n = children.len();
            let what = if matches!(j, Json::Arr(_)) {
                "items"
            } else {
                "keys"
            };
            out.push(JsonLine {
                indent,
                text: format!("{prefix}{open} {n} {what} {close}{tail}"),
                opens: Some(path),
            });
            return;
        }
        out.push(JsonLine {
            indent,
            text: format!("{prefix}{open}"),
            opens: Some(path.clone()),
        });
        let n = children.len();
        for (i, (k, c)) in children.into_iter().enumerate() {
            let key = if matches!(j, Json::Obj(_)) {
                Some(k.as_str())
            } else {
                None
            };
            walk(
                key,
                c,
                format!("{path}/{k}"),
                indent + 1,
                i + 1 < n,
                folded,
                out,
            );
        }
        out.push(JsonLine {
            indent,
            text: format!("{close}{tail}"),
            opens: None,
        });
    }
    let mut out = Vec::new();
    walk(None, j, String::new(), 0, false, folded, &mut out);
    out
}

fn json(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    file: &str,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let (raw, folded) = {
        let s = st.read(cx);
        (s.json_raw, s.json_folded.clone())
    };
    let tree = st.read(cx).json_tree;
    let text = match read_text(ws, file) {
        Ok(t) => t,
        Err(e) => return with_toolbar(Kind::Json.glyph(), file, None, notice(e, cx), cx),
    };
    // The tree parses the whole document on every frame: a large one shows as written.
    let big = !st.read(cx).sample && text.len() > 1 << 20;
    let raw = raw || big;
    // Data reads as a table in the pane. A list of records (or an object holding one) opens as a Table,
    // its keys the columns; Tree and Raw stay one click away.
    let table = if big { None } else { parse::json(&text).ok().and_then(|d| json_table(&d)) };
    let st2 = st.clone();
    let seg = match table {
        Some(_) => Segmented::view("json-mode", ["Table", "Tree", "Raw"], if raw { 2 } else if tree { 1 } else { 0 })
            .on_change(move |i, w, cx| update(&st2, w, cx, |s| (s.json_tree, s.json_raw) = (i == 1, i == 2))),
        None => Segmented::view("json-mode", ["Tree", "Raw"], raw as usize).on_change(move |i, w, cx| update(&st2, w, cx, |s| s.json_raw = i == 1)),
    }
    .into_any_element();
    let body: AnyElement = if raw {
        lines(st, ws, file, "json-raw", cx)
    } else if let (Some((head, rows)), false) = (&table, tree) {
        let grid = grid("json-table", head, rows, false, cx).debug_selector(|| "json-table".into());
        scroll("json-table-scroll").px(u(sp_8)).pt(u(sp_8)).pb(u(sp_12)).child(grid).into_any_element()
    } else {
        match parse::json(&text) {
            Err(e) => notice(format!("Not valid JSON: {e}"), cx).into_any_element(),
            Ok(doc) => {
                // Each gutter row is one line of the run beside it, at the run's own line height (the text size scales it).
                let row_h = u(nova_kit::typeface::line_px(super::widgets::MONO13));
                // The text is one run that selects across its lines, as Raw's does; the gutter beside it holds the line
                // numbers and the fold toggles, so a drag over the words selects and never folds.
                let lines: Vec<JsonLine> = json_lines(&doc, &folded).into_iter().take(5000).collect();
                let text = lines
                    .iter()
                    .map(|l| super::widgets::expand_tabs(&format!("{}{}", "  ".repeat(l.indent), l.text)))
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut col = div().debug_selector(|| "json-gutter".into()).flex().flex_col().w_full();
                for (i, l) in lines.into_iter().enumerate() {
                    let row = div().relative().h(row_h).w_full().child(
                        div()
                            .absolute()
                            .left_0()
                            .w(u(36.))
                            .h(row_h)
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(label((i + 1).to_string(), super::widgets::MONO13, t.text3)),
                    );
                    let row = match l.opens {
                        Some(path) => {
                            let st3 = st.clone();
                            let is_folded = folded.contains(&path);
                            let hs = nova_kit::controls::hover_state(
                                ElementId::Name(format!("json-fold-{i}").into()),
                                window,
                                cx,
                            );
                            let h = nova_kit::controls::hover_mix(&hs, window, cx);
                            row.id(ElementId::Name(format!("json-row-{i}").into()))
                                .on_hover(nova_kit::controls::row_fade_listener(hs))
                                .child(
                                    div()
                                        .id(ElementId::Name(format!("json-fold-hit-{i}").into()))
                                        .absolute()
                                        .left_0()
                                        .w(u(52.))
                                        .h(row_h)
                                        .cursor_pointer()
                                        .on_click(move |_, w, cx| {
                                            let p = path.clone();
                                            update(&st3, w, cx, |s| {
                                                if !s.json_folded.remove(&p) {
                                                    s.json_folded.insert(p);
                                                }
                                            })
                                        }),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(u(40.))
                                        .top_0()
                                        .h(row_h)
                                        .flex()
                                        .items_center()
                                        .opacity(if is_folded { 1.0 } else { h })
                                        .child(icon(
                                            if is_folded {
                                                "chevron-right"
                                            } else {
                                                "chevron-down"
                                            },
                                            10.,
                                            t.text3,
                                        )),
                                )
                                .into_any_element()
                        }
                        None => row.into_any_element(),
                    };
                    col = col.child(row);
                }
                let code = nova_kit::typeface::styled(super::widgets::MONO13, t.text1)
                    .child(nova_kit::selectable::selectable(format!("json-tree:{file}"), StyledText::new(text)));
                scroll("json-tree")
                    .pt(u(sp_5))
                    .child(div().relative().w_full().child(col).child(div().absolute().top_0().left(u(52.)).child(code)))
                    .into_any_element()
            }
        }
    };
    with_toolbar(Kind::Json.glyph(), file, Some(seg), body, cx)
}

// ---------------------------------------------------------------------------------------------

fn text(st: &Entity<PaneState>, ws: &dyn Workspace, file: &str, cx: &mut App) -> AnyElement {
    let body = lines(st, ws, file, "text-view", cx);
    with_toolbar(Kind::Text.glyph(), file, None, body, cx)
}

/// A file with a NUL in its first 8 KB: nothing here can show it as text.
fn is_binary(ws: &dyn Workspace, file: &str) -> bool {
    use std::io::Read;
    let Some(mut f) = ws.abs(file).and_then(|p| std::fs::File::open(p).ok()) else {
        return false;
    };
    let mut head = [0u8; 8192];
    let n = f.read(&mut head).unwrap_or(0);
    head[..n].contains(&0)
}

/// "12 KB": a file's size as people read it.
fn size_text(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", b / 1024),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// A file the pane cannot draw: its name, its size and an Open pill that hands it to the system.
fn other(ws: &dyn Workspace, file: &str, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let path = ws.abs(file);
    let size = path
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| size_text(m.len()))
        .unwrap_or_default();
    let open = Button::secondary_pill("file-open-button", "Open").on_click(move |_, _, cx| {
        if let Some(p) = path.as_ref() {
            cx.open_with_system(p);
        }
    });
    let body = div()
        .id("file-other")
        .debug_selector(|| "file-other".into())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(u(nova_kit::controls::card::DETAIL_GAP))
        .child(icon(Kind::Text.glyph(), 24., t.text3))
        .child(label(
            super::data::file_name(file).to_string(),
            TEXT13,
            t.text1,
        ))
        .child(label(size, Role::META, t.text3))
        .child(
            div()
                .mt(u(6.))
                .debug_selector(|| "file-open".into())
                .child(open),
        );
    with_toolbar(Kind::Text.glyph(), file, None, body, cx)
}

#[cfg(test)]
pub(crate) fn rev307c_held(p: &std::path::Path) -> bool {
    DECODED.with_borrow(|c| c.get(p).is_some())
}

#[cfg(test)]
pub(crate) fn decoded_held(p: &std::path::Path) -> Option<Arc<RenderImage>> {
    DECODED.with_borrow(|c| c.get(p).cloned().flatten())
}

#[cfg(test)]
pub(crate) fn decoded_len() -> usize {
    DECODED.with_borrow(FrameCache::len)
}

/// How many images [`decoded`] has read from disk, and what the decoded ones hold (tests).
#[cfg(test)]
pub(crate) fn decodes() -> usize {
    DECODED.with_borrow(FrameCache::made)
}

#[cfg(test)]
pub(crate) fn set_decoded_budget(bytes: usize) {
    DECODED.with_borrow_mut(|c| c.set_budget(bytes));
}

#[cfg(test)]
thread_local! {
    /// Tests: how many times [`all_files`] walked a workspace.
    static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The open file picker walked the whole workspace (up to 2,000 files) on every frame it was drawn. It walks once
    /// when it opens; a reopen walks again, so a file made meanwhile shows.
    #[gpui::test]
    fn the_open_file_picker_walks_the_workspace_once(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene_route("file/docs/launch-plan.md");
        let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let click = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        let frames = |vcx: &mut gpui::VisualTestContext| {
            WALKS.with(|c| c.set(0));
            for _ in 0..10 {
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                });
            }
            WALKS.with(std::cell::Cell::get)
        };
        WALKS.with(|c| c.set(0));
        click(vcx, "file-path");
        assert!(vcx.debug_bounds("file-picker").is_some() && vcx.debug_bounds("pick-0").is_some(), "control: the list is open");
        assert!(WALKS.with(std::cell::Cell::get) > 0, "control: opening it reads the workspace");
        assert_eq!(frames(vcx), 0, "ten more frames of the open list walk nothing");
        click(vcx, "file-path");
        assert!(vcx.debug_bounds("file-picker").is_none(), "closed");
        WALKS.with(|c| c.set(0));
        click(vcx, "file-path");
        assert!(WALKS.with(std::cell::Cell::get) > 0, "opened again, it reads the workspace afresh");
    }

    #[test]
    fn json_tree_prints_like_the_fixture_file_and_folds() {
        let ws = super::super::data::DiskWorkspace::fixture();
        let text = String::from_utf8(ws.read("config/site.json").unwrap()).unwrap();
        let doc = parse::json(&text).unwrap();
        let lines: Vec<String> = json_lines(&doc, &Default::default())
            .iter()
            .map(|l| format!("{}{}", "  ".repeat(l.indent), l.text))
            .collect();
        let file: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines, file,
            "the tree prints the fixture exactly as written"
        );
        let folded: std::collections::HashSet<String> =
            ["/pages".to_string()].into_iter().collect();
        let f = json_lines(&doc, &folded);
        assert_eq!(f[1].text, "\"pages\": [ 3 items ],");
        assert_eq!(f.len(), 5);
        assert_eq!(f[1].opens.as_deref(), Some("/pages"));
    }

    /// The Read view read and parsed the whole file again on every
    /// frame. A Markdown file is parsed once and kept while it is unchanged on disk; a change is read again.
    #[test]
    fn a_markdown_file_is_parsed_once_until_it_changes() {
        let dir = std::env::temp_dir().join(format!("md-once-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("brief.md"), "# Launch Brief\n\nThe idea.\n").unwrap();
        let ws = super::super::data::DiskWorkspace::folder(&dir);
        let first = md_doc(&ws, "brief.md").expect("it reads");
        assert!(matches!(first.first(), Some(Block::Heading(1, _))), "{first:?}");
        assert!(Arc::ptr_eq(&first, &md_doc(&ws, "brief.md").unwrap()), "parsed once");
        std::fs::write(dir.join("brief.md"), "# Launch Brief\n\nThe idea, longer now.\n\n## Next\n").unwrap();
        let again = md_doc(&ws, "brief.md").unwrap();
        assert!(!Arc::ptr_eq(&first, &again) && again.len() > first.len(), "read again once it changed: {again:?}");
        assert!(md_doc(&ws, "gone.md").is_err(), "control: a missing file says so");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drag from `from` to `to` in the window, drawn between each step as a person's would be.
    fn drag(vcx: &mut gpui::VisualTestContext, from: gpui::Point<gpui::Pixels>, to: gpui::Point<gpui::Pixels>) -> Option<String> {
        vcx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.update(|_, cx| nova_kit::selectable::selected_text(cx))
    }

    /// A JSON file's Table and Tree (the views it opens on) selected nothing; only Raw did. Each
    /// cell of the Table selects for Copy, and the Tree's text selects across its lines as Raw's does.
    #[gpui::test]
    fn a_json_files_table_and_tree_select_for_copy(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::selectable::bind_keys(cx);
        });
        let route = super::super::scene_route("file/data/launches.json");
        let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("json-table").is_some(), "control: the file opens on its Table");
        let cell = vcx.debug_bounds("sel:json-table:0:0").expect("a cell of the Table is a selectable run");
        let y = cell.center().y;
        let picked = drag(vcx, gpui::point(cell.left() + gpui::px(1.), y), gpui::point(cell.right() - gpui::px(1.), y)).expect("the drag selected the cell's words");
        assert!(picked.starts_with("Signup"), "the cell's own words: {picked:?}");

        let tree = vcx.debug_bounds("json-mode-seg1").expect("Tree in the toolbar").center();
        vcx.simulate_click(tree, gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let run = vcx.debug_bounds("sel:json-tree:data/launches.json").expect("the Tree's text is a selectable run");
        let row = nova_kit::u(nova_kit::typeface::line_px(super::super::widgets::MONO13));
        let (from, to) = (gpui::point(run.left() + gpui::px(1.), run.top() + row / 2.), gpui::point(run.left() + gpui::px(200.), run.top() + row * 2.5));
        let picked = drag(vcx, from, to).expect("the drag selected the Tree's words");
        assert!(picked.starts_with("[\n  {\n") && picked.contains("\"page\""), "across the lines: {picked:?}");
    }

    /// The Tree's line numbers bunched up at the top under a zoom: the gutter's rows were sized in raw pixels while
    /// the text beside them was zoomed. Each gutter row is one line of the text at any zoom.
    #[gpui::test]
    fn a_json_trees_gutter_keeps_to_its_lines_at_any_zoom(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        nova_kit::units::set_zoom(2.0);
        let route = super::super::scene_route("file/config/site.json");
        let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(2800.), gpui::px(1800.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let run = vcx.debug_bounds("sel:json-tree:config/site.json").expect("the Tree's text");
        let gutter = vcx.debug_bounds("json-gutter").expect("the Tree's gutter");
        nova_kit::units::set_zoom(1.0);
        assert!((gutter.size.height - run.size.height).abs() < gpui::px(1.), "gutter {gutter:?} beside text {run:?}");
    }

    /// Ticket 1059: data.rs lists .jpg as an image, so the codec set must decode it (8x8 px, 4x4 CSS px).
    #[gpui::test]
    fn picture_decodes_a_jpeg(cx: &mut gpui::TestAppContext) {
        struct Pic(Option<(f32, f32)>);
        impl gpui::Render for Pic {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let ws = super::super::data::DiskWorkspace::new(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("fixtures")
                        .join("codecs"),
                );
                self.0 = picture(&ws, "photo.jpg", Drawer::new(window, cx)).map(|(_, w, h)| (w, h));
                gpui::div()
            }
        }
        let (v, vcx) = cx.add_window_view(|_, _| Pic(None));
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(v.read_with(vcx, |p, _| p.0), Some((4.0, 4.0)), "photo.jpg decodes");
    }
}
