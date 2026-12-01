//! History in the Changes tab: the thread's checkpoints (`sequence_core::checkpoint`), its files as each turn found
//! them, newest first. Restore asks once in the row, puts the files back and leaves "Before the last restore" at the
//! top, which is the way to undo it. Like the editors' "restore checkpoint", kept off the chat so a stray click on a
//! message cannot rewrite files.

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, Button, ButtonKind};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_3, sp_4, sp_5};
use nova_kit::{u, ActiveTheme};

use super::widgets::notice;
use super::{update, PaneState};

/// The pill that opens it, and the one that goes back.
pub const OPEN: &str = "History";
pub const BACK: &str = "Changes";
/// What the restore question says.
pub const ASK: &str = "Put the files back?";
/// The row a restore leaves at the top: restoring it undoes the restore.
pub const UNDO: &str = "Before the last restore";

thread_local! {
    static STAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stage the sample pane on its History (scene 201h).
pub fn stage(on: bool) {
    STAGED.with(|c| c.set(on));
}

pub fn staged() -> bool {
    STAGED.with(|c| c.get())
}

/// One checkpoint as the list draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub id: SharedString,
    pub title: SharedString,
    pub when: SharedString,
}

/// What the pane holds while History is used.
#[derive(Default)]
pub struct History {
    pub open: bool,
    /// The last read; `None` until it ends.
    pub rows: Option<Result<Vec<Point>, String>>,
    /// The checkpoint whose row is asking.
    pub ask: Option<SharedString>,
    /// A restore is running: the buttons rest.
    pub busy: bool,
}

/// A checkpoint's title from its stored label (the prompt the turn began with).
pub fn title(stored: &str) -> String {
    match stored {
        nova_data::sequence_core::checkpoint::BEFORE_RESTORE => UNDO.to_string(),
        "" => "Checkpoint".to_string(),
        l => format!("Before \u{201c}{l}\u{201d}"),
    }
}

