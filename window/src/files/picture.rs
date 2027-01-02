//! A picture: whole at first and never larger than it is. The wheel and two fingers bring what is under the pointer nearer,
//! a hand pulls it along, and a double press goes there and back.

use std::path::PathBuf;

use nova_desk::{Over, View};
use nova_model::ThingId;
use stencil_media::Svg;
use stencil_ui::gfx::{Radii, Rect, Sampling, Size, Vec2};
use stencil_ui::{Document, Event, EventKind, ImageKey, Key, NodeId, PaintCx, Painted, PointerButton, ScrollPhase, ui};

use super::read::{Drawn, Got, Seen, Tiny};
use super::{Files, NO_BLENDER, body_id, gets, got, path, shots};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, taken};
use crate::start::Icon;

/// How near something is, how far its middle was pulled from the middle of its room, and where the hand is.
#[derive(Clone, Copy)]
pub struct Near {
    pub by: f32,
    pub at: Vec2,
    held: Option<Vec2>,
    /// The two fingers that are down began to bring it nearer, and do that until they are lifted.
    zooms: bool,
}

/// No edge is pulled further in than the edge of the room.
fn keep(at: Vec2, room: Rect, lies: Size) -> Vec2 {
    let most = Vec2::new(((lies.w - room.w) / 2.0).max(0.0), ((lies.h - room.h) / 2.0).max(0.0));
    Vec2::new(at.x.clamp(-most.x, most.x), at.y.clamp(-most.y, most.y))
}

impl Near {
    pub const WHOLE: Self = Self { by: 1.0, at: Vec2::ZERO, held: None, zooms: false };

    /// What is at this place of the room stays there.
    fn nearer(&mut self, by: f32, at: Vec2, room: Rect, most: f32) {
        let by = (self.by * by).clamp(1.0, most.max(1.0));
        let from = at - Vec2::new(room.x + room.w / 2.0, room.y + room.h / 2.0);
        self.at = from - (from - self.at) * (by / self.by);
        self.by = by;
    }

    pub fn zoom_by(&mut self, factor: f32, room: Rect, most: f32) {
        if factor == 0.0 {
            *self = Self::WHOLE;
            return;
        }
        self.nearer(factor, Vec2::new(room.x + room.w / 2.0, room.y + room.h / 2.0), room, most);
        self.at = keep(self.at, room, Size::new(room.w * self.by, room.h * self.by));
    }

    /// Follows wheel, pinch, drag, double press and keys. False when a key is for somebody else.
    pub fn moved(&mut self, ev: &mut Event, room: Rect, whole: Size, most: f32, double: f32) -> bool {
        let at = Vec2::new(ev.x, ev.y);
        let middle = Vec2::new(room.x + room.w / 2.0, room.y + room.h / 2.0);
        let pinches = ev.mods.primary || ev.mods.secondary || !ev.precise;
        if ev.kind == EventKind::Wheel && ev.phase == ScrollPhase::Began {
            self.zooms = self.by == 1.0;
        }
        match (ev.kind, ev.key) {
            // Two fingers pull it along once one is nearer, and bring it nearer before. What they threw is no zoom.
            (EventKind::Wheel, _) if !pinches && self.zooms && ev.momentum != ScrollPhase::None => {}
            (EventKind::Wheel, _) if pinches || self.zooms || self.by == 1.0 && ev.momentum == ScrollPhase::None => {
                self.nearer((-ev.delta.y * if pinches { 0.002 } else { 0.006 }).exp(), at, room, most)
            }
            (EventKind::Wheel, _) => self.at -= ev.delta,
            (EventKind::Magnify, _) => self.nearer(ev.scale, at, room, most),
            (EventKind::DblClick, _) => self.nearer(if self.by > 1.0 { 1.0 / self.by } else { double }, at, room, most),
            (EventKind::PointerDown, _) if ev.button == PointerButton::Primary => self.held = Some(at),
            (EventKind::PointerMove, _) => {
                if let Some(held) = &mut self.held {
                    self.at += at - std::mem::replace(held, at);
                }
            }
            (EventKind::KeyDown, _) if ev.mods.primary || ev.mods.alt => return false,
            (EventKind::KeyDown, Some(Key::Left)) => self.at.x += room.w * 0.1,
            (EventKind::KeyDown, Some(Key::Right)) => self.at.x -= room.w * 0.1,
            (EventKind::KeyDown, Some(Key::Up)) => self.at.y += room.h * 0.1,
            (EventKind::KeyDown, Some(Key::Down)) => self.at.y -= room.h * 0.1,
            (EventKind::KeyDown, Some(Key::Char('+' | '='))) => self.nearer(1.25, middle, room, most),
            (EventKind::KeyDown, Some(Key::Char('-'))) => self.nearer(0.8, middle, room, most),
            (EventKind::KeyDown, Some(Key::Char('0'))) => *self = Self::WHOLE,
            (EventKind::KeyDown, _) => return false,
            _ => self.held = None,
        }
        self.at = keep(self.at, room, Size::new(whole.w * self.by, whole.h * self.by));
        if matches!(ev.kind, EventKind::Wheel | EventKind::Magnify | EventKind::DblClick | EventKind::KeyDown) {
            ev.prevent();
        }
        true
    }

