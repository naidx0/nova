//! Where a coding thread came from (BRAND 10, after T3 Code's thread head): the computer it runs on, the channel that
//! started it, its branch and where it stands (the chat under it names who works). One quiet line over the chat column; the channel is
//! the way back to it. A thread lists in the sidebar's Threads, never under its channel, so this line carries the link.

use gpui::{div, prelude::FluentBuilder, App, Div, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::units::{sp_11, sp_3, sp_8};
use nova_kit::typeface::clip_line;
use nova_kit::{icon, label, u, ActiveTheme, Role};
use nova_shell::{Kind, SessionStatus};

/// The line's height over the chat column.
pub const H: f32 = 32.0;
/// Where the line starts (round 2, Nov 22: "span the full chat column, model at the left edge"): the model's hover fill
/// on the column's left edge, its logo a fill's padding in. It started on the chat box's text, 22 in.
pub const LINE_X: f32 = sp_3;
/// Where the line ends: the branch's words on the column's right edge.
pub const LINE_END: f32 = 0.0;
/// The room between the line's items: generous, not bunched.
pub const GAP: f32 = sp_8;
/// Review 6 (owner, Nov 20 2026: "check it at different window sizes and set min sizes so things do not break"): when
/// the line is short of room, the place's name ("This computer", the default) gives way first, down to its icon; then
/// the branch, then the channel, down to these widths, each ending in an ellipsis. The model never shrinks.
pub const FROM_MIN: f32 = 72.0;
pub const BRANCH_MIN: f32 = 72.0;
/// How much faster than the channel and the branch the place's name gives way (a flex shrink factor, not a size).
const PLACE_GIVES_WAY: f32 = 1000.0;
/// The branch gives way before the channel: a branch name is often long, the channel is the way back.
const BRANCH_GIVES_WAY: f32 = 10.0;
/// The place's icon, which stays when its name gives way.
const PLACE_ICON: f32 = 14.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    /// Here (`Kind::Code`) or on a cloud computer (`Kind::Cloud`).
    pub kind: Kind,
    /// The channel the thread hangs under, only when it really is under one: its route key and its name.
    pub from: Option<(SharedString, SharedString)>,
    /// The folder (workspace) the thread runs in: its name and its full path.
    pub folder: Option<(SharedString, SharedString)>,
    pub branch: Option<SharedString>,
    pub status: Option<SessionStatus>,
    /// Where it writes (the strip's workspace): `Some(true)` its own worktree, `Some(false)` the folder itself, `None`
    /// a folder that is not a git repository.
    pub worktree: Option<bool>,
    /// The folder's project tile, when it is a project.
    pub tile: Option<nova_kit::project_tile::ProjectTile>,
}

impl Origin {
    /// The reference thread (201): started from # site-launch, on this computer.
    pub fn sample() -> Origin {
        Origin {
            kind: Kind::Code,
            from: Some(("site-launch".into(), "site-launch".into())),
            folder: Some(("site".into(), "~/code/site".into())),
            branch: Some("feat/signup-form".into()),
            status: Some(SessionStatus::Working),
            worktree: Some(true),
            tile: None,
        }
    }

    /// Where it runs, in words.
    pub fn place(&self) -> &'static str {
        match self.kind {
            Kind::Cloud => "Cloud computer",
            _ => "This computer",
        }
    }
}

/// The line: place, channel, branch, state; the branch gives way first in a narrow column. A part the thread has no fact for is not drawn.
pub fn line(o: &Origin, window: &mut Window, cx: &mut App) -> Div {
    line_with(None, Some(o), None, false, window, cx)
}

/// The place as a control (after T3 Code's environment picker): the linked computer the next message runs on
/// (`name`; `None` is this computer) and the menu a press opens from the place's own rect.
pub struct Place {
    pub name: Option<SharedString>,
    pub slot: nova_kit::overlays::AnchorSlot,
    pub open: std::rc::Rc<dyn Fn(nova_kit::overlays::Rect, &mut Window, &mut App)>,
}

