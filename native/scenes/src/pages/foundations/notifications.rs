//! COMPONENTS D "Notifications panel" (008): 360 wide under the header's right end, 16 from the
//! window edge. Head 44 ("Notifications" 14/500 at 14, "Mark all read" 12 text-3 at 15 from the
//! right), then rows 53 with hairlines: mark 20 at 15, title 13 at 46 (centre 18), meta 12 text-3
//! (centre 34), unread dot 6 at 14 from the right.
//!
//! The unread dot is text-1, not the reference's blue: owner rule (Nov 5) "blue only for primary
//! actions" (GAPS.md 283). The trigger is the palette's "Notifications" command (008 draws none).
//!
//! On the person's data the list is the store's (`notifications_list`), opening one or Mark all read marks them read
//! there (`notifications_mark_read`), and `notifications://new` and `notifications://read` read it again; a new one
//! toasts unless it came in quiet hours.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, AppContext, Context, ElementId, Entity, Global, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, dot, empty_state, mix, Button};
use nova_kit::icons::mark;
use nova_kit::overlays::menu::{hover_fill, row_mix};
use nova_kit::overlays::{self, Align, Overlay, Placement, Rect, Side};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::data::{notifications, Act, Note};
use super::Actions;
use nova_shell::Route;
use std::sync::Arc;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const NOTE_ROW_H: f32 = 58.0;
const NOTE_ROW_LAST_H: f32 = 57.0;
const NOTE_HEAD_H: f32 = 44.;
const NOTE_EMPTY_H: f32 = 120.;

pub const ID: &str = "notifications";
pub const WIDTH: f32 = 360.0;

pub struct Notes {
    pub notes: Vec<Note>,
    pub highlighted: Option<usize>,
    /// The store's id of each note (the person's data), in `notes` order.
    pub ids: Vec<i64>,
    api: Option<Arc<nova_data::Api>>,
}

/// One store notification as the panel draws it, and whether it came in quiet hours.
/// A thread's note opens it through `route_of` (826): core puts a DM's thread id on its run notes, and that DM opens
/// as the DM, never as a channel.
pub(crate) fn note_of(n: &serde_json::Value, roster: &[nova_data::sequence_core::teammates::Teammate], api: Option<&nova_data::Api>) -> (Note, bool) {
    let pilot = n["pilot"].as_str().and_then(|c| roster.iter().find(|t| t.id == c));
    let mark = pilot.map(crate::real::mark_of).unwrap_or_else(|| crate::real::agent_mark("sequence"));
    let when = crate::pages::settings::real::when(n["at"].as_i64().unwrap_or_default());
    let meta = match pilot {
        Some(t) => format!("{}, {when}", t.name),
        None => when,
    };
    let act = match (n["target"]["thread_id"].as_i64(), n["target"]["peer"].as_str()) {
        (Some(t), _) => Act::Go(match api {
            Some(api) => crate::real::route_of(api, t),
            None => Route::Channel(crate::real::thread_key(t).into()),
        }),
        (None, Some(c)) => Act::Go(Route::Channel(crate::chat::peer::key_of(c).into())),
        // 1048: a note with no thread or peer (a held notice, a routine question) opens what waits.
        _ => Act::Needs,
    };
    let note = Note { pilot: mark, title: n["title"].as_str().unwrap_or_default().to_string().into(), meta: meta.into(), unread: !n["read"].as_bool().unwrap_or(true), act };
    (note, n["quiet"].as_bool().unwrap_or(false))
}

impl Notes {
    /// The notes on the person's data.
    pub fn real(api: Arc<nova_data::Api>) -> Self {
        let mut n = Notes { notes: Vec::new(), highlighted: None, ids: Vec::new(), api: Some(api) };
        n.reload();
        n
    }

    /// Reads the store's list again (newest first, its first page); returns the newest one's title when it is unread
    /// and not quiet.
    pub fn reload(&mut self) -> Option<gpui::SharedString> {
        let api = self.api.clone()?;
        let page = crate::pages::settings::real::settings(&api, "notifications_list", serde_json::json!({})).unwrap_or_default();
        let roster = api.teammates_list(None).unwrap_or_default();
        let items: Vec<&serde_json::Value> = page["items"].as_array().into_iter().flatten().collect();
        let mut loud = None;
        self.notes.clear();
        self.ids.clear();
        for (i, v) in items.into_iter().enumerate() {
            let (note, quiet) = note_of(v, &roster, Some(&api));
            if i == 0 && note.unread && !quiet {
                loud = Some(note.title.clone());
            }
            self.ids.push(v["id"].as_i64().unwrap_or_default());
            self.notes.push(note);
        }
        loud
    }

