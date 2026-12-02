//! A plain yes/no pair: two icon buttons, the X then the check, that sit on the ask's own line, so the ask needs no
//! row of buttons under it. Each keeps its word ("Decline", "Accept") as its tooltip and its accessible label. An
//! approval with options (Approve, Always allow, Decline) keeps its worded pills.

use std::rc::Rc;

use gpui::{div, App, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window};

use super::Button;
use crate::overlays::KitTooltip;
use crate::units::{sp_2, u};

/// The pair's icons: no, then yes.
pub const NO_ICON: &str = "x";
pub const YES_ICON: &str = "check";

type OnAnswer = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct YesNo {
    id: SharedString,
    no: SharedString,
    yes: SharedString,
    on_answer: Option<OnAnswer>,
}

impl YesNo {
    /// `id` names the pair: its buttons are `{id}-no` and `{id}-yes`. `no` and `yes` are the words each stands for.
    pub fn new(id: impl Into<SharedString>, no: impl Into<SharedString>, yes: impl Into<SharedString>) -> Self {
        Self { id: id.into(), no: no.into(), yes: yes.into(), on_answer: None }
    }
    /// Called with `false` for the X and `true` for the check. The click goes no further than the button.
    pub fn on_answer(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_answer = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for YesNo {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let cell = |answer: bool| {
            let (end, glyph, word) = if answer { ("yes", YES_ICON, self.yes.clone()) } else { ("no", NO_ICON, self.no.clone()) };
            let sel = format!("{}-{end}", self.id);
            let on = self.on_answer.clone();
            let b = Button::icon_only(SharedString::from(format!("{sel}-b")), glyph).on_click(move |_, w, cx| {
                cx.stop_propagation();
                if let Some(f) = &on {
                    f(answer, w, cx);
                }
            });
            div().id(SharedString::from(format!("{sel}-cell"))).flex_none().debug_selector(move || sel).role(gpui::Role::Button).aria_label(word.clone()).kit_tooltip(word).child(b)
        };
        div().flex_none().flex().items_center().gap(u(sp_2)).child(cell(false)).child(cell(true))
    }
}