/// The line under a coding thread's chat box: the model first (owner, Nov 19 review 5), then where the thread runs.
/// `narrow`: beside an open pane the place is its icon alone (a laptop or a cloud), so the branch keeps its room.
pub fn line_with(model: Option<gpui::AnyElement>, o: Option<&Origin>, place: Option<Place>, narrow: bool, window: &mut Window, cx: &mut App) -> Div {
    let _ = window;
    let t = cx.theme().clone();
    let mut d = div()
        .debug_selector(|| "origin-line".into())
        .flex_none()
        .w_full()
        .h(u(H))
        // Owner, Nov 19 review 4: under the chat box it starts on the chat box's own text, not centred in the column. Its
        // end only keeps the hover fill off the edge, so the channel and the branch have the room (review 6).
        .pl(u(LINE_X))
        .pr(u(LINE_END))
        .flex()
        .items_center()
        .gap(u(GAP))
        .overflow_hidden()
        .children(model);
    let Some(o) = o else { return d };
    // Another computer's name reads a step stronger than "This computer": it is a choice the person made.
    let away = place.as_ref().and_then(|p| p.name.clone());
    let ink = if away.is_some() { t.text2 } else { t.text3 };
    // Beside an open pane this computer is its icon alone; another computer is always named, since it is not the default.
    let named = !narrow || away.is_some();
    let other = away.is_some() || o.kind == Kind::Cloud;
    let name: SharedString = away.unwrap_or_else(|| o.place().into());
    // Max, Nov 22: the place is the folder the thread runs in (its icon and name, the full path on hover), not "This
    // computer"; another computer, a choice the person made, is still named before it. No folder and no other
    // computer: nothing.
    if o.folder.is_none() && !other {
        return finish(d, o, &t);
    }
    let _ = named;
    let mut shown = part("origin-place").flex_shrink(PLACE_GIVES_WAY).min_w(u(PLACE_ICON));
    if other {
        shown = shown
            .child(icon(if o.kind == Kind::Cloud { "cloud" } else { "laptop" }, PLACE_ICON, ink))
            .child(clip_line(label(name, Role::CAPTION, ink), 0.).w_auto().flex_shrink(1.).min_w_0().debug_selector(|| "origin-place-name".into()));
    }
    if let Some((folder, path)) = o.folder.clone() {
        shown = shown
            .child(icon("folder", PLACE_ICON, t.text3))
            .child(clip_line(label(folder, Role::CAPTION, t.text3), 0.).w_auto().flex_shrink(1.).min_w_0().debug_selector(|| "origin-folder".into()));
        let _ = path;
    }
    let tip: Option<SharedString> = o.folder.as_ref().map(|f| f.1.clone());
    let shown = shown.id("origin-place-tip").when_some(tip, |d, tip| d.tooltip(nova_kit::overlays::Tooltip::text(tip)));
    d = match place {
        None => d.child(shown),
        Some(p) => {
            let (hover, slot, open) = (t.hover, p.slot.clone(), p.open.clone());
            d.child(
                shown
                    .relative()
                    .min_w(u(PLACE_ICON + 2.0 * sp_3))
                    .h(u(sp_11))
                    .px(u(sp_3))
                    .mx(u(-sp_3))
                    .rounded(u(nova_kit::units::radius::BUTTON))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(move |_, w, cx| {
                        if let Some(r) = slot.rect(cx) {
                            open(r, w, cx)
                        }
                    })
                    .child(p.slot.probe()),
            )
        }
    };
    finish(d, o, &t)
}

fn part(sel: &'static str) -> Div {
    div().flex_none().flex().items_center().gap(u(6.)).debug_selector(move || sel.into())
}

/// The line's right end: the channel it hangs under and its branch.
fn finish(mut d: Div, o: &Origin, t: &nova_kit::theme::Theme) -> Div {
    // Max, Nov 22: "the row under the chat box is bunched together ... use the whole width". The line's two ends: what
    // runs it at the left, the branch at the right; the split takes only spare room, so in a narrow column (beside a
    // pane) the branch keeps its name.
    d = d.child(div().debug_selector(|| "origin-split".into()).flex_1().min_w_0());
    // The line is the project, the computer and the branch, nothing else (new-thread plan): the channel a thread came
    // from is in the header's pill, so a bare "#" here was noise.
    if let Some(b) = o.branch.clone() {
        d = d.child(
            div()
                .debug_selector(|| "origin-branch".into())
                .flex_initial()
                .flex_shrink(BRANCH_GIVES_WAY)
                .min_w(u(BRANCH_MIN))
                .flex()
                .items_center()
                .gap(u(6.))
                .child(icon("git-branch", 14., t.text3))
                .child(clip_line(label(b, Role::MONO_META, t.text3), 0.).w_auto().flex_shrink(1.).min_w_0()),
        );
    }
    // Owner, Nov 19 review 4: "Working, we don't actually need under at all. Working is inside the actual
    // conversation." The line says where the thread runs; the state reads in the chat and on its sidebar row.
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_says_where_it_runs_and_only_what_it_knows() {
        assert_eq!(Origin::sample().place(), "This computer");
        assert_eq!(Origin { kind: Kind::Cloud, ..Default::default() }.place(), "Cloud computer");
        let bare = Origin::default();
        assert!(bare.from.is_none() && bare.branch.is_none() && bare.status.is_none(), "nothing invented");
    }
}
