//! A terminal in its pane: its rows, the field that has the keyboard for it, and what lies over them.

use std::sync::Arc;

use nova_desk::Key as DeskKey;
use nova_model::ThingId;
use nova_model::terminal::{Line, Modes};
use stencil_ui::css::Property;
use stencil_ui::input::{EditCommand, EditContext};
use stencil_ui::{BeforeInput, Document, Event, EventKind, Key, NodeId, PointerButton, Sheet, sheet, ui};

use super::draw::{Cell, Cursor, Grid, Marks};
use super::keys::{self, Button, Move};
use super::kit::{KeyEvent, Mods};
use super::{Hand, MAC, Terminals, Whose, select};
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::{Nova, box_id};
use crate::press::{hand, item, soon, taken, typing};
use crate::start::Icon;

pub const SHEET: Sheet = sheet!("terminal.css");

/// Its line was away for too long.
const LOST: &str = "What you typed did not go there";

pub fn find_id(thing: ThingId) -> String {
    format!("find-{thing}")
}

pub struct Terminal {
    thing: ThingId,
    screen: NodeId,
    rows: NodeId,
    /// It sees no light: the rows show what the shell makes of the keys.
    field: NodeId,
    over: NodeId,
    below: NodeId,
    /// As it was told last.
    size: Option<([f32; 2], Cell)>,
}

impl Terminal {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId, nova: &Nova) -> Self {
        let [mut screen, mut rows, mut field, mut over, mut below] = [NodeId::default(); 5];
        ui!(retain doc, at =>
            <div class="term">
                <div ref={&mut screen} class="term-screen">
                    <div ref={&mut rows} class="term-rows" aria-hidden="true"></div>
                    <div ref={&mut field} id={box_id(thing)} class="term-keys" aria-label={nova.desk.look(nova_desk::View::Thing(thing)).name}></div>
                    <div ref={&mut over} class="term-over"></div>
                </div>
                <div ref={&mut below}></div>
            </div>
        );
        doc.set_painted(rows, Grid::default());
        doc.set_edit_context(field, Some(EditContext { multiline: true, read_only: false }));
        listen(doc, thing, screen, rows, field);
        Self { thing, screen, rows, field, over, below, size: None }
    }

    /// The rows in sight, and where the cursor is among them.
    fn rows(&self, doc: &mut Document, nova: &Nova) -> Option<[f32; 2]> {
        let state = nova.see::<Terminals>();
        let pane = state.all.get(&self.thing)?;
        let now = pane.copy.now.as_ref()?;
        let (top, rows, cols, first) = pane.edges();
        let cell = pane.cell;
        let from = pane.top().max(first as f64);
        let start = from as u64;
        let above = ((from.fract() as f32 * cell.high) * cell.scale).round() / cell.scale;
        let end = (start + u64::from(rows) + u64::from(pane.at.is_some())).min(top + u64::from(rows));
        let cursor = now.cursor.map(|c| (top + u64::from(c.row), c));
        let on = super::front(nova) == Some(self.thing) && doc.focused() == Some(self.field);
        let link = pane.link();
        let find = pane.find.as_ref().and_then(|f| f.at);
        let place = find.zip(pane.copy.found.as_ref()).and_then(|(at, f)| f.places.get(at));
        let all = (start..end).map(|n| {
            let found = pane.copy.found.iter().flat_map(|f| &f.places).filter(|p| p.0 == n);
            let marks = Marks {
                picked: pane.picked.and_then(|p| p.on(n, cols)),
                found: found.map(|p| (p.1, p.2, Some(p) == place)).collect(),
                link: link.as_ref().and_then(|l: &select::Link| l.on(n, cols)),
                cursor: cursor.filter(|(at, _)| *at == n).map(|(_, c)| Cursor { col: c.col, shape: c.shape, on }),
            };
            let line = pane.copy.row(n).cloned();
            (n, line.unwrap_or_else(|| Arc::new(Line { n, line: 0, part: 0, row: Default::default() })), marks)
        });
        let all = all.collect();
        // Asking for it to be changed paints it again, so only what is different does.
        let other =
            doc.painted_mut::<Grid>(self.rows).is_some_and(|mut grid| grid.show(cell, above, pane.copy.inks(), all));
        if other && let Some(heard) = doc.update_painted(self.rows, |grid: &mut Grid| grid.heard()) {
            doc.set_edit_text(self.field, heard);
        }
        doc.toggle_class(self.screen, "links", link.is_some());
        let modes = pane.copy.modes();
        if doc.state::<Modes>(self.field).is_none_or(|had| *had != modes) {
            doc.set_state(self.field, modes);
        }
        let (n, c) = cursor.filter(|(n, _)| (start..end).contains(n))?;
        // A cell is as large as it is drawn.
        Some([f32::from(c.col) * cell.wide, (n - start) as f32 * cell.high - above].map(|it| it / nova.larger()))
    }
}

