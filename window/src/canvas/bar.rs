//! What one sees around a drawing: one bar with the six things that one draws with and a place for the rest, and beside what is chosen what belongs to
//! it. The rest is under its three dots and on the keys.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nova_model::ThingId;
use stencil_canvas::editor::{Command, Inspect, StyleEdit, Tool};
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Color, Form, Id, Kind as Shape, Look, Swatch};
use stencil_canvas::render::PAPER_SPACING;
use stencil_canvas::theme::Theme;
use stencil_canvas::view::{CanvasView, MenuCommand};
use stencil_kit::MenuItem;
use stencil_math::{DVec2, Vec2};
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::colors::{self, Ground};
use super::{Hand, asks, by_name, dots, frames, list, may, names, out, sets, sight, sketch};
use crate::float::Under;
use crate::glide;
use crate::nova::Nova;
use crate::press::{Press, hand, item, press};
use crate::start::Icon;

const TOOLS: [(&str, Icon, Command); 6] = [
    ("Choose", Icon::Pointer, Command::Tool(Tool::Select)),
    ("Box", Icon::Box, Command::Tool(Tool::Geo(Form::Rect))),
    ("Arrow", Icon::DrawArrow, Command::Tool(Tool::Arrow)),
    ("Words", Icon::Words, Command::Tool(Tool::Text)),
    ("Pen", Icon::Free, Command::Tool(Tool::Draw)),
    ("Frame", Icon::DrawFrame, Command::Tool(Tool::Geo(Form::Rect))),
];
const FRAME: usize = 5;

/// The rest is under the small arrow, and the one that was used last stands beside it.
const MORE: [(&str, Icon, Command); 9] = [
    ("Circle", Icon::DrawCircle, Command::Tool(Tool::Geo(Form::Ellipse))),
    ("Diamond", Icon::DrawDiamond, Command::Tool(Tool::Geo(Form::Diamond))),
    ("Triangle", Icon::DrawTriangle, Command::Tool(Tool::Geo(Form::Triangle))),
    ("Database", Icon::DrawCylinder, Command::Tool(Tool::Geo(Form::Cylinder))),
    ("Note", Icon::DrawNote, Command::Tool(Tool::Geo(Form::Note))),
    ("Line", Icon::DrawLine, Command::Tool(Tool::Line)),
    ("Marker", Icon::DrawMarker, Command::Tool(Tool::Highlight)),
    ("Eraser", Icon::DrawEraser, Command::Tool(Tool::Eraser)),
    ("Picture", Icon::Image, Command::InsertImage),
];
/// People plan with notes, so that one stands there first.
const NOTE: usize = 4;
/// Those before it are shapes.
const MARKER: usize = 6;

/// Which of the rest was used last, on any drawing.
struct Last(Cell<usize>);

impl Default for Last {
    fn default() -> Self {
        Self(Cell::new(NOTE))
    }
}

const LINES: [(&str, f32); 3] = [("Thin", 2.0), ("Medium", 4.0), ("Thick", 8.0)];
const INKS: [(&str, f32); 3] = [("Thin", 4.0), ("Medium", 8.0), ("Thick", 16.0)];
const SIZES: [(&str, &str, f32); 3] = [("S", "Small", 18.0), ("M", "Medium", 32.0), ("L", "Large", 48.0)];

/// How high the glass is, and how far from what is chosen. The handle that turns it stands above it.
const HIGH: f64 = 36.0;
const FAR: f64 = 38.0;
const NEAR: f64 = 14.0;
/// So long nobody draws or writes, in ms, before it comes back.
const RESTS: f64 = 400.0;
/// How wide the glass is that asks about a change.
const DECIDES: f64 = 290.0;
/// So wide the pane has to be, or its size has no room beside the bar and stands on top.
const BESIDE: f64 = 780.0;
/// With frames on it there is one word more.
const FRAMED: f64 = 960.0;
/// Narrower than this Ask says only that, and narrower than the other it is only its sign: the bar has to fit.
const SLIM: f64 = 500.0;
const TIGHT: f64 = 410.0;
/// What one looks for first with a drawing in sight.
const SIGHTS: [(&str, Command); 5] = [
    ("All of it", Command::ZoomToFit),
    ("What is chosen", Command::ZoomToSelection),
    ("100%", Command::ZoomReset),
    ("Larger", Command::ZoomIn),
    ("Smaller", Command::ZoomOut),
];
/// The bar and the air under it.
pub const FOOT: f64 = 68.0;