    fn mark_read(&self, args: serde_json::Value) {
        if let Some(api) = &self.api {
            if let Err(e) = crate::pages::settings::real::settings(api, "notifications_mark_read", args) {
                eprintln!("could not mark notifications read: {e}");
            }
        }
    }

    pub fn unread(&self) -> usize {
        self.notes.iter().filter(|n| n.unread).count()
    }
    pub fn mark_all_read(&mut self) {
        for n in &mut self.notes {
            n.unread = false;
        }
        self.mark_read(serde_json::json!({ "all": true }));
    }
    /// Opening an item reads it and returns where it goes.
    pub fn open(&mut self, i: usize) -> Option<Act> {
        let n = self.notes.get_mut(i)?;
        n.unread = false;
        let act = n.act.clone();
        if let Some(id) = self.ids.get(i) {
            self.mark_read(serde_json::json!({ "ids": [id] }));
        }
        Some(act)
    }
    pub fn key(&mut self, ev: &KeyDownEvent) -> Option<Result<Act, ()>> {
        let n = self.notes.len();
        match ev.keystroke.key.as_str() {
            "down" | "up" if n > 0 => {
                let by: i32 = if ev.keystroke.key == "down" { 1 } else { -1 };
                self.highlighted = Some(match self.highlighted {
                    None if by > 0 => 0,
                    None => n - 1,
                    Some(h) => (h as i32 + by).rem_euclid(n as i32) as usize,
                });
                Some(Err(()))
            }
            "enter" => self.highlighted.and_then(|h| self.open(h)).map(Ok),
            _ => None,
        }
    }
}

struct Store(Entity<Notes>);
impl Global for Store {}

/// The session's notifications (read state survives closing the panel).
pub fn store(cx: &mut App) -> Entity<Notes> {
    if let Some(s) = cx.try_global::<Store>() {
        return s.0.clone();
    }
    let e = match (nova_data::api(cx), nova_data::bus(cx)) {
        (Some(api), Some(bus)) => cx.new(|cx| {
            // Live: a new one reads the list again and toasts unless it came in quiet hours; a read mark anywhere
            // reads it again.
            cx.subscribe(&bus, |notes: &mut Notes, _, ev: &nova_data::AppEvent, cx| {
                if !ev.topic.starts_with("notifications://") {
                    return;
                }
                let loud = notes.reload();
                if ev.topic == "notifications://new" {
                    if let Some(title) = loud {
                        nova_kit::overlays::toast(nova_kit::overlays::Toast::info(title), cx);
                    }
                }
                cx.notify();
                cx.refresh_windows();
            })
            .detach();
            Notes::real(api)
        }),
        _ => cx.new(|_| Notes { notes: notifications(), highlighted: None, ids: Vec::new(), api: None }),
    };
    cx.set_global(Store(e.clone()));
    e
}