impl Area for Terminal {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Terminals>() && !news.any(|show| matches!(show, nova_desk::Show::Tabs)) {
            return;
        }
        // Where the system puts its own window for letters that are made of several keys.
        let at = self.rows(doc, nova);
        if let Some([x, y]) = at {
            doc.set_style(self.field, format!("left: {x}px; top: {y}px"));
        }
        let pane = nova.see::<Terminals>().all.get(&self.thing);
        let thumb = pane.and_then(|pane| {
            let at = pane.at?;
            let (top, rows, _, first) = pane.edges();
            let (rows, high) = (f64::from(rows), f64::from(pane.size[1] / nova.larger()));
            let long = (rows / ((top - first) as f64 + rows) * high).max(24.0);
            let from = (at - first as f64) / (top - first).max(1) as f64 * (high - long);
            Some(format!("top: {from:.1}px; height: {long:.1}px"))
        });
        let find = pane.and_then(|pane| {
            let find = pane.find.as_ref()?;
            let count = match (&pane.copy.found, find.at) {
                _ if find.words.is_empty() => String::new(),
                (Some(found), Some(at)) => {
                    format!("{} of {}{}", at + 1, found.places.len(), if found.more { " and more" } else { "" })
                }
                (Some(_), None) => "Nothing".into(),
                (None, _) => String::new(),
            };
            Some((find.words.clone(), count))
        });
        let ended = pane.and_then(|pane| pane.ended()).map(|words| format!("{words} Enter starts a new one."));
        let before = pane.map(|pane| &pane.before).filter(|words| !words.is_empty()).zip(at);
        let lacks = pane.and_then(|pane| pane.lacks.as_deref());
        let lacks = if pane.is_some_and(|pane| pane.copy.lost()) { Some(LOST) } else { lacks };
        let thing = self.thing;
        ui!(retain doc, self.over =>
            <div class="term-lies">
                if let Some((words, [x, y])) = before { <span class="term-before" style={format!("left: {x}px; top: {y}px")}>{words}</span> }
                if let Some(thumb) = thumb { <div class="term-thumb" style={thumb}></div> }
                if let Some(lacks) = lacks { <p class="glass term-lacks" role="status">{lacks}</p> }
                if let Some((words, count)) = &find {
                    <div class="glass term-find" role="search" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.stop()}>
                        <input id={find_id(thing)} placeholder="Find" aria-label="Find in this terminal" value={words.clone()}
                            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, words| if let Some(find) = super::pane(n, thing).and_then(|p| p.find.as_mut()) { find.words = words })}
                            on:keydown={move |doc: &mut Document, ev: &mut Event| finds(doc, ev, thing)}/>
                        <span class="digits term-count" role="status">{count}</span>
                    </div>
                }
            </div>
        );
        ui!(retain doc, self.below => <div class="term-below">if let Some(words) = ended { <p class="term-ended" role="status">{words}</p> }</div>);
    }

    fn fit(&mut self, doc: &mut Document, _: &Nova) {
        let (size, scale) = (doc.box_size(self.rows), doc.scale);
        if size.w < 1.0 || size.h < 1.0 {
            return;
        }
        let style = &doc.node(self.rows).style().computed;
        // A letter of this font is six tenths of its size wide. Rows are whole pixels high, so that lines of boxes meet.
        let letter = style.font_size();
        let high = (style.px(Property::LineHeight, letter) * scale).round() / scale;
        let now = ([size.w, size.h], Cell { wide: letter * 0.6, high, scale });
        if self.size.replace(now) != Some(now) {
            let thing = self.thing;
            soon(doc, move |n| super::fit(n, thing, now.0, now.1));
        }
    }
}

fn finds(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let up = !ev.mods.shift;
    match ev.key {
        Some(Key::Enter) => hand(doc, move |n| super::next(n, thing, up)),
        Some(Key::Escape) => hand(doc, move |n| super::find(n, thing, false)),
        _ => return,
    }
    taken(ev);
}

fn shows(nova: &mut Nova, thing: ThingId, before: String) {
    if let Some(pane) = super::pane(nova, thing).filter(|pane| pane.before != before) {
        pane.before = before;
    }
}