/// So much of a pane that is so wide stands over a frame that is chosen, with a point for whoever rounds.
pub fn over(wide: f64) -> f64 {
    roof(wide >= FRAMED) + HIGH + FAR + 1.0
}

/// What stands in the upper corners of a pane that is so wide, and nothing of a drawing is to lie under.
pub fn corners(wide: f64) -> f64 {
    if wide >= FRAMED { 0.0 } else { roof(false) }
}

/// In a narrow pane something stands in the upper corners.
fn roof(low: bool) -> f64 {
    if low { 8.0 } else { 72.0 }
}

#[derive(Clone, PartialEq)]
struct Seen {
    tool: Tool,
    /// The box that is pulled will be a frame.
    framed: bool,
    /// Which of the rest stands in the bar.
    last: usize,
    /// What Ask says, if there is room for words.
    says: Option<String>,
    beside: Option<Beside>,
    /// Nothing of the drawing is in sight.
    lost: bool,
    /// Nothing is drawn yet: so high stands what one can do, between two rows of dots.
    empty: Option<i32>,
    /// Where an agent draws.
    hand: Option<[i32; 2]>,
    /// So many are chosen.
    chosen: usize,
    /// How large one sees it, in hundredths, once there is something, and whether that stands beside the bar.
    zoom: Option<(i32, bool)>,
    /// Whether there is a step to take back, and one to do again.
    steps: Option<[bool; 2]>,
    low: bool,
    /// There are frames to go to.
    frames: bool,
    /// The list of all keys is open.
    keys: bool,
    /// Over a change that is proposed: Take and Leave.
    decides: Option<[i32; 2]>,
}

/// Where it stands by what is chosen. Of two that cover as much the first is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Above,
    Below,
    Right,
    Left,
}

const SIDES: [Side; 4] = [Side::Above, Side::Below, Side::Right, Side::Left];

#[derive(Clone, PartialEq)]
struct Beside {
    /// The middle of the glass, and its upper edge. The pen has no place of its own, so its glass stands over the bar.
    at: Option<[i32; 2]>,
    is: Inspect,
}

pub struct Bar {
    at: NodeId,
    here: bool,
    /// Something was drawn in it: nobody has to be told how to begin.
    begun: bool,
    /// Whether there are frames, as long as nothing on it changes.
    frames: Cell<Option<(u64, bool)>>,
    /// Until then the glass is away, because somebody draws or writes.
    away: Cell<Option<f64>>,
    /// The side it has by these, at this size. It keeps it as long as one sees it there: smaller, others are nearer.
    side: RefCell<Option<(Vec<Id>, f64, Side)>>,
    /// So wide it was last.
    wide: f64,
    seen: Option<Seen>,
}

impl Bar {
    pub fn new(at: NodeId, here: bool) -> Self {
        Self {
            at,
            here,
            begun: false,
            frames: Cell::new(None),
            away: Cell::new(None),
            side: RefCell::new(None),
            wide: 320.0,
            seen: None,
        }
    }

    /// When it has to be looked at again, though nobody did anything.
    pub fn due(&self) -> Option<f64> {
        self.away.get()
    }

