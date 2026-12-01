//! 003c, the Pilot shapes sheet (a component spec page, no sidebar): the twelve shapes, each in one of the twelve
//! offered colours, at 40, 28 and 20 px; three of them (the cloud, the heart, the hexagon) thinking, loading, done and
//! asleep at 56 and 28 px, whole and the same size in every state with the state's corner badge; and a sidebar's Pilots
//! at 28 px, one in each of those states.

use gpui::{div, App, InteractiveElement, ParentElement, Styled};
use nova_kit::controls::card;
use nova_kit::marks::shapes::Shape;
use nova_kit::marks::{paint, palette, State, OFFERED_COLOURS};
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};

const LEFT: f32 = 64.0;
const TOP: f32 = 96.0;
const LABEL_W: f32 = 64.0;
const CELL: f32 = 104.0;
const ROW: f32 = 64.0;
const SIZES: [f32; 3] = [40.0, 28.0, 20.0];
const FACE: f32 = 56.0;
const SMALL_FACE: f32 = 28.0;
/// The sidebar strip: its rows, their face, and the strip's width and inset (a sidebar's Pilots section).
const STRIP_ROW: f32 = 48.0;
const STRIP_FACE: f32 = 28.0;
const STRIP_W: f32 = 280.0;
const STRIP_INSET: f32 = 16.0;

/// The states each of the three runs, and the moment each is held at (ms on a zero phase): a hop of the thinking dots,
/// the loading dot a third of the way round, done's happy arcs, asleep with two Zs rising.
const STATES: [(&str, State, f32); 4] = [("thinking", State::Thinking, 250.0), ("loading", State::Working, 530.0), ("done", State::Done, 0.0), ("asleep", State::Asleep, 0.0)];
const RUNNERS: [Shape; 3] = [Shape::Cloud, Shape::Heart, Shape::Hexagon];
/// The sidebar strip's Pilots: who, their shape, what they are doing and the state it shows.
const PILOTS: [(&str, Shape, &str, State, f32); 4] = [
    ("Lead", Shape::Cloud, "Thinking about the launch page", State::Thinking, 250.0),
    ("Scout", Shape::Hexagon, "Watching 2 pages", State::Working, 530.0),
    ("Shipper", Shape::Heart, "Done, 2m ago", State::Done, 0.0),
    ("Reviewer", Shape::Burst, "Asleep until 9:00", State::Asleep, 0.0),
];

fn colour_of(shape: Shape) -> usize {
    OFFERED_COLOURS[shape.index() % OFFERED_COLOURS.len()]
}

pub fn page(cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let x_of = |c: usize| LEFT + LABEL_W + c as f32 * CELL;
    let mut page = div()
        .relative()
        .size_full()
        .bg(t.bg)
        .child(div().absolute().left(u(LEFT)).top(u(40.)).child(label("Pilot shapes (r3)", Role::PAGE_TITLE, t.text1)));
    for (c, shape) in Shape::ALL.iter().enumerate() {
        page = page.child(div().absolute().left(u(x_of(c))).top(u(TOP)).child(mono(shape.name().to_string(), 12.0, t.text2)));
    }
    let mut y = TOP + 32.0;
    for (r, &size) in SIZES.iter().enumerate() {
        page = page.child(div().absolute().left(u(LEFT)).top(u(y + (SIZES[0] - 16.0) / 2.0)).child(mono(format!("{size} px"), 12.0, t.text2)));
        for (c, &shape) in Shape::ALL.iter().enumerate() {
            let sel = format!("shape-{r}-{c}");
            page = page.child(
                div()
                    .absolute()
                    .left(u(x_of(c)))
                    .top(u(y + (SIZES[0] - size) / 2.0))
                    .debug_selector(move || sel)
                    .child(paint::shape_at(shape, palette::swatch(colour_of(shape)), State::Idle, 0.0, size, t.bg)),
            );
        }
        y += ROW;
    }
    y += 16.0;
    for (g, &shape) in RUNNERS.iter().enumerate() {
        let x = x_of(g * STATES.len());
        page = page.child(div().absolute().left(u(x)).top(u(y)).child(label(shape.name().to_string(), Role::NAME, t.text1)));
        for (s, (name, _, _)) in STATES.iter().enumerate() {
            page = page.child(div().absolute().left(u(x + s as f32 * CELL)).top(u(y + 28.0)).child(mono(name.to_string(), 12.0, t.text2)));
        }
    }
    y += 56.0;
    for (r, &size) in [FACE, SMALL_FACE].iter().enumerate() {
        let band = if r == 0 { FACE } else { SMALL_FACE };
        page = page.child(div().absolute().left(u(LEFT)).top(u(y + (band - 16.0) / 2.0)).child(mono(format!("{size} px"), 12.0, t.text2)));
        for (g, &shape) in RUNNERS.iter().enumerate() {
            for (s, &(_, state, at)) in STATES.iter().enumerate() {
                let sel = format!("shape-state-{r}-{g}-{s}");
                page = page.child(
                    div()
                        .absolute()
                        .left(u(x_of(g * STATES.len() + s)))
                        .top(u(y + (band - size) / 2.0))
                        .debug_selector(move || sel)
                        .child(paint::shape_at(shape, palette::swatch(colour_of(shape)), state, at, size, t.bg)),
                );
            }
        }
        y += band + 24.0;
    }
    // A sidebar's Pilots at its size, on its own ground.
    page = page.child(div().absolute().left(u(LEFT)).top(u(y)).child(mono("sidebar, 28 px".to_string(), 12.0, t.text2)));
    y += 24.0;
    let mut strip = div().absolute().left(u(x_of(0))).top(u(y)).w(u(STRIP_W)).bg(t.sidebar).rounded(u(nova_kit::units::radius::CARD)).py(u(nova_kit::units::sp_4)).debug_selector(|| "shape-strip".to_string());
    for (i, &(name, shape, status, state, at)) in PILOTS.iter().enumerate() {
        let sel = format!("shape-strip-{i}");
        strip = strip.child(
            div()
                .w_full()
                .h(u(STRIP_ROW))
                .flex()
                .items_center()
                .gap(u(12.0))
                .px(u(STRIP_INSET))
                .debug_selector(move || sel)
                .child(paint::shape_at(shape, palette::swatch(colour_of(shape)), state, at, STRIP_FACE, t.sidebar))
                .child(card::title_detail(label(name.to_string(), Role::ROW, t.text1), Some(label(status.to_string(), Role::SECONDARY, t.text2)))),
        );
    }
    page.child(strip)
}
