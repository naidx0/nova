//! The channel's sub-coding threads (J4): compact `Item::Session` rows hang on the tree under the Pilot's reply, and the
//! header count opens the picked one beside the channel. Needs-you work sorts first, then working sessions and ready PRs; the
//! pane carries Open and Stop, never a duplicate row list.

use gpui::{div, px, AnyElement, App, AppContext, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::icons::Mark;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, sp_2, sp_3, sp_4, sp_8, sp_12, sp_16};
use nova_kit::{u, ActiveTheme};
use nova_shell::SessionStatus;

use super::data::Item;
use super::view::ThreadView;

/// One session row in the pane: title above its state, with room for Open and Stop.
/// The most a computer's name takes on a row or a session line; past it the name ends in dots.
pub const ON_MAX_W: f32 = 140.0;
/// Its least: the laptop alone.
pub const ON_MIN_W: f32 = 12.0;
/// It gives way before the prompt field (8) and the title (1).
pub const ON_SHRINK: f32 = 24.0;

/// One session the thread started, as its line in the thread draws it (J3).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Its line's place in the thread's items: the row's key while the session has no stored thread (samples).
    pub ix: usize,
    pub who: Mark,
    pub title: SharedString,
    pub status: Option<SessionStatus>,
    pub files: Option<u32>,
    pub thread: Option<i64>,
    /// The linked computer it runs on; `None` on this one.
    pub on: Option<SharedString>,
    /// When it started (ms); `None` when nothing recorded it.
    pub since: Option<i64>,
}

impl Row {
    /// The key its prompt field is kept under: the session's thread, else its line.
    pub fn key(&self) -> String {
        self.thread.map_or_else(|| format!("i{}", self.ix), |t| format!("t{t}"))
    }
}

/// The sessions a thread's items hold, in the order they started.
pub fn rows(items: &[Item]) -> Vec<Row> {
    items
        .iter()
        .enumerate()
        .filter_map(|(ix, i)| match i {
            Item::Session { who, title, status, files, thread, on, since, .. } => Some(Row { ix, who: *who, title: title.clone(), status: *status, files: *files, thread: *thread, on: on.clone(), since: *since }),
            _ => None,
        })
        .collect()
}

/// A session's `@` handle: its title in lowercase words joined by dashes ("fix-the-signup-form-validation").
pub fn handle(title: &str) -> String {
    title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join("-")
}

/// J5: the thread's sessions as `@` list rows (the Sessions group): the title, its state as the quiet detail, and a
/// pick writes `@handle`.
pub fn mentions(rows: &[Row]) -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    rows.iter()
        .map(|r| Mention {
            name: r.title.clone(),
            hint: "Session".into(),
            face: Face::Mark(r.who),
            provider: "".into(),
            owner: "".into(),
            detail: r.status.map_or("Done", |s| s.word()).into(),
            insert: Some(format!("@{}", handle(&r.title)).into()),
        })
        .collect()
}

/// J5: a draft that opens with a session's `@handle` goes to that session: the row and the rest of the text. The
/// longest handle wins, and the handle must end at a space or the end.
pub fn route<'a>(text: &str, rows: &'a [Row]) -> Option<(&'a Row, String)> {
    let body = text.trim_start().strip_prefix('@')?;
    rows.iter()
        .filter_map(|r| {
            let h = handle(&r.title);
            let rest = body.strip_prefix(h.as_str())?;
            (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| (h.len(), r, rest.trim().to_string()))
        })
        .max_by_key(|(n, ..)| *n)
        .map(|(_, r, rest)| (r, rest))
}


/// The sub-threads pane's width beside the channel, and its title.
pub const PANEL_W: f32 = 420.0;
pub const PANEL_TITLE: &str = "Sub-threads";
/// A sub-thread's mark in the pane's head and its switcher, and the state glyph beside it.
const MARK: f32 = 14.0;
const STATE_GLYPH: f32 = 12.0;
const THREAD_GLYPH: &str = "git-branch";

/// The one mark a coding thread wears (DECISIONS, Sidebar): its project's tile, or its kind's glyph with no project.
fn thread_mark(view: &Entity<ThreadView>, sel: String, cx: &App) -> AnyElement {
    match view.read(cx).origin.as_ref().and_then(|o| o.tile.clone()) {
        Some(tile) => nova_kit::project_tile::tile(sel, &tile, MARK).into_any_element(),
        None => nova_kit::icons::icon(THREAD_GLYPH, MARK, cx.theme().text2).into_any_element(),
    }
}

/// Needs-you sessions first, then working ones, then ready PRs, with everything else last in start order.
fn panel_rank(s: Option<SessionStatus>) -> usize {
    match s {
        Some(SessionStatus::NeedsYou) => 0,
        Some(SessionStatus::Working) => 1,
        Some(SessionStatus::PrReady) => 2,
        _ => 3,
    }
}