    /// Listens to every wheel, hand and key that moves something near and back.
    pub fn listen(doc: &mut Document, node: NodeId, on: impl Fn(&mut Document, &mut Event) + Copy + 'static) {
        for kind in [
            EventKind::Wheel,
            EventKind::Magnify,
            EventKind::DblClick,
            EventKind::PointerDown,
            EventKind::PointerMove,
            EventKind::PointerUp,
            EventKind::LostPointerCapture,
            EventKind::KeyDown,
        ] {
            doc.on_event(node, kind, move |doc, ev| {
                if ev.kind == EventKind::PointerDown && ev.button == PointerButton::Primary && ev.target == ev.current {
                    doc.set_pointer_capture(ev.current);
                }
                on(doc, ev);
            });
        }
    }
}

/// The picture on its stage. How near one is counts from the size at which it is whole.
pub struct Stage {
    /// Its dots are with the graphics card and not kept here a second time.
    lines: Option<Svg>,
    size: Size,
    pub(super) key: Option<ImageKey>,
    pub near: f32,
    /// How far its middle was pulled from the middle of the stage.
    pub pulled: Vec2,
    /// Where the hand is.
    held: Option<Vec2>,
    zooms: bool,
    /// The whole one is to come.
    pub is_tiny: bool,
    /// Its upper part fills the room, as in a card of the Library.
    pub upper: bool,
    /// In the card of a result: a drawing is as large as there is room, and what fills nearly all of it begins at its top.
    pub card: bool,
}

const MOST: f32 = 16.0;

impl Stage {
    pub fn new(doc: &mut Document, at: NodeId, seen: &Seen, near: f32) -> Self {
        let key =
            if let Drawn::Dots(it) = &seen.is { Some(doc.add_mipmapped_image_for(at, (**it).clone())) } else { None };
        let lines = if let Drawn::Lines(it) = &seen.is { Some(it.clone()) } else { None };
        Self {
            lines,
            size: seen.size,
            key,
            near,
            pulled: Vec2::ZERO,
            held: None,
            zooms: false,
            is_tiny: matches!(seen.tiny, Tiny::Is),
            upper: false,
            card: false,
        }
    }

    /// In points for one of its dots, when it is whole: never larger than on a screen with fine dots.
    fn whole(&self, room: Rect) -> f32 {
        let size = self.size;
        let most = if self.card && self.lines.is_some() { f32::MAX } else { 1.0 };
        (room.w / size.w.max(1.0)).min(room.h / size.h.max(1.0)).min(most)
    }

    /// How large its upper part is there. Nothing for one so small that one would only see its dots.
    fn fills(&self, room: Rect) -> Option<f32> {
        let by = (room.w / self.size.w.max(1.0)).max(room.h / self.size.h.max(1.0));
        (self.upper && (self.lines.is_some() || by <= 3.0)).then_some(by)
    }

    fn lies(&self, room: Rect) -> Rect {
        let Size { w, h } = self.size;
        if let Some(by) = self.fills(room) {
            let (w, h) = (w * by, h * by);
            // What is much wider begins at its left, as one reads it.
            let left = if w > room.w * 1.5 { 0.0 } else { (room.w - w) / 2.0 };
            return Rect::new(room.x + left, room.y, w, h);
        }
        let by = self.whole(room) * self.near;
        let (w, h) = (w * by, h * by);
        if self.card && w >= room.w - 1.0 && h >= room.h * 0.75 {
            return Rect::new(room.x, room.y, w, h);
        }
        Rect::new(room.x + (room.w - w) / 2.0 + self.pulled.x, room.y + (room.h - h) / 2.0 + self.pulled.y, w, h)
    }
}

impl Painted for Stage {
    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let room = cx.content.raw();
        let lies = self.lies(room);
        self.pulled = keep(self.pulled, room, Size::new(lies.w, lies.h));
        let lies = self.lies(room);
        cx.scene.push_clip(room, Radii::default());
        match &self.lines {
            None => {
                if let Some(id) = self.key.and_then(|key| cx.image(key)) {
                    // Near enough one wants to see the dots themselves.
                    let sampling = if !self.upper && lies.w * cx.scale > self.size.w * 4.0 {
                        Sampling::Nearest
                    } else {
                        Sampling::HighQuality
                    };
                    cx.scene.image(lies, Radii::default(), id, 1.0, sampling);
                }
            }
            Some(svg) => svg.drawing().draw(cx.scene, lies, &stencil_media::Look::default()),
        }
        cx.scene.pop_clip();
    }
}