    /// Before each picture, and it builds nothing when nothing is different.
    pub fn draw(
        &mut self,
        doc: &mut Document,
        nova: &Nova,
        thing: ThingId,
        view: &CanvasView,
        hand_: &Hand,
        agent: Option<DVec2>,
    ) {
        let glass = |doc: &Document| doc.query_all_in(self.at, ".canvas-beside:not(.bye)").ok()?.first().copied();
        let stood = glass(doc);
        let wide = stood.map_or(self.wide, |it| f64::from(doc.box_size(it).w));
        self.away.set(self.rests(view, hand_, doc.now, sight::is_on_its_way(doc, view)));
        let had = self.side.borrow().clone();
        let size = doc.box_size(view.surface());
        let size = DVec2::new(size.w.into(), size.h.into());
        self.begun |= view.editor().doc().content().is_some();
        let last = &nova.see::<Last>().0;
        let tool = view.editor().tool();
        // Only when it was just taken: in the pane beside it another one may be in the hand.
        let new = self.seen.as_ref().is_none_or(|it| it.tool != tool);
        if let Some(at) = MORE.iter().position(|it| new && it.2 == Command::Tool(tool)) {
            last.set(at);
        }
        let seen = Seen { last: last.get(), ..self.sees(view, hand_, size, wide, agent) };
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        let (framed, here, larger) = (seen.framed, self.here, nova.larger());
        // By something else, or on another side: it goes there. When the drawing moves it stays by what it belongs to.
        let from = self.seen.as_ref().and_then(|it| it.beside.as_ref()?.at).filter(|_| *self.side.borrow() != had);
        let by = from
            .zip(seen.beside.as_ref().and_then(|it| it.at))
            .map(|(from, to)| Vec2::new((from[0] - to[0]) as f32, (from[1] - to[1]) as f32));
        let (name, icon, command) = MORE[seen.last];
        let last_on = command == Command::Tool(tool);
        let says = seen.says.clone();
        let asks =
            if seen.chosen > 0 { "Ask an agent about what is chosen" } else { "Ask an agent about this drawing" };
        ui!(retain doc, self.at =>
            <div class="canvas-around" class:canvas-begun={self.begun}>
                if let Some(top) = seen.empty {
                    <p class="canvas-hint" style={format!("top: {}px", top as f32 / larger)}>"Draw, or "<button class="canvas-asks" on:click={Press::clone(&asks_for(thing))}>"say what to draw"</button></p>
                }
                if let Some([x, y]) = seen.hand {
                    <div class="canvas-agent" style={format!("transform: translate({}px, {}px)", x as f32 / larger, y as f32 / larger)} aria-hidden="true"><i:hand/><span>"Nova"</span></div>
                }
                if let Some(it) = &seen.beside {
                    <div class="glass canvas-beside" class:canvas-low={it.at.is_none()} role="toolbar" aria-label="How it looks" exit={ExitTransition::class("bye")}
                        style={it.at.map(|[x, y]| format!("left: {}px; top: {}px", x as f32 / larger, y as f32 / larger)).unwrap_or_default()}
                        on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>
                        {|doc: &mut Document, at| beside(doc, at, thing, &it.is, it.at.is_some())}
                    </div>
                }
                if seen.lost {
                    <button class="glass clear act canvas-back" class:canvas-under={!seen.low} on:click={Press::clone(&on(thing, |doc, view| _ = sight::shows_all(doc, view)))}>"Back to the drawing"</button>
                }
                if let Some([back, again]) = seen.steps {
                    <div class="glass canvas-steps" class:canvas-high={!seen.low} role="toolbar" aria-label="Steps" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>
                        <button class="icon canvas-tool" disabled={!back} aria-label="Undo" title={title("Undo", Command::Undo)} on:click={Press::clone(&on(thing, |doc, view| _ = view.run(doc, Command::Undo)))}><i:undo/></button>
                        <button class="icon canvas-tool" disabled={!again} aria-label="Redo" title={title("Redo", Command::Redo)} on:click={Press::clone(&on(thing, |doc, view| _ = view.run(doc, Command::Redo)))}><i:redo/></button>
                    </div>
                }
                if let Some((zoom, low)) = seen.zoom {
                    <div class="glass canvas-sight" class:canvas-high={!low} role="toolbar" aria-label="How one sees it" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>
                        if seen.frames {
                            <button id={format!("canvas-frames-{thing}")} class="act bare canvas-word" aria-haspopup="menu" title="Go to a frame" on:click={Press::clone(&on(thing, move |doc, view| goes_to(doc, view, thing)))}>"Frames"</button>
                        }
                        <button id={format!("canvas-zoom-{thing}")} class="act bare canvas-word canvas-zoom" aria-haspopup="menu" title="How large one sees it" on:click={Press::clone(&on(thing, move |doc, view| sights(doc, view, thing)))}>{format!("{zoom}%")}</button>
                        <button id={format!("canvas-out-{thing}")} class="act bare canvas-word" aria-haspopup="menu" title="As a picture or a file" on:click={Press::clone(&press(move |n| n.menu(Under::Node(format!("canvas-out-{thing}")), "Export", out::ways(thing).collect())))}>"Export"</button>
                    </div>
                }
                if let Some([x, y]) = seen.decides {
                    <div class="glass canvas-decides" role="group" aria-label="A change that is proposed" style={format!("left: {}px; top: {}px", x as f32 / larger, y as f32 / larger)}
                        on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>
                        <span>"Take this change?"</span>
                        <button class="act bare" on:click={Press::clone(&press(move |n| sketch::leaves(n, thing)))}>"Leave"</button>
                        <button class="act main" on:click={Press::clone(&press(move |n| sketch::takes(n, thing)))}>"Take"</button>
                    </div>
                }
                if seen.keys {
                    <div class="glass canvas-keys" class:canvas-under={seen.zoom.is_some_and(|it| !it.1)} role="dialog" aria-label="All keys" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>{|doc: &mut Document, at| list::draw(doc, at, thing)}</div>
                }
                if here && seen.decides.is_none() {
                    <div class="glass canvas-bar" role="toolbar" aria-label="What one draws with" on:pointerdown={|_: &mut Document, ev: &mut Event| ev.keep_focus()}>
                        for (at, (name, icon, command)) in TOOLS.into_iter().enumerate(), key = at {
                            <button class="icon canvas-tool" class:on={is_on(at, tool, framed)} aria-pressed={is_on(at, tool, framed).to_string()} aria-label={name} title={title(name, command)}
                                on:click={Press::clone(&on(thing, move |doc, view| takes(doc, view, at == FRAME, command)))}><i:{icon}/></button>
                        }
                        <button class="icon canvas-tool canvas-last" class:on={last_on} aria-pressed={last_on.to_string()} aria-label={name} title={title(name, command)}
                            on:click={Press::clone(&on(thing, move |doc, view| takes(doc, view, false, command)))}><i:{icon}/></button>
                        <button id={format!("canvas-more-{thing}")} class="icon canvas-tool canvas-more" aria-haspopup="menu" aria-label="More to draw with" title="More to draw with"
                            on:click={Press::clone(&on(thing, move |doc, _| others(doc, thing)))}><i:{Icon::ChevronDown12}/></button>
                        <button class="act bare canvas-ask" aria-label={asks} title={asks} on:click={Press::clone(&asks_for(thing))}><i:message-square/>if let Some(says) = &says { <span>{says}</span> }</button>
                    </div>
                }
            </div>
        );
        if let Some((node, by)) = glass(doc).zip(by).filter(|(node, _)| Some(*node) == stood) {
            glide::goes(doc, node, by, glide::SLIDES);
        }
        self.wide = wide;
        self.seen = Some(seen);
    }