/// The row the pane opens when nothing was picked: needs you first, then working, then PR ready.
pub fn preferred(rows: &[Row]) -> Option<Row> {
    let mut rows = rows.to_vec();
    nova_data::sequence_core::sort::by_key(&mut rows, |r| panel_rank(r.status));
    rows.into_iter().next()
}

/// The sample or stored view a session row opens. Sample rows have no stored thread, so their fixture view is kept in
/// the chat store under a key that cannot collide with a real thread.
pub fn child_view(v: &ThreadView, row: &Row, cx: &mut App) -> Option<Entity<ThreadView>> {
    let (key, real) = match row.thread {
        Some(child) => (crate::real::thread_key(child), Some(child)),
        None => (format!("session:{}:{}", v.model.key, row.key()), None),
    };
    if real.is_none() && !super::has_thread(&key, cx) {
        let mut model = super::data::sample_subthread(row);
        model.key = key.clone().into();
        let view = cx.new(|cx| ThreadView::new(model, cx));
        view.update(cx, |v, _| v.turns = true);
        super::store(cx).views.insert(key.clone().into(), view);
    }
    let view = super::thread(&key, cx);
    if !view.read(cx).coding || !view.read(cx).beside {
        // The strip under a sub-thread's box names its branch beside the model, so the model never
        // floats alone. A thread that already knows where it runs keeps that; a stored one reads it once, here.
        let origin = view.read(cx).origin.clone().or_else(|| match real {
            Some(id) => nova_data::api(cx).and_then(|api| crate::pages::surfaces::real::origin_of(&api, id)),
            None => Some(super::data::sample_origin(row)),
        });
        super::coding(&key, origin, true, cx);
    }
    Some(view)
}

/// The channel's sub-coding threads beside it, opened by the header count chip.
pub fn pane(v: &ThreadView, host: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Option<super::side::Pane> {
    if !v.sessions_open {
        return None;
    }
    let mut rows = v.session_rows();
    if rows.is_empty() {
        return None;
    }
    nova_data::sequence_core::sort::by_key(&mut rows, |r| panel_rank(r.status));
    let active = rows
        .iter()
        .position(|r| Some(r.ix) == v.active_session)
        .unwrap_or(0);
    let row = rows.get(active)?.clone();
    let child = child_view(v, &row, cx)?;
    // Its moving words draw with the channel's (`thread_panel::pane`).
    v.stage.adopt(&child.read(cx).stage);
    let t = cx.theme().clone();
    let mut meta = vec![row.status.map_or("Done".into(), |s| s.word().into())];
    meta.push(row.on.clone().unwrap_or_else(|| nova_kit::platform::this_device().into()));
    if let Some(files) = row.files {
        meta.push(nova_shell::sidebar::files_text(files).into());
    }
    let sub: SharedString = meta.join(nova_kit::typeface::SEP).into();

    let mut buttons = Vec::new();
    if matches!(row.status, Some(SessionStatus::Working | SessionStatus::NeedsYou)) {
        let stop_v = host.clone();
        let thread = row.thread;
        buttons.push(super::side::head_button("sessions-stop", "stop", "Stop", move |_, cx| stop_v.update(cx, |v, cx| v.stop_session(thread, cx)), window, cx).into_any_element());
    }
    let open_v = host.downgrade();
    let thread = row.thread;
    buttons.push(super::side::head_button("sessions-open-full", "arrow-up-right", "Open", move |w, cx| super::items::open_link(super::items::Link::Replies(thread), &open_v, w, cx), window, cx).into_any_element());

    // The state is one small glyph after the title; where it runs and what it touched are its tooltip, and the
    // channel's own card already says them.
    let (glyph, ink) = super::details::state_glyph(row.status, &t);
    let state = div()
        .id("sessions-state")
        .debug_selector(|| "sessions-state".into())
        .flex_none()
        .tooltip(nova_kit::overlays::Tooltip::text(sub))
        .child(nova_kit::icons::icon(glyph, STATE_GLYPH, ink))
        .into_any_element();
    let closer = host.clone();
    let head = super::side::titled_head(
        "sessions-head",
        thread_mark(&child, "sessions-head-tile".into(), cx),
        row.title.clone(),
        Some(state),
        buttons,
        "sessions-panel-close",
        move |_, cx| closer.update(cx, |v, cx| v.close_side(super::side::Side::Sessions, cx)),
        window,
        cx,
    );

    // More than one sub-thread: each is its mark and its state, the name on hover. A row of cut titles was a lot to
    // read and said less; the picked one's whole title is the head.
    let switcher = (rows.len() > 1).then(|| {
        let mut strip = div()
            .debug_selector(|| "sessions-switcher".into())
            .flex_none()
            .h(u(sp_16))
            .w_full()
            .px(u(sp_8))
            .flex()
            .items_center()
            .gap(u(sp_2))
            .border_b(hair(0.5))
            .border_color(t.hairline);
        for r in &rows {
            let picked = r.ix == row.ix;
            let host = host.clone();
            let ix = r.ix;
            let key = r.key();
            let fill = if picked { t.selected } else { gpui::transparent_black() };
            let (glyph, ink) = super::details::state_glyph(r.status, &t);
            let tip: SharedString = [r.title.to_string(), r.status.map_or("Done", |s| s.word()).to_string()].join(nova_kit::typeface::SEP).into();
            let mark = match child_view(v, r, cx) {
                Some(view) => thread_mark(&view, format!("sessions-pill-{key}-tile"), cx),
                None => nova_kit::icons::icon(THREAD_GLYPH, MARK, t.text2).into_any_element(),
            };
            strip = strip.child(
                div()
                    .id(gpui::ElementId::Name(format!("sessions-pill-{key}").into()))
                    .debug_selector(move || format!("sessions-pill-{key}"))
                    .flex_none()
                    .h(u(sp_12))
                    .px(u(sp_3))
                    .rounded_full()
                    .bg(fill)
                    .hover(|d| d.bg(t.hover))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(u(sp_3))
                    .tooltip(nova_kit::overlays::Tooltip::text(tip))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        host.update(cx, |v, cx| v.open_session_panel(ix, window, cx));
                    })
                    .child(div().flex_none().child(mark))
                    .child(div().flex_none().child(nova_kit::icons::icon(glyph, STATE_GLYPH, if picked { ink } else { t.text3 }))),
            );
        }
        strip
    });

    let body = div()
        .id("sessions-panel")
        .debug_selector(|| "sessions-panel".into())
        .size_full()
        .flex()
        .flex_col()
        .children(switcher)
        .child(div().flex_1().min_h_0().relative().debug_selector({
            let key = row.key();
            move || format!("sessions-child-{key}")
        }).child(child))
        .into_any_element();
    Some(super::side::Pane { head, body })
}

