//! Later under the board: a collapsed strip ("Later 5") the width of the board; a click opens the parked
//! tickets, each with Start. A queued card dragged onto the strip parks there; a Later row dragged onto the board starts.

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, AppContext, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, Button};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::data::{later, Column};
use super::FactoryState;
use crate::pages::home::ui::{at_x, hover_row, row, view_more_row, LIST_CAP, ROW};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const LATER_DRAG_PAD_X: f32 = 12.;
const LATER_DRAG_H: f32 = 36.;
const LATER_STRIP_PAD_X: f32 = 14.;
const LATER_OPEN_PAD_B: f32 = 4.;

/// A ticket picked up from the board or from Later: the lifted title follows the pointer.
#[derive(Clone)]
pub struct TicketDrag {
    pub id: i64,
    pub title: SharedString,
    /// The board column the card left; None for a row dragged out of Later.
    pub from: Option<Column>,
}

impl Render for TicketDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        card(cx).px(u(LATER_DRAG_PAD_X)).h(u(LATER_DRAG_H)).flex().items_center().shadow_md().child(label(self.title.clone(), ROW, t.text1))
    }
}

/// Draws the card under the pointer while it is dragged.
pub type DragView = fn(&TicketDrag, gpui::Point<gpui::Pixels>, &mut Window, &mut App) -> gpui::Entity<TicketDrag>;

/// The drag a card or a row starts.
pub fn drag(id: i64, title: SharedString, from: Option<Column>) -> (TicketDrag, DragView) {
    (TicketDrag { id, title, from }, |d: &TicketDrag, _, _: &mut Window, cx: &mut App| {
        DRAGGING.with(|x| x.set(Some((d.id, d.from))));
        cx.new(|_| d.clone())
    })
}

thread_local! {
    /// The card in flight, its id and the column it left, so the card under it draws the line where it would land
    /// (plan section 13, M4).
    static DRAGGING: std::cell::Cell<Option<(i64, Option<Column>)>> = const { std::cell::Cell::new(None) };
}

/// The card being dragged now, while a drag is on: its id and the column it left.
pub fn dragging(cx: &App) -> Option<(i64, Option<Column>)> {
    if !cx.has_active_drag() {
        return None;
    }
    DRAGGING.with(|d| d.get())
}

/// Column x of Added by, Priority, Added and Start in the strip (the board's width).
fn cols(w: f32) -> [f32; 4] {
    [w * 0.5, w * 0.67, w * 0.765, w - 110.]
}

pub fn strip(s: &FactoryState, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let rows = later(&s.tickets);
    let open = s.later_open;
    let k = nova_kit::controls::turn_mix("factory-later-turn", open, window, cx);
    let head = hover_row("factory-later-strip", 40., !open, false, window, cx)
        .px(u(LATER_STRIP_PAD_X))
        .gap(u(8.))
        .on_click(move |_, w, cx| super::update(w, cx, |s| s.later_open = !open))
        .debug_selector(|| "factory-later-strip".into())
        .child(nova_kit::icons::turned(icon("chevron-right", 12., t.text2), 90. * k))
        .child(label("Later", Role::META, t.text2))
        .child(label(rows.len().to_string(), Role::META, t.text2));
    let mut c = card(cx)
        .id("factory-later")
        .debug_selector(|| "factory-later".into())
        .w(u(width))
        .overflow_hidden()
        .drag_over::<TicketDrag>(|d, _, _, cx| d.border_color(cx.theme().border_strong))
        .on_drop(|d: &TicketDrag, w, cx| super::dropped(d.id, true, w, cx))
        .child(head);
    if open {
        let [by, prio, added, start] = cols(width);
        if rows.is_empty() {
            c = c.child(row(44., true, &t).child(at_x(14.).child(label("Nothing for later", ROW, t.text2))));
        }
        // Five rows at a time; the rest sit behind a quiet "View N more".
        let more = window.use_keyed_state("factory-later-more", cx, |_, _| false);
        let all_open = *more.read(cx);
        let hidden = rows.len().saturating_sub(LIST_CAP);
        let tail = hidden > 0;
        let n = if tail && !all_open { LIST_CAP } else { rows.len() };
        for (i, tk) in rows.into_iter().take(n).enumerate() {
            let id = tk.id;
            let go = Button::secondary(ElementId::Name(format!("later-start-{id}").into()), "Start").icon("play").on_click(move |_, w, cx| super::act(id, "start", w, cx));
            let who = div().flex().items_center().gap(u(6.)).child(tk.added_by.glyph(14., &t)).child(label(tk.added_by.name(), ROW, t.text1));
            let (d, view) = drag(id, tk.title.clone(), None);
            c = c.child(
                row(44., i + 1 == n && !tail, &t)
                    .id(ElementId::Name(format!("later-row-{id}").into()))
                    .cursor_grab()
                    .on_drag(d, view)
                    .debug_selector(move || format!("later-row-{id}"))
                    .child(at_x(14.).child(label(tk.title.clone(), ROW, t.text1)))
                    .child(at_x(by).child(who))
                    .child(at_x(prio).child(label(tk.priority.word(), Role::META, t.text2)))
                    .child(at_x(added).child(label(tk.added.clone(), Role::META, t.text2)))
                    .child(at_x(start).child(div().debug_selector(move || format!("later-start-{id}")).child(go))),
            );
        }
        if tail {
            c = c.child(view_more_row("factory-later-more", hidden, all_open, &t, move |w, cx| {
                more.update(cx, |o, _| *o = !*o);
                w.refresh();
            }));
        }
    }
    div().when(open, |d| d.pb(u(LATER_OPEN_PAD_B))).min_w(px(0.)).child(c).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::{scene, update, Preset};
    use gpui::{Modifiers, TestAppContext};

    /// T30 (five tickets at a time): eight Later tickets show five rows and a quiet
    /// "View 3 more"; a click shows all eight.
    #[gpui::test]
    fn later_shows_five_tickets_and_view_more_shows_the_rest(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(scene(Preset::Board), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| {
            update(w, cx, |s| {
                let base = s.tickets[0].clone();
                s.tickets.clear();
                for k in 0..8 {
                    let mut t = base.clone();
                    t.id = 200 + k;
                    t.status = super::super::data::Status::Later;
                    s.tickets.push(t);
                }
                s.later_open = true;
            })
        });
        cx.run_until_parked();
        let shown = |cx: &mut gpui::VisualTestContext| (200..208).filter(|id| cx.debug_bounds(Box::leak(format!("later-row-{id}").into_boxed_str())).is_some()).count();
        assert_eq!(shown(cx), 5, "five rows");
        let more = cx.debug_bounds("factory-later-more").expect("View 3 more");
        cx.simulate_click(more.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(shown(cx), 8, "all eight after the click");
    }
}