    /// Until when the glass is away. It lay over what one had just drawn above.
    fn rests(&self, view: &CanvasView, hand_: &Hand, now: f64, goes: bool) -> Option<f64> {
        let it = view.editor();
        if hand_.draws.get() || it.editing().is_some() || it.moving() || goes {
            return Some(now + RESTS);
        }
        let drawn = hand_.drawn.get().map(|it| it + RESTS);
        self.away.get().into_iter().chain(drawn).reduce(f64::max).filter(|it| *it > now)
    }

    fn sees(&self, view: &CanvasView, hand_: &Hand, size: DVec2, wide: f64, agent: Option<DVec2>) -> Seen {
        let it = view.editor();
        let (tool, camera) = (it.tool(), it.camera());
        let lost = !hand_.down.get()
            && size.x > 1.0
            && it.doc().content().is_some_and(|all| apart(&all, &camera.visible(size)));
        let revision = it.doc().revision();
        let known = self.frames.get().filter(|it| it.0 == revision).map(|it| it.1);
        let known = hand_.frames.are_there().or(known);
        let frames = known.unwrap_or_else(|| !frames::all(it.doc()).is_empty());
        self.frames.set(Some((revision, frames)));
        let low = size.x >= if frames { FRAMED } else { BESIDE };
        let roof = roof(low);
        let writes = tool == Tool::Draw || tool == Tool::Highlight;
        let chosen = it.overlay().selection.as_ref().filter(|_| !it.selection().is_empty() && !draws(tool));
        let beside = if !self.here || hand_.down.get() || self.away.get().is_some() {
            *self.side.borrow_mut() = None;
            None
        } else if let Some(chosen) = chosen {
            let all = chosen.corners.map(|it| camera.to_view(it));
            let ends = |of: fn(&DVec2) -> f64| {
                let all = all.iter().map(of);
                (all.clone().fold(f64::MAX, f64::min), all.fold(f64::MIN, f64::max))
            };
            let ((left, right), (top, bottom)) = (ends(|it| it.x), ends(|it| it.y));
            let half = wide / 2.0 + 8.0;
            let middle = ((left + right) / 2.0).clamp(half.min(size.x / 2.0), (size.x - half).max(size.x / 2.0));
            let level = ((top + bottom - HIGH) / 2.0).clamp(roof, (size.y - FOOT - HIGH).max(roof));
            let by = |side| match side {
                Side::Above => (middle, top - FAR - HIGH),
                Side::Below => (middle, bottom + NEAR),
                Side::Right => (right + NEAR + wide / 2.0, level),
                Side::Left => (left - NEAR - wide / 2.0, level),
            };
            let fits = |side: &Side| {
                let (x, y) = by(*side);
                let across = matches!(side, Side::Above | Side::Below) || x >= half && x + half <= size.x;
                across && y >= roof && y + HIGH + FOOT <= size.y
            };
            let mut stands = self.side.borrow_mut();
            let has = stands
                .as_ref()
                .filter(|has| has.0 == it.selection() && has.1 == camera.zoom && fits(&has.2))
                .map(|has| has.2);
            let side = has.or_else(|| {
                let mut there = vec![];
                it.doc().query(camera.visible(size), &mut there);
                super::goes_through(there.len());
                let is_edge = |id: Id| {
                    let frame = it.doc().parent(id).and_then(|it_| frames::of(it.doc(), it_));
                    frame.is_some_and(|it| it.edge == id)
                };
                let lies = there.iter().filter(|id| !is_edge(**id));
                let lies = lies.filter(|id| {
                    it.doc().shape(**id).is_some_and(|it| !matches!(it.kind, Shape::Group | Shape::Arrow(_)))
                });
                let lies: Vec<_> = lies
                    .map(|id| it.doc().bounds(*id))
                    .map(|it| (camera.to_view(it.origin()), camera.to_view(it.max())))
                    .collect();
                let covers = |side: Side| {
                    let (x, y) = by(side);
                    let long = |from: f64, to: f64, a: f64, b: f64| (to.min(b) - from.max(a)).max(0.0);
                    let one = |(from, to): &(DVec2, DVec2)| {
                        long(x - wide / 2.0, x + wide / 2.0, from.x, to.x) * long(y, y + HIGH, from.y, to.y)
                    };
                    lies.iter().map(one).sum::<f64>()
                };
                SIDES.into_iter().filter(fits).min_by(|a, b| covers(*a).total_cmp(&covers(*b)))
            });
            *stands = side.map(|side| (it.selection().to_vec(), camera.zoom, side));
            let (x, y) = side.map_or((middle, roof), by);
            let mut is = it.inspect();
            // One sees through a frame.
            is.has.fill &= !frames::are_chosen(&it);
            Some(Beside { at: Some([x.round() as i32, y.round() as i32]), is })
        } else {
            writes.then(|| Beside { at: None, is: it.inspect() })
        };
        let at_it = hand_.down.get() || it.editing().is_some();
        let empty = (self.here && !at_it && !self.begun).then(|| {
            let (middle, step) = (size.y / 2.0, PAPER_SPACING * camera.zoom);
            // A row runs through the middle, or half way beside it.
            let off = (middle - dots(size, step).y).rem_euclid(step);
            let up = if off < step / 4.0 || off > step * 0.75 { step / 2.0 } else { 0.0 };
            (middle - up).round() as i32
        });
        let hand = agent.map(|it| camera.to_view(it)).map(|it| [it.x.round() as i32, it.y.round() as i32]);
        let decides = hand_.sketch.get().map(|all| {
            let (from, to) = (camera.to_view(all.origin()), camera.to_view(all.max()));
            let half = (DECIDES / 2.0 + 8.0).min(size.x / 2.0);
            let x = ((from.x + to.x) / 2.0).clamp(half, (size.x - half).max(half));
            let above = from.y - NEAR - HIGH - 8.0;
            let y = if above >= roof { above } else { to.y + NEAR };
            [x.round() as i32, y.clamp(roof, (size.y - FOOT).max(roof)).round() as i32]
        });
        let steps =
            (self.here && self.begun && decides.is_none()).then(|| [Command::Undo, Command::Redo].map(|to| it.can(to)));
        let zoom = it.doc().content().map(|_| ((camera.zoom * 100.0).round() as i32, low));
        let says = match it.selection().len() {
            _ if size.x < TIGHT => None,
            0 => Some("Ask".to_owned()),
            _ if size.x < SLIM => Some("Ask".into()),
            1 if low && frames::chosen(&it).is_some() => Some("Ask about this frame".into()),
            1 => Some("Ask about this".into()),
            many => Some(format!("Ask about {many}")),
        };
        Seen {
            tool,
            framed: frames::is_tool(hand_, tool),
            last: NOTE,
            says,
            beside,
            lost,
            empty,
            hand,
            chosen: it.selection().len(),
            zoom,
            steps,
            low,
            frames,
            keys: hand_.keys.get(),
            decides,
        }
    }
}