/// The most urgent state among `rows` and how many sessions are in it (`SessionStatus::ALL` is most urgent first).
pub fn urgent(rows: &[Row]) -> Option<(SessionStatus, usize)> {
    SessionStatus::ALL.iter().find_map(|s| {
        let n = rows.iter().filter(|r| r.status == Some(*s)).count();
        (n > 0).then_some((*s, n))
    })
}

/// The collapsed line's word for `(state, n)`: "1 needs you", "2 working", "1 PR ready".
pub fn urgent_words((s, n): (SessionStatus, usize)) -> String {
    let word = match s {
        SessionStatus::PrReady => "PR ready".to_string(),
        s => s.word().to_lowercase(),
    };
    format!("{n} {word}")
}

/// The linked computer a session runs on: its icon and its name, quiet. A session on this computer says nothing.
pub fn on_computer(name: SharedString, icon: &'static str, sel: String, cx: &App) -> gpui::Div {
    let t = cx.theme();
    div()
        .debug_selector(move || sel)
        .flex_shrink(ON_SHRINK)
        .min_w(u(ON_MIN_W))
        .max_w(u(ON_MAX_W))
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(u(sp_3))
        .child(div().flex_none().child(nova_kit::icons::icon(icon, 12., t.text3)))
        .child(label(name, Role::CAPTION, t.text3).min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis())
}

/// The header's count chip (J4): the session count, 20 tall; a click opens or closes the sub-threads pane.
pub const CHIP_H: f32 = 20.0;
pub fn count_chip(rows: &[Row], view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name("sessions-chip-h".into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .id("sessions-chip")
        .debug_selector(|| "sessions-chip".into())
        .flex_none()
        .h(u(CHIP_H))
        .px(u(sp_4))
        .flex()
        .items_center()
        .gap(u(sp_3))
        .rounded(u(nova_kit::units::radius::CHIP))
        .bg(mix(t.fill, t.hover, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            view.update(cx, |v, cx| v.toggle_sessions(cx))
        })
        .child(label(rows.len().to_string(), Role::CAPTION, t.text2))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(ix: usize, title: &str) -> Row {
        Row { ix, who: Mark::Shipper, title: title.to_string().into(), status: Some(SessionStatus::Working), files: None, thread: Some(ix as i64), on: None, since: None }
    }

    #[test]
    fn a_draft_routes_to_the_session_its_handle_names() {
        assert_eq!(handle("Fix the signup form, now!"), "fix-the-signup-form-now");
        let rows = [row(1, "Fix signup"), row(2, "Fix signup form")];
        let got = route("@fix-signup-form check the email", &rows).map(|(r, t)| (r.ix, t));
        assert_eq!(got, Some((2, "check the email".into())), "the longest handle wins");
        assert_eq!(route("@fix-signup  go", &rows).map(|(r, t)| (r.ix, t)), Some((1, "go".into())));
        assert!(route("@fix-signupx go", &rows).is_none(), "a handle ends at a space");
        assert!(route("fix-signup go", &rows).is_none(), "no @, no route");
        assert!(route("@Shipper go", &rows).is_none(), "a Pilot is not a session");
        let m = mentions(&rows);
        assert_eq!((m[0].hint.as_ref(), m[0].insert.as_deref()), ("Session", Some("@fix-signup")));
    }
}