fn listen(doc: &mut Document, thing: ThingId, screen: NodeId, rows: NodeId, field: NodeId) {
    doc.on_event(field, EventKind::KeyDown, move |doc, ev| key(doc, ev, thing, field));
    doc.on_event(field, EventKind::KeyUp, move |doc, ev| {
        let mods = Mods::from(ev.mods);
        soon(doc, move |n| super::held(n, thing, mods));
        let Some(event) = ev.key_press().and_then(|press| KeyEvent::of(&press)) else { return };
        if doc.state::<Modes>(field).is_some_and(|modes| modes.keys & keys::EVENTS != 0) {
            hand(doc, move |n| super::key_up(n, thing, event));
        }
    });
    // Its cursor says whether the keyboard is here.
    for other in [EventKind::Focus, EventKind::Blur] {
        doc.on_event(field, other, move |doc, _| {
            soon(doc, move |n| {
                _ = n.my::<Terminals>();
                super::let_go(n, thing);
            });
        });
    }
    doc.on_event(field, EventKind::BeforeInput, move |doc, ev| {
        ev.prevent();
        match ev.before_input.clone() {
            Some(BeforeInput::Paste(text)) => hand(doc, move |n| super::paste(n, thing, &text)),
            Some(BeforeInput::Insert(text)) => hand(doc, move |n| {
                shows(n, thing, String::new());
                if text.contains('\n') {
                    super::paste(n, thing, &text)
                } else {
                    super::typed(n, thing, text.as_bytes())
                }
            }),
            Some(BeforeInput::Preedit { text, .. }) => hand(doc, move |n| shows(n, thing, text)),
            Some(BeforeInput::Command(EditCommand::Copy)) => hand(doc, move |n| super::here(n, thing, 'c')),
            Some(BeforeInput::Command(EditCommand::SelectAll)) => hand(doc, move |n| super::here(n, thing, 'a')),
            _ => {}
        }
    });

    let at = move |doc: &Document, ev: &Event| {
        let r = doc.rect_now(rows).raw();
        [ev.x - r.x, ev.y - r.y]
    };
    let drag = move |doc: &mut Document, ev: &Event, how: Move| {
        let button = match ev.button {
            PointerButton::Primary => Button::Left,
            PointerButton::Auxiliary => Button::Middle,
            _ => Button::Right,
        };
        let it = Hand { how, at: at(doc, ev), button, clicks: ev.clicks, mods: ev.mods.into() };
        let place = (ev.x, ev.y);
        hand(doc, move |n| {
            if super::dragged(n, thing, it) {
                menu(n, thing, place);
            }
        });
    };
    doc.on_event(screen, EventKind::PointerDown, move |doc, ev| {
        ev.prevent();
        doc.focus(field);
        doc.set_pointer_capture(screen);
        doc.add_class(screen, "held");
        drag(doc, ev, Move::Down);
    });
    doc.on_event(screen, EventKind::PointerMove, move |doc, ev| {
        if doc.has_class(screen, "held") {
            return drag(doc, ev, Move::Drag);
        }
        let (at, mods) = (at(doc, ev), Mods::from(ev.mods));
        soon(doc, move |n| super::moved(n, thing, Some(at), mods));
    });
    doc.on_event(screen, EventKind::PointerLeave, move |doc, _| {
        soon(doc, move |n| super::moved(n, thing, None, Mods::NONE));
    });
    for ends in [EventKind::PointerUp, EventKind::PointerCancel] {
        doc.on_event(screen, ends, move |doc, ev| {
            if doc.has_class(screen, "held") {
                doc.toggle_class(screen, "held", false);
                drag(doc, ev, Move::Up);
            }
        });
    }
    doc.on_event(screen, EventKind::Wheel, move |doc, ev| {
        taken(ev);
        let (by, at, mods) = (ev.delta.y, at(doc, ev), Mods::from(ev.mods));
        soon(doc, move |n| super::wheeled(n, thing, by, at, mods));
    });
}

fn key(doc: &mut Document, ev: &mut Event, thing: ThingId, field: NodeId) {
    let mods = Mods::from(ev.mods);
    soon(doc, move |n| super::held(n, thing, mods));
    let Some(event) = ev.key_press().and_then(|press| KeyEvent::of(&press)) else { return };
    let modes = doc.state::<Modes>(field).copied().unwrap_or_default();
    match super::whose(&event, ev.mods.alt_right, &modes) {
        Whose::Window => return,
        Whose::Text => return ev.stop(),
        Whose::Named(name) => {
            let key = DeskKey { ctrl: true, cmd: false, shift: false, alt: false, name };
            hand(doc, move |n| crate::keys::does(n, key));
        }
        Whose::Here(letter) => hand(doc, move |n| super::here(n, thing, letter)),
        Whose::Shell => hand(doc, move |n| super::key(n, thing, event)),
    }
    taken(ev);
}

fn menu(nova: &mut Nova, thing: ThingId, at: (f32, f32)) {
    let picked = super::seen(nova, thing).is_some_and(|p| p.picked.is_some_and(|p| !p.is_empty()));
    let one = |icon, name: &str, letter: char| {
        let keys = if MAC {
            format!("Cmd+{}", letter.to_ascii_uppercase())
        } else {
            format!("Ctrl+Shift+{}", letter.to_ascii_uppercase())
        };
        item(icon, name, move |n| super::here(n, thing, letter)).keys(&keys)
    };
    let mut all = vec![];
    if picked {
        all.push(one(Icon::Copy, "Copy", 'c'));
    }
    all.extend([
        one(Icon::Paste, "Paste", 'v'),
        one(Icon::SelectAll, "Select everything", 'a'),
        one(Icon::Search, "Find", 'f'),
    ]);
    nova.menu(Under::Point(at.0, at.1), "The terminal", all);
}