/// The backend's list (`thread_checkpoints`) as rows.
pub fn points(v: &nova_data::serde_json::Value) -> Vec<Point> {
    v.as_array()
        .map(|all| {
            all.iter()
                .filter_map(|c| {
                    let id = c["id"].as_str()?;
                    Some(Point { id: id.to_string().into(), title: title(c["label"].as_str().unwrap_or("")).into(), when: crate::pages::settings::real::when(c["at"].as_i64().unwrap_or(0)).into() })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The sample thread's checkpoints: its three turns.
pub fn sample_points() -> Vec<Point> {
    [("3", "Keep the name optional", "2m ago"), ("2", "Check the email on submit", "9m ago"), ("1", "Ship the signup form with an email field", "14m ago")]
        .into_iter()
        .map(|(id, l, when)| Point { id: id.into(), title: title(l).into(), when: when.into() })
        .collect()
}

/// Opens or closes History; opening reads the list again.
pub fn toggle(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) {
    let open = !st.read(cx).history.open;
    update(st, window, cx, |s| {
        s.history.open = open;
        s.history.ask = None;
        if s.sample && s.history.rows.is_none() {
            s.history.rows = Some(Ok(sample_points()));
        }
    });
    if open {
        load(st, cx);
    }
}

fn load(st: &Entity<PaneState>, cx: &mut App) {
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    let st = st.clone();
    cx.spawn(async move |cx| {
        let read = nova_data::seq_shell::rt::spawn(async move { api.thread_checkpoints(id).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            st.update(cx, |s, cx| {
                s.history.rows = Some(read.map(|v| points(&v)));
                cx.notify();
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Puts the files back as checkpoint `id` held them. The sample has no files: its list gains the undo row, as the
/// person's does after the read.
fn restore(st: &Entity<PaneState>, id: SharedString, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast, ToastKind};
    let real = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id));
    let Some((api, tid)) = real else {
        st.update(cx, |s, cx| {
            s.history.ask = None;
            if let Some(Ok(rows)) = s.history.rows.as_mut() {
                rows.retain(|p| p.title.as_ref() != UNDO);
                rows.insert(0, Point { id: "undo".into(), title: UNDO.into(), when: "Just now".into() });
            }
            cx.notify();
        });
        toast(Toast::new(ToastKind::Done, "Files put back"), cx);
        return;
    };
    st.update(cx, |s, cx| {
        s.history.busy = true;
        s.history.ask = None;
        cx.notify();
    });
    let st = st.clone();
    cx.spawn(async move |cx| {
        let done = nova_data::seq_shell::rt::spawn(async move { api.thread_restore(tid, id.to_string()).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            st.update(cx, |s, cx| {
                s.history.busy = false;
                cx.notify();
            });
            match done {
                Ok(v) => {
                    let n = v["files"].as_u64().unwrap_or(0);
                    // The toast carries the way back while it shows; the list's top row keeps it after.
                    let mut said = Toast::new(ToastKind::Done, restored_line(n));
                    if let (true, Some(undo)) = (n > 0, v["undo"]["id"].as_str()) {
                        let (st, undo): (Entity<PaneState>, SharedString) = (st.clone(), undo.to_string().into());
                        said = said.action("Undo", None, move |_, cx| restore(&st, undo.clone(), cx));
                    }
                    toast(said, cx);
                    load(&st, cx);
                }
                Err(e) => toast(Toast::error(e), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// What the toast says after a restore.
pub fn restored_line(files: u64) -> String {
    match files {
        0 => "Nothing had changed since then".to_string(),
        1 => "1 file put back".to_string(),
        n => format!("{n} files put back"),
    }
}

/// The list, under the Changes head.
pub fn view(st: &Entity<PaneState>, _window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let (rows, ask, busy) = {
        let h = &st.read(cx).history;
        (h.rows.clone(), h.ask.clone(), h.busy)
    };
    let rows = match rows {
        None => return div().size_full().into_any_element(),
        Some(Err(e)) => return notice(e, cx).into_any_element(),
        // No checkpoints: nothing (it said "No checkpoints yet").
        Some(Ok(r)) if r.is_empty() => return div().size_full().debug_selector(|| "history-empty".into()).into_any_element(),
        Some(Ok(r)) => r,
    };
    let mut list = div().debug_selector(|| "history-list".into()).mx(u(sp_5)).mt(u(sp_4)).flex().flex_col().rounded(u(nova_kit::units::radius::CARD)).border(u(0.5)).border_color(t.border_card);
    for (i, p) in rows.iter().enumerate() {
        let asking = ask.as_ref() == Some(&p.id);
        let right: AnyElement = if asking {
            let (st_no, st_yes, id) = (st.clone(), st.clone(), p.id.clone());
            div()
                .debug_selector(move || format!("history-ask-{i}"))
                .flex_none()
                .flex()
                .items_center()
                .gap(u(sp_3))
                .child(label(ASK, Role::META, t.text2))
                .child(div().debug_selector(move || format!("history-no-{i}")).child(Button::frequent(gpui::ElementId::Name(format!("history-no-{i}").into()), "Cancel", ButtonKind::Secondary).on_click(move |_, w, cx| update(&st_no, w, cx, |s| s.history.ask = None))))
                .child(div().debug_selector(move || format!("history-yes-{i}")).child(Button::frequent(gpui::ElementId::Name(format!("history-yes-{i}").into()), "Restore", ButtonKind::Primary).on_click(move |_, _, cx| restore(&st_yes, id.clone(), cx))))
                .into_any_element()
        } else {
            let (st_ask, id) = (st.clone(), p.id.clone());
            let b = Button::frequent(gpui::ElementId::Name(format!("history-restore-{i}").into()), "Restore", ButtonKind::Secondary);
            let b = if busy { b.disabled() } else { b.on_click(move |_, w, cx| update(&st_ask, w, cx, |s| s.history.ask = Some(id.clone()))) };
            div().debug_selector(move || format!("history-restore-{i}")).flex_none().child(b).into_any_element()
        };
        list = list.child(
            div()
                .id(gpui::ElementId::Name(format!("history-row-{i}").into()))
                .debug_selector(move || format!("history-row-{i}"))
                .px(u(sp_5))
                .py(u(sp_4))
                .flex()
                .items_center()
                .justify_between()
                .gap(u(sp_5))
                .when(i > 0, |d| d.border_t(u(0.5)).border_color(t.hairline))
                .child(card::title_detail(div().overflow_hidden().child(label(p.title.clone(), Role::SECONDARY, t.text1).truncate()), Some(label(p.when.clone(), Role::META, t.text3))).flex_1().min_w_0())
                .child(right),
        );
    }
    div().id("history-scroll").flex_1().min_h(px(0.)).overflow_y_scroll().pb(u(sp_5)).child(list).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkpoint_reads_as_the_turn_it_came_before() {
        assert_eq!(title("Keep the name optional"), "Before \u{201c}Keep the name optional\u{201d}");
        assert_eq!(title(nova_data::sequence_core::checkpoint::BEFORE_RESTORE), UNDO, "the undo row says what it is");
        assert_eq!(title(""), "Checkpoint");
        let v = nova_data::serde_json::json!([{"id": "0000000000002", "at": 2, "label": "b", "commit": "x"}, {"id": "0000000000001", "at": 1, "label": "Before restoring"}, {"at": 0}]);
        let p = points(&v);
        assert_eq!(p.iter().map(|p| (p.id.as_ref(), p.title.as_ref())).collect::<Vec<_>>(), vec![("0000000000002", "Before \u{201c}b\u{201d}"), ("0000000000001", UNDO)], "a row with no id is not a checkpoint");
        assert_eq!((restored_line(0), restored_line(1), restored_line(4)), ("Nothing had changed since then".to_string(), "1 file put back".to_string(), "4 files put back".to_string()));
    }

    /// History opens from the Changes head, lists the turns newest first, asks once in the row before a restore, and
    /// a restore leaves the undo row at the top. Changes brings the diff back.
    #[gpui::test]
    fn history_lists_the_turns_and_a_restore_asks_once(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene_route("changes"), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let click = |sel: &str, vcx: &mut gpui::VisualTestContext| {
            let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        assert!(vcx.debug_bounds("history-list").is_none());
        click("history-open", vcx);
        let n = sample_points().len();
        for i in 0..n {
            let sel: &'static str = Box::leak(format!("history-row-{i}").into_boxed_str());
            assert!(vcx.debug_bounds(sel).is_some(), "turn {i} has its row");
        }
        assert!(vcx.debug_bounds(Box::leak(format!("history-row-{n}").into_boxed_str())).is_none(), "and no row more");
        // The first click only asks; Cancel leaves the list as it was.
        click("history-restore-1", vcx);
        assert!(vcx.debug_bounds("history-ask-1").is_some() && vcx.debug_bounds("history-restore-1").is_none(), "the row asks");
        assert!(vcx.debug_bounds("history-restore-0").is_some(), "the other rows do not");
        let row = vcx.debug_bounds("history-row-1").unwrap();
        let ask = vcx.debug_bounds("history-ask-1").unwrap();
        assert!(ask.right() <= row.right() && ask.left() >= row.left(), "the question stays inside its row");
        click("history-no-1", vcx);
        assert!(vcx.debug_bounds("history-ask-1").is_none() && vcx.debug_bounds(Box::leak(format!("history-row-{n}").into_boxed_str())).is_none());
        click("history-restore-1", vcx);
        click("history-yes-1", vcx);
        assert!(vcx.debug_bounds(Box::leak(format!("history-row-{n}").into_boxed_str())).is_some(), "the undo row joined the list");
        assert!(vcx.debug_bounds("history-ask-1").is_none() && vcx.debug_bounds("history-ask-2").is_none(), "nothing still asks");
        click("history-open", vcx);
        assert!(vcx.debug_bounds("history-list").is_none() && vcx.debug_bounds("history-row-0").is_none() && vcx.debug_bounds("history-open").is_some(), "the changes are back, History still in reach");
    }
}