/// Whoever has this in the hand draws with it next, also right beside what is chosen.
pub fn draws(tool: Tool) -> bool {
    !matches!(tool, Tool::Select | Tool::Hand)
}

/// A press on what stands around the drawing does this to it.
#[track_caller]
pub fn on(thing: ThingId, does: impl Fn(&mut Document, &CanvasView) + 'static) -> Press {
    let does = Rc::new(does);
    press(move |n| {
        let does = does.clone();
        n.later(move |doc, _| {
            if let Some(view) = by_name(doc, thing) {
                frames::shuts(doc, &view);
                does(doc, &view);
            }
        });
    })
}

fn asks_for(thing: ThingId) -> Press {
    press(move |n| asks::asks(n, thing))
}

pub fn apart(a: &DRect, b: &DRect) -> bool {
    a.x > b.x + b.w || b.x > a.x + a.w || a.y > b.y + b.h || b.y > a.y + a.h
}

fn is_on(at: usize, tool: Tool, framed: bool) -> bool {
    match tool {
        Tool::Select | Tool::Lasso | Tool::Hand => at == 0,
        _ if framed => at == FRAME,
        _ => at != FRAME && TOOLS[at].2 == Command::Tool(tool),
    }
}

/// The key of the drawing for it, and none that the window has.
fn keys(command: Command) -> String {
    command.hint().filter(|it| !out::is_of_the_window(it)).unwrap_or_default()
}