pub struct Picture {
    thing: ThingId,
    at: NodeId,
    stage: NodeId,
    round: Option<u64>,
    is: Option<PathBuf>,
}

impl Picture {
    pub fn new(doc: &mut Document, at: NodeId, thing: ThingId) -> Self {
        let mut stage = NodeId::default();
        let at = ui!(retain doc, at =>
            <div class="file-picture"><div ref={&mut stage} id={body_id(thing)} class="file-stage" role="img" tabindex="0"></div></div>
        );
        Near::listen(doc, stage, moved);
        // Whole it is not pulled along, so the keys go to the picture before and after it.
        doc.on_capture_event(stage, EventKind::KeyDown, move |doc, ev| {
            let whole = doc.painted::<Stage>(stage).is_none_or(|it| it.near <= 1.0);
            let plain = !ev.mods.primary && !ev.mods.alt && doc.state::<Among>(stage).is_some();
            match ev.key.filter(|_| plain) {
                Some(Key::Left | Key::Right) if whole => {
                    let back = ev.key == Some(Key::Left);
                    taken(ev);
                    hand(doc, move |n| shots::steps(n, thing, back));
                }
                Some(Key::Escape) => {
                    taken(ev);
                    // A tab of its own is closed as every tab is.
                    hand(doc, move |n| {
                        if n.desk.carrier(thing).is_some() {
                            n.act_then_type(|d| d.shut_tool(View::Thing(thing)));
                        }
                    });
                }
                _ => {}
            }
        });
        Self { thing, at, stage, round: None, is: None }
    }
}

/// It is one of several that an agent read.
struct Among;

fn moved(doc: &mut Document, ev: &mut Event) {
    let room = doc.rect(ev.current).raw();
    doc.update_painted(ev.current, |it: &mut Stage| {
        let by = it.whole(room);
        let whole = Size::new(it.size.w * by, it.size.h * by);
        let mut z = Near { by: it.near, at: it.pulled, held: it.held, zooms: it.zooms };
        z.moved(ev, room, whole, MOST / by, (1.0 / by).max(2.0));
        (it.near, it.pulled, it.held, it.zooms) = (z.by, z.at, z.held, z.zooms);
    });
}

impl Area for Picture {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, _: &News) {
        let among = shots::among(nova, self.thing).map(|(_, at, all)| (at, all.len()));
        if among.is_some() && doc.state::<Among>(self.stage).is_none() {
            doc.set_state(self.stage, Among);
            // Whoever pressed on it goes on with the keys. The page was not there yet when they pressed.
            if nova.desk.front() == View::Thing(self.thing) && nova.desk.over() == Over::Nothing {
                doc.focus(self.stage);
            }
        }
        let Some(Got::Picture(seen)) = got(nova, self.thing) else { return };
        let round = nova.see::<Files>().open.get(&self.thing).map_or(0, |it| it.round);
        if self.round != Some(round) {
            self.round = Some(round);
            // One that was drawn again stands as the last one stood, and another one is whole at first.
            let path = path(nova, self.thing);
            let same = std::mem::replace(&mut self.is, path.clone()) == path;
            let was = doc.painted::<Stage>(self.stage).map(|it| (it.near, it.pulled, it.key));
            let (near, pulled) = was.filter(|_| same).map_or((1.0, Vec2::ZERO), |it| (it.0, it.1));
            doc.toggle_class(self.at, "file-on-light", seen.on_light);
            let stage = Stage::new(doc, self.stage, seen, near);
            doc.set_painted(self.stage, Stage { pulled, ..stage });
            was.and_then(|it| it.2).into_iter().for_each(|it| doc.remove_image(it));
        }
        let says = match (&seen.is, seen.says) {
            (_, Some(says)) => says.into(),
            (Drawn::Dots(_), _) => format!("{} by {}", seen.size.w, seen.size.h),
            (Drawn::Lines(_), _) => String::new(),
        };
        let (thing, lacks) = (self.thing, seen.says == Some(NO_BLENDER));
        ui!(retain doc, self.at =>
            <div class="file-size">
                if let Some((at, all)) = among.filter(|it| it.1 > 1) {
                    <button class="icon file-back" disabled={at == 0} title="Previous image" aria-label="Previous image" on:click={press(move |n| shots::steps(n, thing, true))}><i:{Icon::ChevronRight12} class="small"/></button>
                    <span>{format!("{} of {all}", at + 1)}</span>
                    <button class="icon" disabled={at + 1 == all} title="Next image" aria-label="Next image" on:click={press(move |n| shots::steps(n, thing, false))}><i:{Icon::ChevronRight12} class="small"/></button>
                }
                <span>{says}</span>
                if lacks { <button class="act page-way" on:click={press(move |n| gets(n, thing))}>"Get Blender"</button> }
            </div>
        );
    }
}
