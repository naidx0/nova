//! COMPONENTS G "Changes list and diff" (201) and "File tree and editor" (209): mono 13 code on
//! 22 px rows, gutter numbers text-3 ending 36 from the left, code at 52, no syntax colours.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{hover_mix, hover_state, Button, ButtonKind, PillSize};
use nova_kit::icons::icon;
use nova_kit::typeface::label;
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_3, sp_4, sp_5, sp_6, sp_7, sp_8};

use super::data::{file_name, Kind, Workspace};
use super::widgets::{code_row, crow, hover_box, notice, TEXT12, MONO12, MONO13, TEXT14};
use super::{changes_of, source, tokens, update, PaneState};

/// A changed file row, and its stats slot.
const CHANGE_ROW_H: f32 = 30.0;
/// The "no line changes" notice.
const EMPTY_DIFF_H: f32 = 120.0;
/// A hunk header row.
const HUNK_HEAD_H: f32 = 26.0;
/// The "more lines" row at the end of a long diff.
const MORE_LINES_H: f32 = 32.0;
/// The editor tab bar.
const EDITOR_TABS_H: f32 = 37.0;
/// One editor tab.
const EDITOR_TAB_H: f32 = 32.0;
/// A file tree section label.
const TREE_SECTION_H: f32 = 32.0;
/// The gap above the file tree sections.
const TREE_GAP_H: f32 = 5.0;
/// A file tree row, and the show-all row.
const TREE_ROW_H: f32 = 30.0;

/// Gutter: numbers end at 36, code starts at 52 (201, 209).
const NUM_RIGHT: f32 = 36.0;
const CODE_X: f32 = 52.0;
/// The Ship head above the changed files (#1237), and its label's inset, the rows' icon column.
const SHIP_HEAD_H: f32 = 36.0;
const ROW_INSET: f32 = 10.0;
/// The rows one file's diff draws.
const MAX_DIFF_ROWS: usize = 3000;

/// A changed file's Open and Revert (T3 Code's Changes, MIT, T3 Tools Inc.): shown on the hovered or selected row.
/// Revert only asks; the row's Revert in the question is the one press that restores the file.
fn row_actions(st: &Entity<PaneState>, i: usize, path: &SharedString, on: bool, asking: bool, fill: gpui::Hsla, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let bar = div().flex().items_center().gap(u(sp_2));
    if asking {
        let (no, yes, p) = (st.clone(), st.clone(), path.clone());
        // The asking row carries the selected fill itself (below), so the question needs none of its own.
        return bar
            .pl(u(sp_4))
            .debug_selector(move || format!("change-ask-{i}"))
            .child(label(super::revert::ASK, TEXT12, t.text2))
            .child(div().debug_selector(move || format!("change-no-{i}")).child(
                Button::frequent(ElementId::Name(format!("change-no-{i}").into()), "Cancel", ButtonKind::Secondary).size(PillSize::Small).on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    update(&no, w, cx, |s| s.revert_ask = None);
                }),
            ))
            .child(div().debug_selector(move || format!("change-yes-{i}")).child(
                Button::frequent(ElementId::Name(format!("change-yes-{i}").into()), "Revert", ButtonKind::Destructive).size(PillSize::Small).on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    super::revert::confirm(&yes, p.clone(), cx);
                }),
            ))
            .into_any_element();
    }
    let (open, ask, po, pa) = (st.clone(), st.clone(), path.clone(), path.clone());
    // Off the selected row they fade in with the row's own hover (its keyed tween), over the counts on the row's hover
    // fill, so the counts keep their place.
    let h = hover_mix(&hover_state(ElementId::Name(format!("change-{i}").into()), window, cx), window, cx);
    bar.when(!on, |d| d.absolute().right_0().top_0().h_full().pl(u(sp_4)).bg(fill).opacity(h))
        .child(div().debug_selector(move || format!("change-open-{i}")).child(
            Button::icon_only(ElementId::Name(format!("change-open-{i}").into()), "arrow-up-right").on_click(move |_, w, cx| {
                cx.stop_propagation();
                update(&open, w, cx, |s| s.open_file(po.clone()));
            }),
        ))
        .child(div().debug_selector(move || format!("change-revert-{i}")).child(
            Button::icon_only(ElementId::Name(format!("change-revert-{i}").into()), "undo").on_click(move |_, w, cx| {
                cx.stop_propagation();
                update(&ask, w, cx, |s| s.revert_ask = Some(pa.clone()));
            }),
        ))
        .into_any_element()
}