fn title(name: &str, command: Command) -> String {
    let keys = if name == TOOLS[FRAME].0 { "F".into() } else { keys(command) };
    format!("{name} {keys}").trim_end().into()
}

fn takes(doc: &mut Document, view: &CanvasView, frame: bool, command: Command) {
    frames::takes(doc, view, frame, command);
    view.focus(doc);
}

fn others(doc: &mut Document, thing: ThingId) {
    let line = move |at: usize| {
        let (name, icon, command) = MORE[at];
        let it = item(icon, name, move |n| {
            n.my::<Last>().0.set(at);
            n.later(move |doc, _| {
                if let Some(view) = by_name(doc, thing) {
                    takes(doc, &view, false, command);
                }
            });
        });
        it.keys(&keys(command))
    };
    hand(doc, move |n| {
        sets::looks(n, thing, move |n, sets| {
            let all = (0..MARKER).map(line).chain([MenuItem::separator()]).chain((MARKER..MORE.len()).map(line));
            let all = all.chain([MenuItem::separator()]).chain(sets).collect();
            n.menu(Under::Node(format!("canvas-more-{thing}")), "More to draw with", all);
        });
    });
}

/// The zoom of the window has the usual keys, so here each stands with the one that it has.
fn sights(doc: &mut Document, view: &CanvasView, thing: ThingId) {
    let chosen = !view.editor().selection().is_empty();
    let line = |(name, command): (&str, Command)| -> MenuItem {
        let keys = command.hint().filter(|it| !out::is_of_the_window(it)).unwrap_or_default();
        let it = out::does(thing, name, MenuCommand::Run(command)).keys(&keys);
        if matches!(command, Command::ZoomIn | Command::ZoomOut) { it.keep_open() } else { it }
    };
    let all = SIGHTS.into_iter().filter(|it| chosen || it.1 != Command::ZoomToSelection).map(line);
    let by_hand = view.editor().doc().meta().look == Look::Sketch;
    let (name, to) = if by_hand { ("Plain letters", Look::Clean) } else { ("Handwriting", Look::Sketch) };
    let writes = on(thing, move |doc, view| {
        // A change may have been proposed since this was opened.
        if may(doc, view) {
            view.edit(doc, |it, m| it.run_measured(Command::Look(to), &mut names::AsSeen(m)));
        }
        view.focus(doc);
    });
    let writes = MenuItem::new(name).on_click(move |doc| writes.now(doc));
    let writes = may(doc, view).then(|| [MenuItem::separator(), writes]);
    let all = all.chain(writes.into_iter().flatten()).chain([MenuItem::separator(), out::keys(thing)]).collect();
    hand(doc, move |n| n.menu(Under::Node(format!("canvas-zoom-{thing}")), "How one sees it", all));
}

