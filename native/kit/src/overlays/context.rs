//! Right-click menus and the two small sheets their items open (a confirm before a delete, a name
//! field for Rename), with the platform's own feel: macOS opens a context menu on mouse down,
//! Windows and Linux on mouse up; the menu sits at the pointer and flips or shifts to stay inside
//! the window; arrows, Enter and Escape drive it (the menu overlay), and closing returns focus.

use std::rc::Rc;

use gpui::{
    div, px, size, App, AppContext, Bounds, Entity, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, SharedString, Window,
};

use super::{open, open_menu, Align, Menu, MenuEntry, Overlay, Placement, Rect, Side, Toast};
use crate::controls::{dialog, Button, ButtonKind, TextField};
use crate::typeface::Role;

/// Whether context menus open on the right button's press (macOS) or its release (Windows, Linux).
pub fn opens_on_down() -> bool {
    crate::keys::is_mac()
}

/// Where a context menu opens for a pointer at `at` (window px): its top-left corner just below and
/// right of the pointer, flipped above it near the bottom, shifted in from the right edge.
pub fn anchor_at(at: Point<Pixels>, cx: &mut App) -> Rect {
    super::to_layer(Bounds::new(at, size(px(0.), px(0.))), cx)
}

/// The placement every context menu uses (2 px off the pointer, 8 from the window's edges).
pub const PLACEMENT: Placement = Placement::new(Side::Bottom, Align::Start).gap(2.0).margin(8.0);

/// Opens the context menu `id` at the pointer `at` (window px). Keys, focus return and click-away
/// are the menu overlay's.
pub fn open_at(id: impl Into<SharedString>, at: Point<Pixels>, width: f32, entries: Vec<MenuEntry>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    let anchor = anchor_at(at, cx);
    open_menu(id, anchor, PLACEMENT, width, entries, None, None, window, cx)
}

/// Runs `f` with the pointer position when the person asks an element for its context menu: a
/// right press on macOS, a right release elsewhere. The event stops there, so a row's menu never
/// also opens its section's.
pub trait ContextMenuExt: InteractiveElement + Sized {
    fn on_context_menu(self, f: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        let f = Rc::new(f);
        if opens_on_down() {
            self.on_mouse_down(MouseButton::Right, move |ev, w, cx| {
                cx.stop_propagation();
                f(ev.position, w, cx)
            })
        } else {
            self.on_mouse_up(MouseButton::Right, move |ev, w, cx| {
                cx.stop_propagation();
                f(ev.position, w, cx)
            })
        }
    }
}

impl<E: InteractiveElement> ContextMenuExt for E {}

pub type OnYes = Rc<dyn Fn(&mut Window, &mut App)>;

/// The dialog's close button (UI-RULES 5): the one pop-up shell's ghost x, [`CLOSE_INSET`] from its top right.
pub const CLOSE: f32 = dialog::CLOSE;
pub const CLOSE_INSET: f32 = dialog::CLOSE_INSET;

/// Asks once before something that cannot be undone: the title ("Delete this ticket?"), an
/// optional line, the × and the action (red text when `destructive`); no Cancel, as it holds no form (UI-RULES 5).
/// Enter runs the action, Escape or the × cancels; focus goes back to what had it.
#[allow(clippy::too_many_arguments)] // public sheet API, one positional arg per field
pub fn confirm(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    line: Option<SharedString>,
    action: impl Into<SharedString>,
    destructive: bool,
    on_yes: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    open(confirm_sheet(id, title, line, action, destructive, on_yes), window, cx);
}

/// [`confirm`] over whatever is open, closing nothing: a question asked from inside the Settings sheet leaves the page
/// it was asked on open underneath.
#[allow(clippy::too_many_arguments)]
pub fn confirm_over(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    line: Option<SharedString>,
    action: impl Into<SharedString>,
    destructive: bool,
    on_yes: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    super::open_over(confirm_sheet(id, title, line, action, destructive, on_yes), window, cx);
}

fn confirm_sheet(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    line: Option<SharedString>,
    action: impl Into<SharedString>,
    destructive: bool,
    on_yes: impl Fn(&mut Window, &mut App) + 'static,
) -> Overlay {
    let id: SharedString = id.into();
    let (title, action) = (title.into(), action.into());
    let yes: OnYes = Rc::new(on_yes);
    let (draw_yes, key_yes) = (yes.clone(), yes);
    let ok_id = SharedString::from(format!("{id}-ok"));
    let sheet_id = id.clone();
    Overlay::sheet(id.clone(), 160., dialog::NARROW, move |_, cx| {
        let run = draw_yes.clone();
        let kind = if destructive { ButtonKind::Destructive } else { ButtonKind::Primary };
        let ok = Button::new(ok_id.clone(), kind).label(action.clone()).size(crate::controls::PillSize::Medium).on_click(move |_, w, cx| {
            super::close(w, cx);
            run(w, cx);
        });
        dialog::shell(&sheet_id, title.clone(), line.clone(), div(), dialog::foot(&format!("{sheet_id}-foot"), [], Some((ok_id.to_string(), ok))), cx).into_any_element()
    })
    .on_key(move |ev, w, cx| {
        if ev.keystroke.key == "enter" {
            super::close(w, cx);
            key_yes(w, cx);
            return true;
        }
        false
    })
}

