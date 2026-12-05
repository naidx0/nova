//! COMPONENTS D "Workspace switcher popover" (009): 290 wide, opened from the sidebar's workspace
//! header (left 2.5 outside it, touching its bottom). Top block 65 (avatar 32 at 16; name 14/500
//! and who is in it 12 text-3 at 58, a press that opens Team; secondary "Settings" 16 from the right); divider;
//! "Switch to";
//! workspace rows 44 (avatar 24, name 13/500, role 12 text-3; check on the current one, which
//! takes `--hover`, the shortcut on the others); divider; "New workspace", "Invite people" and "Customise".
//! Keys: up and down, enter, and Ctrl/Cmd+1..3 switch directly.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, AppContext, Context, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{avatar, card, mix, Button};
use nova_kit::icons::icon;
use nova_kit::overlays::menu::{hover_fill, row_mix};
use nova_kit::overlays::context::ContextMenuExt;
use nova_kit::overlays::{self, glyph, Align, Overlay, Placement, Rect, Side};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_3, sp_8};
use nova_shell::Route;

use super::data::{account_line, shortcut, workspaces, Act, Workspace};
use super::Actions;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const SWITCHER_HEAD_H: f32 = 69.;
const SWITCHER_DIVIDER_H: f32 = 1.;
const SWITCHER_LABEL_H: f32 = 33.;
const SWITCHER_LABEL_PAD_T: f32 = 14.;
const SWITCHER_LIST_PAD_X: f32 = 6.;
/// The head's room on the right for Settings, which the Team press stops short of.
const SWITCHER_SETTINGS_ROOM: f32 = 124.;

pub const ID: &str = "workspaces";
/// The Customise sheet's first tab, which the menu's Customise row opens.
pub const CUSTOMISE: &str = "plugins";
pub const WIDTH: f32 = 290.0;
/// The sidebar's workspace header (logo tile, name, chevron), in layer CSS px.
/// The workspace switcher in the sidebar's title row (kit `platform::title_row_on`).
pub fn trigger(mac: bool) -> Rect {
    let r = nova_kit::platform::title_row_on(mac);
    Rect::new(r.x - 4.0, r.centre_y - 13.0, 150.0, 26.0)
}

/// The switcher's rows: the workspaces, then New workspace and Invite people.
pub struct Switcher {
    pub list: Vec<Workspace>,
    pub current: usize,
    pub highlighted: Option<usize>,
    /// How many people are in the current workspace, as its Team lists them; read once, when the switcher opens.
    pub members: Option<usize>,
}

impl Switcher {
    pub fn new(current: usize) -> Self {
        let list = workspaces();
        let members = list.get(current).and_then(|w| w.members);
        Self { list, current, highlighted: None, members }
    }
    fn rows(&self) -> usize {
        self.list.len() + 3
    }
    /// What row `i` does.
    pub fn act(&self, i: usize) -> Option<Act> {
        let n = self.list.len();
        match i {
            i if i < n => Some(Act::Switch(i)),
            // New workspace makes one; Invite people opens the workspace's Team with its Invite's picker.
            i if i == n => Some(Act::NewWorkspace),
            i if i == n + 1 => Some(Act::Go(Route::Page(format!("team/{}", crate::pages::settings::team::INVITE_ARG).into()))),
            // Customise was hard to reach from its hidden section links; it opens from the workspace's menu.
            i if i == n + 2 => Some(Act::Go(Route::Page(CUSTOMISE.into()))),
            _ => None,
        }
    }
    pub fn key(&mut self, ev: &KeyDownEvent, cx: &App) -> Option<Result<Act, ()>> {
        let k = &ev.keystroke;
        if k.modifiers.secondary(cx) {
            let n: usize = k.key.parse().ok()?;
            return (1..=self.list.len()).contains(&n).then(|| Ok(Act::Switch(n - 1)));
        }
        let n = self.rows();
        match k.key.as_str() {
            "down" | "up" => {
                let by: i32 = if k.key == "down" { 1 } else { -1 };
                self.highlighted = Some(match self.highlighted {
                    None if by > 0 => 0,
                    None => n - 1,
                    Some(h) => (h as i32 + by).rem_euclid(n as i32) as usize,
                });
                Some(Err(()))
            }
            "enter" => self.highlighted.and_then(|h| self.act(h)).map(Ok),
            _ => None,
        }
    }
}