/// Each by its name, as one reads them.
fn goes_to(doc: &mut Document, view: &CanvasView, thing: ThingId) {
    let lines = {
        let it = view.editor();
        let line = |frame: frames::Frame| {
            let goes = on(thing, move |doc, view| {
                frames::goes(doc, view, frame.id);
                view.focus(doc);
            });
            MenuItem::new(nova_model::clip(&frames::called(it.doc(), &frame), 40)).on_click(move |doc| goes.now(doc))
        };
        frames::in_order(it.doc()).into_iter().map(line).collect()
    };
    hand(doc, move |n| n.menu(Under::Node(format!("canvas-frames-{thing}")), "Frames", lines));
}

/// All that is chosen gets this colour, each on the ground that it has, as one step.
fn paints(doc: &mut Document, view: &CanvasView, color: Color, ground: Option<Ground>) {
    view.edit(doc, |it, m| {
        let all: Vec<_> = it.selection().to_vec();
        if all.is_empty() {
            return it.set_style(StyleEdit::Color(color), m);
        }
        let of = |id| it.doc().shape(id).map_or(Ground::None, |it| colors::of(&it.kind));
        let all: Vec<_> = all.into_iter().map(|id| (id, ground.unwrap_or_else(|| of(id)))).collect();
        let mut step = it.batch(m);
        for (id, ground) in all {
            for edit in colors::edits(color, ground) {
                _ = step.restyle(&[id], edit);
            }
        }
    });
}