/// What a name field's save returns: `Err` keeps the sheet open and shows why.
pub type OnName = Rc<dyn Fn(&str, &mut Window, &mut App) -> Result<(), String>>;

/// A one-field sheet (Rename, New section): the title, the field filled with `initial` and focused,
/// Cancel and the action. Enter or the action saves through `on_save`; an empty name does nothing.
#[allow(clippy::too_many_arguments)] // public sheet API, one positional arg per field
pub fn prompt(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    initial: impl Into<SharedString>,
    action: impl Into<SharedString>,
    on_save: impl Fn(&str, &mut Window, &mut App) -> Result<(), String> + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextField> {
    let id: SharedString = id.into();
    let (title, action, placeholder, initial) = (title.into(), action.into(), placeholder.into(), initial.into());
    let field = cx.new(|cx| TextField::new(placeholder, Role::BODY, cx).with_text(initial));
    let save: OnName = Rc::new(on_save);
    let submit = {
        let save = save.clone();
        Rc::new(move |text: &str, w: &mut Window, cx: &mut App| {
            let name = text.trim().to_string();
            if name.is_empty() {
                return;
            }
            match save(&name, w, cx) {
                Ok(()) => super::close(w, cx),
                Err(e) => super::toast(Toast::error(e), cx),
            }
            w.refresh();
        })
    };
    {
        let submit = submit.clone();
        field.update(cx, |f, _| f.on_submit(move |text, w, cx| submit(text, w, cx)));
    }
    let f = field.clone();
    let ok_id = SharedString::from(format!("{id}-ok"));
    let cancel_sel = SharedString::from(format!("{id}-cancel"));
    let sheet_id = id.clone();
    let o = Overlay::sheet(id.clone(), 160., dialog::NARROW, move |_, cx| {
        let (field, run) = (f.clone(), submit.clone());
        let cancel = crate::controls::card::quiet(cancel_sel.clone(), "Cancel").on_click(|_, w, cx| super::close(w, cx));
        let ok = Button::primary(ok_id.clone(), action.clone()).size(crate::controls::PillSize::Medium).on_click(move |_, w, cx| {
            let text = field.read(cx).text().to_string();
            run(&text, w, cx)
        });
        let foot = dialog::foot(&format!("{sheet_id}-foot"), [(cancel_sel.to_string(), cancel)], Some((ok_id.to_string(), ok)));
        dialog::shell(&sheet_id, title.clone(), None, dialog::body().child(dialog::field(&f, cx)), foot, cx).into_any_element()
    });
    open(o, window, cx);
    window.focus(&field.focus_handle(cx), cx);
    field
}

#[cfg(test)]
mod tests {
    use super::super::place::place;
    use super::*;
    use gpui::Styled;

    struct Root;
    impl gpui::Render for Root {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(super::super::layer(cx))
        }
    }

    /// UI-RULES 5: a dialog's × is a 28 px ghost button 12/12 from its top right; Cancel only where the dialog holds
    /// a form (the name prompt), not on a confirm; the × closes it without running the action.
    #[gpui::test]
    fn a_dialog_close_x_is_28_at_12_12_and_cancel_only_with_a_form(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (_root, cx) = cx.add_window_view(|_, _| Root);
        cx.simulate_resize(gpui::size(px(1000.), px(700.)));
        let ran = Rc::new(std::cell::Cell::new(false));
        let r = ran.clone();
        cx.update(|w, cx| confirm("ask", "Delete this ticket?", None, "Delete", true, move |_, _| r.set(true), w, cx));
        cx.run_until_parked();
        let frame = cx.debug_bounds("ask-dialog").expect("dialog drawn");
        let x = cx.debug_bounds("ask-close").expect("the × drawn");
        assert_eq!((x.size.width, x.size.height), (px(CLOSE), px(CLOSE)), "a 28 px ×");
        assert_eq!((x.top() - frame.top(), frame.right() - x.right()), (px(CLOSE_INSET), px(CLOSE_INSET)), "12/12 from the top right");
        assert!(cx.debug_bounds("ask-cancel").is_none(), "a confirm holds no form: no Cancel");
        cx.simulate_click(x.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| super::super::open_id(cx)), None, "the × closes it");
        assert!(!ran.get(), "without running the action");
        cx.update(|w, cx| {
            prompt("name", "Rename", "Name", "Old", "Save", |_, _, _| Ok(()), w, cx);
        });
        cx.run_until_parked();
        let x = cx.debug_bounds("name-close").expect("the prompt's ×");
        assert_eq!(x.size.width, px(CLOSE));
        assert!(cx.debug_bounds("name-cancel").is_some(), "the prompt holds a form: Cancel too");
    }

    #[test]
    fn a_context_menu_opens_at_the_pointer_and_stays_inside_the_window() {
        let layer = Rect::new(0., 0., 1404., 864.);
        let at = |x, y| Rect::new(x, y, 0., 0.);
        let (r, side) = place(at(300., 200.), 220., 180., layer, PLACEMENT);
        assert_eq!((r.x, r.y, side), (300., 202., Side::Bottom), "below and right of the pointer");
        let (r, side) = place(at(300., 800.), 220., 180., layer, PLACEMENT);
        assert_eq!((r.y + r.h, side), (798., Side::Top), "flips above it near the bottom");
        let (r, _) = place(at(1390., 200.), 220., 180., layer, PLACEMENT);
        assert_eq!(r.right(), 1396., "shifts in from the right edge");
    }
}