/// Changes in a folder outside Git: what the thread touched, said plainly.
pub const PLAIN_EMPTY: &str = "Not a Git repository. Files changed here since this chat began show here";

/// The Changes head over a folder outside Git.
pub fn plain_head(n: usize) -> String {
    match n {
        1 => "Not a Git repository: 1 file changed".into(),
        n => format!("Not a Git repository: {n} files changed"),
    }
}

/// 201: the changed files, then the selected file's hunk.
pub fn changes(st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    // #1237: a thread in its own worktree ships from here (commit, push, open a pull request). A thread with a folder
    // keeps its History here too: its files as each turn found them.
    let (ships, keeps, on_history, plain) = {
        let p = st.read(cx);
        (p.sample || p.real.as_ref().is_some_and(|r| r.worktree), p.sample || p.real.as_ref().is_some_and(|r| r.folder.is_some()), p.history.open, p.real.as_ref().is_some_and(|r| r.plain))
    };
    let read = changes_of(st, ws, cx);
    let count = read.as_ref().and_then(|r| r.as_ref().ok()).map(|all| all.len());
    let head = (ships || keeps).then(|| {
        let files = match (on_history, count) {
            (true, _) => "Your files as each turn found them".to_string(),
            (_, Some(n)) if plain => plain_head(n),
            (_, Some(1)) => "1 file changed".to_string(),
            (_, Some(n)) => format!("{n} files changed"),
            (_, None) => String::new(),
        };
        let st_h = st.clone();
        let history = head_button("history-open", if on_history { super::history::BACK } else { super::history::OPEN }).icon(if on_history { "chevron-left" } else { "clock" }).on_click(move |_, w, cx| super::history::toggle(&st_h, w, cx));
        div()
            .h(u(SHIP_HEAD_H))
            .w_full()
            .pl(u(ROW_INSET))
            .flex()
            .items_center()
            .justify_between()
            .child(label(files, TEXT12, t.text3))
            .child(div().flex().items_center().gap(u(super::frame::BUTTON_GAP)).when(keeps, |d| d.child(div().debug_selector(|| "history-open".into()).child(history))).when(ships && !on_history, |d| d.child(div().debug_selector(|| "pane-ship".into()).child(ship_button(st.clone(), cx)))))
    });
    let bare_head = |head: Option<Div>| div().flex_none().w_full().pt(u(sp_4)).pb(u(sp_4)).px(u(sp_5)).border_b(u(1.)).border_color(t.hairline).children(head);
    if on_history {
        return div().size_full().flex().flex_col().child(bare_head(head)).child(super::history::view(st, window, cx)).into_any_element();
    }
    let all = match read {
        // The first read is still running.
        None => return div().size_full().into_any_element(),
        Some(Err(e)) => return notice(e, cx).into_any_element(),
        Some(Ok(all)) => all,
    };
    if all.is_empty() {
        // A restore can leave nothing changed: History stays in reach to undo it.
        return match head {
            // Nothing changed: the head alone, or nothing (it said "No changes yet"). A
            // folder outside Git still says what this pane tracks there, as it did.
            Some(h) if keeps => div().size_full().flex().flex_col().child(bare_head(Some(h))).children(plain.then(|| notice(PLAIN_EMPTY, cx))).into_any_element(),
            _ => div().size_full().into_any_element(),
        };
    }
    let sel = {
        let p = st.read(cx);
        p.change_path.as_ref().and_then(|want| all.iter().position(|c| &c.path == want)).unwrap_or(p.change).min(all.len() - 1)
    };
    let asking = st.read(cx).revert_ask.clone();
    let mut list = div().flex_none().w_full().pt(u(sp_4)).pb(u(sp_4)).px(u(sp_5)).flex().flex_col().border_b(u(1.)).border_color(t.hairline);
    list = list.children(head);
    for (i, c) in all.iter().enumerate() {
        let on = i == sel;
        let st2 = st.clone();
        let glyph = if Kind::of(&c.path) == Kind::Code { "code" } else { Kind::of(&c.path).glyph() };
        let row = hover_box(ElementId::Name(format!("change-{i}").into()), s.row_selected, window, cx)
            .relative()
            .h(u(CHANGE_ROW_H))
            .w_full()
            .rounded(u(nova_kit::units::radius::ROW))
            .when(asking.as_ref() == Some(&c.path), |d| d.bg(s.row_selected))
            .when(on, |d| {
                let path = c.path.clone();
                d.bg(s.row_selected).debug_selector(move || format!("change-on-{path}"))
            })
            .on_click(move |_, w, cx| {
                update(&st2, w, cx, |p| {
                    p.change = i;
                    p.change_path = None;
                })
            })
            .child(crow(10., 15., 20.).child(icon(glyph, 14., if on { t.text1 } else { t.text2 })))
            .child(crow(32.5, 15., 20.).child(label(c.path.clone(), MONO13, if on { t.text1 } else { t.text2 })))
            .child(
                div()
                    .absolute()
                    .right(u(10.5))
                    .top_0()
                    .h(u(CHANGE_ROW_H))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .when(c.added > 0, |d| d.child(label(format!("+{}", c.added), MONO12, s.ok_diff)))
                    .when(c.removed > 0, |d| d.child(label(format!("-{}", c.removed), MONO12, s.bad_diff)))
                    .child(row_actions(st, i, &c.path, on, asking.as_ref() == Some(&c.path), s.row_selected, window, cx)),
            );
        list = list.child(row);
    }
    let c = &all[sel];
    let mut diff = div().id("diff-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().pt(u(sp_2));
    if c.hunks.is_empty() {
        diff = diff.child(notice("No line changes to show", cx).h(u(EMPTY_DIFF_H)));
    }
    // A diff is laid out whole: past this many rows the rest is counted, not drawn.
    let mut room = MAX_DIFF_ROWS;
    let style = super::diff_view::style();
    let enter = super::diff_view::entering(style, window, cx);
    for h in &c.hunks {
        // Unified or split, wrapped, words marked, row height: as Settings > Appearance > Diffs chose.
        let lines = super::diff_view::lines(h, style, room, &s, t.text1, t.text3, NUM_RIGHT, CODE_X).pt(u(sp_2)).opacity(enter);
        room = room.saturating_sub(h.lines.len());
        diff = diff
            .child(div().h(u(HUNK_HEAD_H)).w_full().bg(s.hunk).flex().items_center().pl(u(sp_8)).child(label(h.header.clone(), MONO12, t.text3)))
            .child(lines);
        if room == 0 {
            let rest = c.hunks.iter().map(|h| h.lines.len()).sum::<usize>().saturating_sub(MAX_DIFF_ROWS);
            diff = diff.child(div().h(u(MORE_LINES_H)).pl(u(CODE_X)).flex().items_center().child(label(format!("{rest} more lines"), MONO12, t.text3)));
            break;
        }
    }
    div().size_full().flex().flex_col().child(list).child(diff).into_any_element()
}

thread_local! {
    /// The threads with a Ship in flight: their pill is disabled until it ends, so a double click ships once.
    static SHIPPING: std::cell::RefCell<std::collections::HashSet<i64>> = Default::default();
}

/// Audit ui-r3 #14 (BRAND 16, #2234): the area's quiet actions beside its filled Merge, History and Ship, are one look.
/// Walk-r2 lane L (owner, Nov 28: "hyper light grey trap boxes don't look really clean"; Reason's pane actions are bare
/// words): that look is the kit's text button, no fill at rest and the hover fill (was the grey pill).
fn head_button(id: &'static str, text: &'static str) -> Button {
    Button::frequent(id, text, ButtonKind::Text)
}

/// The quiet frequent pill (the pane's one filled pill is Merge); disabled while this thread's Ship runs.
fn ship_button(st: Entity<PaneState>, cx: &App) -> Button {
    let id = st.read(cx).real.as_ref().map(|r| r.thread_id);
    let b = head_button("pane-ship", "Ship");
    match id.is_some_and(|id| SHIPPING.with(|s| s.borrow().contains(&id))) {
        true => b.disabled(),
        false => b.on_click(move |_, _, cx| ship(&st, cx)),
    }
}

/// Ship asks once through the approval card, then commits, pushes the thread's branch and opens a pull request when
/// `gh` is signed in; the toast says which. The sample's pill does nothing.
pub(super) fn ship(st: &Entity<PaneState>, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast};
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    if !SHIPPING.with(|s| s.borrow_mut().insert(id)) {
        return;
    }
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let done = nova_data::seq_shell::rt::spawn(async move { api.worktree_ship(id, None).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        let said = match done {
            Ok(v) => match v["pr"].as_str() {
                Some(url) => Toast::done(format!("Opened {url}")),
                None => Toast::info(v["message"].as_str().unwrap_or("Pushed").to_string()),
            },
            Err(e) => Toast::error(e),
        };
        cx.update(|cx| {
            SHIPPING.with(|s| s.borrow_mut().remove(&id));
            toast(said, cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// A numbered, read-only code view of `text` (editor, raw JSON, Markdown source).
pub fn code_view(id: &str, text: &str, cx: &App) -> Div {
    let t = cx.theme();
    let mut col = div().flex().flex_col().w_full();
    // Cap what one frame lays out; the pane is a viewer, not the editor of record.
    for (i, line) in text.lines().take(5000).enumerate() {
        col = col.child(code_row(i + 1, line, t.text3, t.text1, NUM_RIGHT, CODE_X));
    }
    let _ = id;
    col
}

/// The file the sample holds on the right when its editor is staged split (scene 209s).
pub const SPLIT_RIGHT: &str = "src/signup/SignupForm.tsx";
/// The right side's own head: its file's name and a close.
const SPLIT_HEAD_H: f32 = 32.0;

thread_local! {
    static STAGED_SPLIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stage the sample's editor split in two, or whole.
pub fn stage_split(on: bool) {
    STAGED_SPLIT.with(|c| c.set(on));
}

pub fn staged_split() -> bool {
    STAGED_SPLIT.with(|c| c.get())
}

/// One file's lines in the editor: the person's a screen at a time, the sample's laid out whole. `side` keeps the two
/// halves of a split apart (their scroll positions are their own).
fn file_body(sample: bool, ws: &dyn Workspace, file: &SharedString, side: &'static str, cx: &App) -> AnyElement {
    match (sample, file.is_empty()) {
        (false, true) => div().flex_1().into_any_element(),
        // The person's file: a screen of lines at a time, coloured.
        (false, false) => match ws.abs(file).ok_or_else(|| format!("Cannot read {file}")).and_then(|p| source::load(&p, file)) {
            Ok(doc) => div().flex_1().min_h(px(0.)).child(source::view(&format!("{side}:{file}"), doc, 12., cx)).into_any_element(),
            Err(e) => notice(e, cx).into_any_element(),
        },
        (true, _) => match ws.read(file) {
            Ok(bytes) => div()
                .id(ElementId::Name(format!("{side}-scroll").into()))
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .pt(u(sp_6))
                .child(code_view(side, &String::from_utf8_lossy(&bytes), cx))
                .into_any_element(),
            Err(e) => notice(format!("Cannot read {file}: {e}"), cx).into_any_element(),
        },
    }
}

/// 209: the file tree (229, `--subtoolbar`) beside the editor tabs and the code view.
pub fn editor(st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let (file, editors, dirty, split) = {
        let p = st.read(cx);
        (p.file.clone(), p.editors.clone(), p.dirty.clone(), p.split.clone())
    };
    let tree = tree(st, ws, &file, &editors, window, cx);
    // Editor tabs: 37 tall plus a hairline; the active tab is the content surface.
    let mut bar = div().flex_none().relative().h(u(EDITOR_TABS_H)).w_full().flex().items_end().pl(u(sp_5)).border_b(u(1.)).border_color(t.hairline);
    for (i, path) in editors.iter().enumerate() {
        let active = *path == file;
        let is_dirty = dirty.contains(path);
        let st_open = st.clone();
        let st_close = st.clone();
        let p_open = path.clone();
        let p_close = path.clone();
        let close = div()
            .id(ElementId::Name(format!("editor-close-{i}").into()))
            .size(u(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(nova_kit::units::radius::BUTTON))
            .cursor_pointer()
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                let p = p_close.clone();
                update(&st_close, w, cx, |s| s.close_editor(&p))
            })
            .child(icon("x", 12., t.text1));
        let tab = hover_box(ElementId::Name(format!("editor-tab-{i}").into()), if active { t.bg } else { s.tab_selected }, window, cx)
            .h(u(EDITOR_TAB_H))
            .pl(u(sp_6))
            .pr(u(if active { sp_3 } else { sp_7 }))
            .flex()
            .items_center()
            .rounded_t(u(nova_kit::units::radius::ROW))
            .when(active, |d| d.bg(t.bg))
            .on_click(move |_, w, cx| {
                let p = p_open.clone();
                update(&st_open, w, cx, |s| s.open_file(p))
            })
            .child(icon("code", 12., if active { t.text1 } else { t.text3 }))
            .child(label(file_name(path).to_string(), TEXT14, if active { t.text1 } else { t.text3 }).ml(u(sp_4)))
            .when(active, |d| d.child(div().ml(u(6.)).child(close)))
            .when(is_dirty && !active, |d| d.child(div().ml(u(10.)).size(u(5.)).rounded_full().bg(t.text3)));
        bar = bar.child(tab);
    }
    // Split: the file shown stays on the right while another is picked on the left (the editors' common "split
    // right"); the same button, lit, makes the editor whole again.
    let st_split = st.clone();
    let split_btn = hover_box("editor-split", gpui::transparent_black(), window, cx)
        .debug_selector(|| "editor-split".into())
        .size(u(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(nova_kit::units::radius::BUTTON))
        .when(split.is_some(), |d| d.bg(s.tab_selected))
        .on_click(move |_, w, cx| update(&st_split, w, cx, |s| s.toggle_split()))
        .child(icon("layout", 14., if split.is_some() { t.text1 } else { t.text3 }));
    bar = bar.child(div().absolute().right(u(12.)).top_0().h(u(EDITOR_TABS_H)).flex().items_center().when(!file.is_empty(), |d| d.child(split_btn)));
    let sample = st.read(cx).sample;
    let left = file_body(sample, ws, &file, "editor", cx);
    let body: AnyElement = match &split {
        None => left,
        Some(right) => {
            let st_close = st.clone();
            let close = hover_box("editor-split-close", gpui::transparent_black(), window, cx)
                .debug_selector(|| "editor-split-close".into())
                .size(u(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(nova_kit::units::radius::BUTTON))
                .on_click(move |_, w, cx| update(&st_close, w, cx, |s| s.split = None))
                .child(icon("x", 12., t.text2));
            let head = div()
                .flex_none()
                .h(u(SPLIT_HEAD_H))
                .pl(u(sp_6))
                .pr(u(sp_3))
                .flex()
                .items_center()
                .justify_between()
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(div().flex().items_center().gap(u(sp_4)).child(icon("code", 12., t.text3)).child(label(file_name(right).to_string(), TEXT14, t.text2)))
                .child(close);
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_row()
                .child(div().debug_selector(|| "editor-left".into()).flex_1().min_w(px(0.)).h_full().flex().flex_col().child(left))
                .child(
                    div()
                        .debug_selector(|| "editor-right".into())
                        .flex_1()
                        .min_w(px(0.))
                        .h_full()
                        .flex()
                        .flex_col()
                        .border_l(u(1.))
                        .border_color(t.hairline)
                        .child(head)
                        .child(file_body(sample, ws, right, "editor-right", cx)),
                )
                .into_any_element()
        }
    };
    div()
        .size_full()
        .flex()
        .flex_row()
        .child(tree)
        .child(div().flex_1().min_w(px(0.)).h_full().flex().flex_col().bg(s.pane).child(bar).child(body))
        .into_any_element()
}

/// The tree: "Open" (editor tabs), then the workspace folder; folders toggle, files open.
pub(super) fn tree(st: &Entity<PaneState>, ws: &dyn Workspace, file: &SharedString, editors: &[SharedString], window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let (open_dirs, sample, all) = {
        let p = st.read(cx);
        (p.open_dirs.clone(), p.sample, p.tree_all)
    };
    // The sample marks its code files, as the reference does; the person's tree marks every changed file.
    let changed: Vec<SharedString> = match changes_of(st, ws, cx) {
        Some(Ok(all)) => all.iter().filter(|c| !sample || Kind::of(&c.path) == Kind::Code).map(|c| c.path.clone()).collect(),
        _ => Vec::new(),
    };
    let mut col = div()
        .id("file-tree")
        .debug_selector(|| "file-tree".into())
        .flex_none()
        .w(u(229.))
        .h_full()
        .overflow_y_scroll()
        .bg(s.pane)
        .border_r(u(1.))
        .border_color(t.hairline)
        .px(u(sp_4))
        .pt(u(sp_3))
        .flex()
        .flex_col();
    let section = |text: SharedString| div().h(u(TREE_SECTION_H)).pl(u(sp_5)).flex().items_center().child(label(text, TEXT12, t.text3));
    if !editors.is_empty() {
        col = col.child(section("Open".into()));
    }
    for (i, p) in editors.iter().enumerate() {
        col = col.child(tree_row(st, &format!("open-{i}"), p.clone(), false, 0, false, false, window, cx));
    }
    col = col.child(div().h(u(TREE_GAP_H))).child(section(ws.name()));
    let mut stack: Vec<(SharedString, bool, usize)> = ordered(ws, sample, "").into_iter().rev().map(|e| (e.path, e.dir, 0)).collect();
    let mut n = 0;
    while let Some((path, is_dir, depth)) = stack.pop() {
        n += 1;
        if n > if sample { 400 } else if all { 5000 } else { TREE_CAP } {
            if !sample && !all {
                col = col.child(show_all(st, window, cx));
            }
            break;
        }
        if is_dir {
            let open = open_dirs.contains(&path);
            col = col.child(tree_row(st, &format!("dir-{path}"), path.clone(), true, depth, false, false, window, cx));
            if open {
                for e in ordered(ws, sample, &path).into_iter().rev() {
                    stack.push((e.path, e.dir, depth + 1));
                }
            }
        } else {
            let sel = *file == path;
            let modified = changed.contains(&path);
            col = col.child(tree_row(st, &format!("file-{path}"), path.clone(), false, depth, sel, modified, window, cx));
        }
    }
    col
}

#[allow(clippy::too_many_arguments)]
fn tree_row(st: &Entity<PaneState>, id: &str, path: SharedString, dir: bool, depth: usize, selected: bool, modified: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let st = st.clone();
    let p = path.clone();
    let glyph = if dir { "folder" } else { Kind::of(&path).glyph() };
    let sel = id.to_string();
    let name_sel = format!("{id}-name");
    hover_box(ElementId::Name(id.to_string().into()), s.row_selected, window, cx)
        .debug_selector(move || sel)
        .flex_none()
        .relative()
        .h(u(TREE_ROW_H))
        .w_full()
        .rounded(u(nova_kit::units::radius::ROW))
        .when(selected, |d| d.bg(t.fill))
        .on_click(move |_, w, cx| {
            let p = p.clone();
            update(&st, w, cx, |s| if dir { s.toggle_dir(p) } else { s.open_file(p) })
        })
        // Owner's walk, Nov 28, 38: a long name ran out of the row and under its "M"; it ends in an ellipsis before them.
        .child(
            crow(7.5 + 14.0 * depth as f32, 15., 20.)
                .right(u(if modified { TREE_BADGE_RIGHT } else { 10. }))
                .child(icon(glyph, 14., t.text2).flex_none())
                .child(label(file_name(&path).to_string(), TEXT14, t.text1).ml(u(sp_5)).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().debug_selector(move || name_sel)),
        )
        .when(modified, |d| d.child(div().absolute().right(u(10.)).top_0().h(u(TREE_ROW_H)).flex().items_center().child(label("M", TEXT12, t.text3))))
}

/// Where a changed file's name ends: clear of its "M" at the row's right.
const TREE_BADGE_RIGHT: f32 = 30.0;

/// The entries a folder's tree lists before its "Show all" row.
const TREE_CAP: usize = 500;

/// A folder's children: folders first, then files, each newest change first on the person's folders (the sample's keep
/// the reference's name order). Cached by `(abs_dir, dir_mtime)` so every Coding Pane render does 1 `stat()` per
/// expanded folder instead of `read_dir` + N `metadata()` syscalls.
fn ordered(ws: &dyn Workspace, sample: bool, rel: &str) -> Vec<super::data::Entry> {
    if sample {
        return ws.list(rel);
    }
    type CacheMap = HashMap<std::path::PathBuf, (Option<std::time::SystemTime>, Vec<super::data::Entry>)>;
    thread_local! {
        static DIR_CACHE: std::cell::RefCell<CacheMap> = std::cell::RefCell::new(HashMap::new());
    }
    if let Some(dir) = ws.abs(rel) {
        let mtime = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
        if let Some(hit) = DIR_CACHE.with(|c| c.borrow().get(&dir).filter(|(t, _)| *t == mtime).map(|(_, v)| v.clone())) {
            return hit;
        }
        let mut all = ws.list(rel);
        let at = |e: &super::data::Entry| ws.abs(&e.path).and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
        let times: HashMap<SharedString, Option<std::time::SystemTime>> = all.iter().map(|e| (e.path.clone(), at(e))).collect();
        nova_data::sequence_core::sort::by(&mut all, &|a, b| b.dir.cmp(&a.dir).then_with(|| times[&b.path].cmp(&times[&a.path])));
        DIR_CACHE.with(|c| {
            let mut map = c.borrow_mut();
            if map.len() > 256 {
                map.clear();
            }
            map.insert(dir, (mtime, all.clone()));
        });
        return all;
    }
    ws.list(rel)
}

/// The row that lists every entry after the first 500.
fn show_all(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let st = st.clone();
    hover_box("tree-show-all", s.row_selected, window, cx)
        .debug_selector(|| "tree-show-all".into())
        .flex_none()
        .h(u(TREE_ROW_H))
        .w_full()
        .rounded(u(nova_kit::units::radius::ROW))
        .on_click(move |_, w, cx| update(&st, w, cx, |s| s.tree_all = true))
        .child(crow(7.5, 15., 20.).child(label("Show all", TEXT14, t.text2)))
}

#[cfg(test)]
mod split_tests {
    use super::*;

    /// Audit ui-r3 #14: History and Ship beside Merge are one look, light and dark. Contract change (walk-r2 lane L,
    /// owner Nov 28: no light-grey boxes; Reason's pane actions are bare words): no fill and no line at rest, the hover
    /// fill under the pointer (was the grey pill at rest).
    #[test]
    fn history_and_ship_are_the_grey_pill() {
        for t in [nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark()] {
            for (id, text) in [("history-open", super::super::history::OPEN), ("history-open", super::super::history::BACK), ("pane-ship", "Ship")] {
                let (rest, line) = head_button(id, text).chrome(&t, 0.);
                assert_eq!((rest.a, line), (0.0, None), "{text}: bare at rest");
                assert_eq!(head_button(id, text).chrome(&t, 1.).0, t.hover, "{text}: the hover fill");
            }
        }
    }

    /// Split holds the file shown on the right; picking another tab changes only the left; the right's close, or the
    /// same button, makes the editor whole. The two halves share the width evenly and never overlap.
    #[gpui::test]
    fn two_files_sit_side_by_side_and_close_back_to_one(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene_route("file/src/signup/useSignup.ts"), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("editor-right").is_none(), "one file to begin with");
        let click = |sel: &'static str, vcx: &mut gpui::VisualTestContext| {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        click("editor-split", vcx);
        let (l, r) = (vcx.debug_bounds("editor-left").expect("the left half"), vcx.debug_bounds("editor-right").expect("the right half"));
        assert!(l.right() <= r.left(), "the halves do not overlap");
        assert!((l.size.width - r.size.width).abs() <= gpui::px(2.), "and share the width: {:?} and {:?}", l.size.width, r.size.width);
        // The state under it: the file shown is held on the right, and another file moves the left only.
        let mut p = PaneState::new(Some(super::super::Open::File("src/signup/useSignup.ts".into())));
        p.toggle_split();
        assert_eq!((p.split.as_deref(), p.file.as_ref()), (Some("src/signup/useSignup.ts"), "src/signup/useSignup.ts"));
        p.open_file("src/signup/fields.ts".into());
        assert_eq!((p.split.as_deref(), p.file.as_ref()), (Some("src/signup/useSignup.ts"), "src/signup/fields.ts"), "the right stays, the left moved");
        p.toggle_split();
        assert!(p.split.is_none(), "the same call closes it");
        let mut none = PaneState::with(None, false);
        none.toggle_split();
        assert!(none.split.is_none(), "nothing to split with no file open");
        click("editor-split-close", vcx);
        assert!(vcx.debug_bounds("editor-right").is_none() && vcx.debug_bounds("editor-left").is_none(), "whole again");
        click("editor-split", vcx);
        click("editor-split", vcx);
        assert!(vcx.debug_bounds("editor-right").is_none(), "the same button closes the split");
        // The staged scene opens split, and any other key opens whole.
        let _ = super::super::scene_route("split/src/signup/useSignup.ts");
        assert!(staged_split() && PaneState::new(None).split.as_deref() == Some(SPLIT_RIGHT));
        let _ = super::super::scene_route("changes");
        assert!(!staged_split() && PaneState::new(None).split.is_none());
    }
}