fn beside(doc: &mut Document, at: NodeId, thing: ThingId, is: &Inspect, chosen: bool) -> NodeId {
    let theme = Theme::new(true);
    let (ground, now) = colors::shown(is);
    let sets = |edit: StyleEdit| on(thing, move |doc, view| view.set_style(doc, edit));
    let color = now.unwrap_or_default();
    // A second press takes it away again.
    let grounds = |to: Ground| {
        let to = if ground == to { Ground::None } else { to };
        on(thing, move |doc, view| paints(doc, view, color, Some(to)))
    };
    let (thick, lines) = if is.has.ink { (is.ink, INKS) } else { (is.width, LINES) };
    let width = |to| if is.has.ink { StyleEdit::InkSize(to) } else { StyleEdit::Width(to) };
    let has_line = is.has.ink || is.has.stroke;
    let words = is.has.text && !is.has.stroke;
    // A picture has no colour.
    let colored = has_line || is.has.text;
    ui!(retain doc, at =>
        <div class="canvas-parts">
            if colored {
                <span class="canvas-part" role="group" aria-label="Colour">
                    for swatch in colors::ALL, key = swatch.index() {
                        <button class="canvas-color" class:on={now == Some(Color::Swatch(swatch))} aria-pressed={(now == Some(Color::Swatch(swatch))).to_string()} aria-label={swatch.label().into_owned()} title={swatch.label().into_owned()}
                            style={format!("--color: {}", theme.ink(Color::Swatch(swatch)).to_rgba8())}
                            on:click={Press::clone(&on(thing, move |doc, view| paints(doc, view, Color::Swatch(swatch), None)))}></button>
                    }
                </span>
            }
            if chosen && is.has.fill {
                <span class="canvas-part" role="group" aria-label="Ground">
                    <button class="icon canvas-small" class:on={ground == Ground::Thin} aria-pressed={(ground == Ground::Thin).to_string()} aria-label="Filled" title="Filled" on:click={Press::clone(&grounds(Ground::Thin))}><i:filled/></button>
                    <button class="icon canvas-small" class:on={ground == Ground::Solid} aria-pressed={(ground == Ground::Solid).to_string()} aria-label="Solid" title="Solid" on:click={Press::clone(&grounds(Ground::Solid))}><i:full/></button>
                </span>
            }
            if has_line {
                <span class="canvas-part" role="group" aria-label="Line">
                    for (at, (name, to)) in lines.into_iter().enumerate(), key = at {
                        <button class="icon canvas-small" class:on={thick == Some(to)} aria-pressed={(thick == Some(to)).to_string()} aria-label={name} title={name} on:click={Press::clone(&sets(width(to)))}><span class="canvas-line" style={format!("height: {}px", 1.5 + 1.75 * at as f32)}></span></button>
                    }
                </span>
            }
            if words {
                <span class="canvas-part" role="group" aria-label="Size">
                    for (sign, name, to) in SIZES, key = sign {
                        <button class="icon canvas-small" class:on={is.size == Some(to)} aria-pressed={(is.size == Some(to)).to_string()} aria-label={name} title={name} on:click={Press::clone(&sets(StyleEdit::FontSize(to)))}>{sign}</button>
                    }
                </span>
            }
            if chosen {
                <button class="icon canvas-small" aria-haspopup="menu" aria-label="What else" id={format!("canvas-else-{thing}")} title="What else" on:click={Press::clone(&on(thing, move |doc, view| {
                    let facts = view.editor().menu();
                    out::menu(doc, thing, Under::Node(format!("canvas-else-{thing}")), &facts);
                }))}><i:more-horizontal/></button>
            }
        </div>
    )
}