/// Opens the switcher under the sidebar's workspace header.
pub fn open(current: usize, actions: &Actions, window: &mut Window, cx: &mut App) {
    let mut s = Switcher::new(current);
    if let Some(w) = s.list.get(current) {
        s.members = crate::pages::settings::team::members_now(&w.id, cx).or(s.members);
    }
    let state = cx.new(|_| s);
    let view = cx.new(|_| Panel { state: state.clone(), actions: actions.clone() });
    let placement = Placement::new(Side::Bottom, Align::Start).gap(-0.5).shift(-2.5).margin(8.0);
    let acts = actions.clone();
    overlays::open(
        Overlay::popover(ID, trigger(actions.mac), placement, move |_, _| view.clone().into_any_element()).on_key(move |ev, window, cx| {
            let r = state.update(cx, |s, cx| {
                cx.notify();
                s.key(ev, cx)
            });
            match r {
                Some(Ok(act)) => {
                    overlays::close(window, cx);
                    (acts.run)(act, window, cx);
                    true
                }
                Some(Err(())) => {
                    window.refresh();
                    true
                }
                None => false,
            }
        }),
        window,
        cx,
    );
}

pub struct Panel {
    state: Entity<Switcher>,
    actions: Actions,
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let s = self.state.read(cx);
        let (list, current, highlighted) = (s.list.clone(), s.current, s.highlighted);
        // The head says who is in the workspace; the person's own name is the sidebar footer's.
        let who = s.members.map_or_else(|| account_line().to_string(), crate::pages::settings::team::members_words);
        // A store with no workspace yet still opens the switcher (New workspace is how one starts).
        let fallback = Workspace { id: "".into(), name: "Sequence".into(), initial: "S".into(), fill: 0x141416, role: "".into(), members: None };
        let me = list.get(current).unwrap_or(&fallback);
        let settings_act = self.actions.clone();
        let team_act = self.actions.clone();
        let top = div()
            .relative()
            .h(u(SWITCHER_HEAD_H))
            // The workspace's head opens its Team: who is in it, and Invite.
            .child(
                div()
                    .id("ws-team")
                    .debug_selector(|| "ws-team".into())
                    .absolute()
                    .left(u(SWITCHER_LIST_PAD_X))
                    .top(u(SWITCHER_LIST_PAD_X))
                    .bottom(u(SWITCHER_LIST_PAD_X))
                    .right(u(SWITCHER_SETTINGS_ROOM))
                    .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                    .cursor_pointer()
                    .hover(|d| d.bg(hover_fill(&t)))
                    .on_click(move |_, window, cx| {
                        overlays::close(window, cx);
                        (team_act.run)(Act::Go(Route::Page("team".into())), window, cx);
                    }),
            )
            .child(div().absolute().left(u(16.)).top(u(18.5)).child(avatar(me.initial.clone(), 32., me.fill)))
            .child(div().absolute().left(u(58.)).top_0().h_full().flex().items_center().child(card::title_detail(label(me.name.clone(), Role::NAME, t.text1), Some(label(who, Role::META, t.text3)))))
            .child(
                div().absolute().right(u(16.)).top(u(20.)).child(Button::secondary("ws-settings", "Settings").icon("sliders").on_click(move |_, window, cx| {
                    overlays::close(window, cx);
                    (settings_act.run)(Act::Go(Route::Settings), window, cx);
                })),
            );
        let divider = |h: f32, pad: f32| div().h(u(h)).px(u(sp_8)).pt(u(pad)).child(div().h(u(SWITCHER_DIVIDER_H)).bg(t.hairline));
        let mut col = div()
            .w(u(WIDTH))
            .flex()
            .flex_col()
            .child(top)
            .child(divider(1., 0.))
            .child(div().h(u(SWITCHER_LABEL_H)).pl(u(sp_8)).pt(u(SWITCHER_LABEL_PAD_T)).child(label("Switch to", Role::HEAD, nova_kit::typeface::head_ink(&t))));