/// Opens the panel under the header's right end of a layer `layer_w` wide.
pub fn open(actions: &Actions, layer_w: f32, window: &mut Window, cx: &mut App) {
    let notes = store(cx);
    notes.update(cx, |n, _| n.highlighted = None);
    let view = cx.new(|_| Panel { notes: notes.clone(), actions: actions.clone() });
    let anchor = Rect::new(layer_w - 16.0, nova_kit::units::HEADER_H + 0.5, 0.0, 0.0);
    let placement = Placement::new(Side::Bottom, Align::End).gap(0.0).margin(16.0);
    let acts = actions.clone();
    overlays::open(
        Overlay::popover(ID, anchor, placement, move |_, _| view.clone().into_any_element()).on_key(move |ev, window, cx| {
            let r = notes.update(cx, |n, cx| {
                cx.notify();
                n.key(ev)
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
    notes: Entity<Notes>,
    actions: Actions,
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let state = self.notes.read(cx);
        let (notes, highlighted) = (state.notes.clone(), state.highlighted);
        let all = self.notes.clone();
        let mark_all = Button::quiet_text("notes-mark-all", "Mark all read").on_click(move |_, window, cx| {
            all.update(cx, |n, cx| {
                n.mark_all_read();
                cx.notify();
            });
            window.refresh();
        });
        let head = div()
            .relative()
            .h(u(NOTE_HEAD_H))
            .border_b(u(1.))
            .border_color(t.hairline)
            .child(div().absolute().left(u(14.)).top_0().h_full().flex().items_center().child(label("Notifications", Role::NAME, t.text1).debug_selector(|| "notes-title".into())))
            .child(div().absolute().right(u(15.)).top_0().h_full().flex().items_center().child(mark_all));
        let mut col = div().w(u(WIDTH)).flex().flex_col().child(head);
        if notes.is_empty() {
            let none: Option<Button> = None;
            return col.child(div().h(u(NOTE_EMPTY_H)).child(empty_state("bell", "No notifications", none, cx)));
        }
        let last = notes.len() - 1;
        for (i, n) in notes.iter().enumerate() {
            let id = ElementId::Name(format!("note-{i}").into());
            let k = row_mix(id.clone(), highlighted == Some(i), window, cx);
            let (open, hover) = (self.notes.clone(), self.notes.clone());
            let actions = self.actions.clone();
            col = col.child(
                div()
                    .id(id)
                    .relative()
                    .h(u(if i == last { NOTE_ROW_LAST_H } else { NOTE_ROW_H }))
                    .when(i != last, |d| d.border_b(u(1.)).border_color(t.hairline))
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
                        let act = open.update(cx, |s, cx| {
                            cx.notify();
                            s.open(i)
                        });
                        overlays::close(window, cx);
                        if let Some(act) = act {
                            (actions.run)(act, window, cx);
                        }
                    })
                    .child(div().absolute().left(u(15.)).top(u(18.5)).child(mark(n.pilot, 20., &t)))
                    .child(div().absolute().left(u(46.)).top_0().h_full().flex().items_center().child(card::title_detail(label(n.title.clone(), Role::SECONDARY, t.text1), Some(label(n.meta.clone(), Role::META, t.text3)))))
                    .when(n.unread, |d| d.child(div().absolute().right(u(14.)).top(u(25.5)).child(dot(6., t.text1)))),
            );
        }
        col
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;
    use nova_shell::Route;

    fn key(s: &'static str) -> KeyDownEvent {
        KeyDownEvent { keystroke: Keystroke::parse(s).unwrap(), is_held: false, prefer_character_input: false }
    }

    #[test]
    fn two_unread_until_marked_or_opened() {
        let mut n = Notes { notes: notifications(), highlighted: None, ids: Vec::new(), api: None };
        assert_eq!(n.unread(), 2);
        assert_eq!(n.open(0), Some(Act::Go(Route::Home)));
        assert_eq!(n.unread(), 1, "opening reads it");
        n.mark_all_read();
        assert_eq!(n.unread(), 0);
    }

    #[test]
    fn a_peer_message_note_opens_its_chat() {
        let (note, quiet) = note_of(
            &serde_json::json!({
                "id": 7, "kind": "mention", "pilot": null, "title": "ana in Shipper: ship it?",
                "at": 1, "read": false, "route": "all_devices", "quiet": false,
                "target": { "thread_id": null, "message_id": null, "peer": "c9" }
            }),
            &[],
            None,
        );
        assert!(!quiet);
        let mut n = Notes { notes: vec![note], highlighted: None, ids: vec![7], api: None };
        assert_eq!(
            n.open(0),
            Some(Act::Go(Route::Channel("peer:c9".into()))),
            "a peer note opens the chat it came from, not Home"
        );
    }

    #[test]
    fn arrows_and_enter() {
        let mut n = Notes { notes: notifications(), highlighted: None, ids: Vec::new(), api: None };
        assert_eq!(n.key(&key("enter")), None, "nothing highlighted");
        n.key(&key("up"));
        assert_eq!(n.highlighted, Some(3), "up from nothing takes the last");
        n.key(&key("down"));
        assert_eq!(n.highlighted, Some(0), "and wraps");
        n.key(&key("down"));
        assert_eq!(n.key(&key("enter")), Some(Ok(Act::Go(Route::Factory))));
        assert_eq!(n.unread(), 1);
    }
}