        let row = |i: usize, h: f32, window: &mut Window, cx: &mut App| {
            let id = ElementId::Name(format!("ws-row-{i}").into());
            let sel = format!("ws-row-{i}");
            let lit = highlighted == Some(i) || (highlighted.is_none() && i == current);
            let k = row_mix(id.clone(), lit, window, cx);
            let (hover, actions, state) = (self.state.clone(), self.actions.clone(), self.state.clone());
            div()
                .id(id)
                .debug_selector(move || sel)
                .relative()
                .h(u(h))
                .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                .bg(mix(gpui::transparent_black(), hover_fill(&t), k))
                .cursor_pointer()
                .on_hover(move |on, window, cx| {
                    hover.update(cx, |s, cx| {
                        s.highlighted = if *on { Some(i) } else { s.highlighted.filter(|&h| h != i) };
                        cx.notify();
                    });
                    window.refresh();
                })
                .on_click(move |_, window, cx| {
                    let act = state.read(cx).act(i);
                    overlays::close(window, cx);
                    if let Some(act) = act {
                        (actions.run)(act, window, cx);
                    }
                })
        };
        let mut rows = div().px(u(SWITCHER_LIST_PAD_X)).flex().flex_col();
        for (i, w) in list.iter().enumerate() {
            let right = if i == current {
                icon("check", 12., t.text1).into_any_element()
            } else {
                label(shortcut(&(i + 1).to_string(), self.actions.mac), Role::META, t.text3).into_any_element()
            };
            // 1050: right-click offers Rename and Delete; either opens the workspace's settings, where it happens.
            let (ws, acts) = (w.id.clone(), self.actions.clone());
            let menu = move |at, window: &mut Window, cx: &mut App| {
                overlays::close(window, cx);
                let (to, acts) = (ws.clone(), acts.clone());
                let then: nova_kit::overlays::context::OnYes = std::rc::Rc::new(move |w, cx| (acts.run)(Act::Go(Route::SettingsPage(format!("workspaces/{to}").into())), w, cx));
                crate::pages::settings::workspaces::menu_at(ws.clone(), at, then, window, cx);
            };
            rows = rows.child(
                row(i, card::TWO_LINE_ROW_H, window, cx)
                    .on_context_menu(menu)
                    .child(div().absolute().left(u(10.)).top(u(12.)).child(avatar(w.initial.clone(), 24., w.fill)))
                    .child(div().absolute().left(u(45.)).top_0().h_full().flex().items_center().child(card::title_detail(
                        label(w.name.clone(), Role { weight: FontWeight::MEDIUM, ..Role::SECONDARY }, t.text1),
                        Some(label(w.role.clone(), Role::META, t.text3)),
                    )))
                    .child(div().absolute().right(u(i32::from(i == current) as f32 * 2.5 + 10.)).top_0().h_full().flex().items_center().child(right)),
            );
        }
        col = col.child(rows).child(divider(11., 5.));
        let n = list.len();
        let mut actions = div().px(u(SWITCHER_LIST_PAD_X)).pb(u(sp_3)).flex().flex_col();
        for (j, (g, text)) in [("plus", "New workspace"), ("users", "Invite people"), ("sparkle", crate::pages::customize::TITLE)].into_iter().enumerate() {
            actions = actions.child(
                row(n + j, 32., window, cx)
                    .child(div().absolute().left(u(11.)).top_0().h_full().flex().items_center().child(glyph(g, 14., t.text1)))
                    .child(div().absolute().left(u(35.)).top_0().h_full().flex().items_center().child(label(text, Role::SECONDARY, t.text1))),
            );
        }
        col.child(actions).when(false, |d| d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, TestAppContext};

    fn key(s: &'static str) -> KeyDownEvent {
        KeyDownEvent { keystroke: Keystroke::parse(s).unwrap(), is_held: false, prefer_character_input: false }
    }

    #[gpui::test]
    fn rows_keys_and_shortcuts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut s = Switcher::new(0);
            assert_eq!(s.list.iter().map(|w| w.name.to_string()).collect::<Vec<_>>(), ["Harbor", "Side project", "Personal"]);
            s.key(&key("down"), cx);
            s.key(&key("down"), cx);
            assert_eq!(s.key(&key("enter"), cx), Some(Ok(Act::Switch(1))));
            s.key(&key("up"), cx);
            s.key(&key("up"), cx);
            // Customise is the menu's last row, so up from the top wraps onto it.
            assert_eq!(s.highlighted, Some(5), "wraps onto Customise");
            assert_eq!(s.key(&key("enter"), cx), Some(Ok(Act::Go(Route::Page("plugins".into())))), "Customise opens its sheet");
            s.key(&key("up"), cx);
            // Contract change (team screens teardown): Invite people opens Team with its Invite's picker, not Settings,
            // Members, which only sent the person on to Team.
            assert_eq!(s.key(&key("enter"), cx), Some(Ok(Act::Go(Route::Page("team/invite".into())))), "Invite people opens Team's Invite");
            s.key(&key("up"), cx);
            assert_eq!(s.key(&key("enter"), cx), Some(Ok(Act::NewWorkspace)), "New workspace makes one, never Settings > General");
            // The command key of the host: Cmd on macOS, Ctrl on Windows.
            let os = cx.platform_info().os;
            let secondary = |s| KeyDownEvent { keystroke: Keystroke::parse_with_os(s, os).unwrap(), is_held: false, prefer_character_input: false };
            assert_eq!(s.key(&secondary("secondary-3"), cx), Some(Ok(Act::Switch(2))));
            assert_eq!(s.key(&secondary("secondary-9"), cx), None, "no ninth workspace");
        });
    }
}
