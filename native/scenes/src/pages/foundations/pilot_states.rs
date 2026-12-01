//! 003, the Pilot states sheet (a component spec page, no sidebar): the cast's shapes in every runtime state, each held
//! at a fixed moment so a shot is the same every time. The shape is whole and the same size in every state; the eyes
//! carry the state, and a busy one wears a corner badge: the thinking dots, the loading dot, a Z, an exclamation mark,
//! an arrow. The last column is the sidebar's size. Under them the cast, the twelve shapes, at every size it draws, the
//! sidebar's 20 to 28 px first.

use gpui::{div, App, InteractiveElement, ParentElement, Styled};
use nova_kit::marks::{paint, seed_with, MarkSpec, Shape, State, OFFERED_COLOURS};
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};

const LEFT: f32 = 64.0;
const TOP: f32 = 96.0;
const CELL: f32 = 104.0;
const ROW: f32 = 88.0;
const FACE: f32 = 56.0;
const SIDEBAR_FACE: f32 = 26.0;
/// The size ladder: every size a mark draws at, the sidebar's first, one row each, the cast across.
pub const LADDER: [f32; 8] = [20.0, 24.0, 26.0, 28.0, 16.0, 32.0, 40.0, 46.0];
const LADDER_STEP: f32 = 52.0;
const LADDER_GAP: f32 = 8.0;

/// The columns: what each shows, the state, and the moment it is held at (ms on the Pilot's clock).
pub const COLUMNS: [(&str, State, f32); 12] = [
    ("idle", State::Idle, 0.0),
    ("thinking", State::Thinking, 250.0),
    ("searching", State::Searching, 0.0),
    ("reading", State::Reading, 0.0),
    ("writing", State::Writing, 0.0),
    ("loading", State::Working, 530.0),
    ("waiting", State::Waiting, 0.0),
    ("error", State::Error, 0.0),
    ("done", State::Done, 0.0),
    ("asleep", State::Asleep, 0.0),
    ("handing off", State::HandingOff, 0.0),
    ("thinking, 26 px", State::Thinking, 250.0),
];
pub const WORK_AT: f32 = 2170.0;
pub const PARTY_AT: f32 = 1200.0;

/// The rows: four of the cast's shapes, each in an offered colour.
pub const ROWS: [(Shape, usize); 4] = [(Shape::Cloud, 17), (Shape::Hexagon, 5), (Shape::Star, 16), (Shape::Squircle, 3)];

pub fn page(cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let mut page = div()
        .relative()
        .size_full()
        .bg(t.bg)
        .child(div().absolute().left(u(LEFT)).top(u(40.)).child(label("Pilot states", Role::PAGE_TITLE, t.text1)));
    for (c, (name, _, _)) in COLUMNS.iter().enumerate() {
        page = page.child(div().absolute().left(u(LEFT + c as f32 * CELL)).top(u(TOP)).child(mono(name.to_string(), 12.0, t.text2)));
    }
    for (r, &(shape, colour)) in ROWS.iter().enumerate() {
        let swatch = nova_kit::marks::palette::swatch(colour);
        let y = TOP + 32.0 + r as f32 * ROW;
        for (c, &(_, state, at)) in COLUMNS.iter().enumerate() {
            let size = if c + 1 == COLUMNS.len() { SIDEBAR_FACE } else { FACE };
            let sel = format!("pilot-state-{r}-{c}");
            page = page.child(
                div()
                    .absolute()
                    .left(u(LEFT + c as f32 * CELL))
                    .top(u(y + (FACE - size) / 2.0))
                    .debug_selector(move || sel)
                    .child(paint::shape_at(shape, swatch, state, at, size, t.bg)),
            );
        }
    }
    let mut y = TOP + 32.0 + ROWS.len() as f32 * ROW;
    for (r, &size) in LADDER.iter().enumerate() {
        page = page.child(div().absolute().left(u(LEFT)).top(u(y + (size - 16.0) / 2.0)).child(mono(format!("{size} px"), 12.0, t.text2)));
        for (c, &shape) in Shape::ALL.iter().enumerate() {
            let colour = OFFERED_COLOURS[c % OFFERED_COLOURS.len()];
            let spec = MarkSpec::from_seed(seed_with(shape, 0)).colour(colour);
            let ink = nova_kit::icons::spec_ink(&spec, &t);
            let sel = format!("pilot-size-{r}-{c}");
            page = page.child(
                div()
                    .absolute()
                    .left(u(LEFT + 64.0 + c as f32 * LADDER_STEP))
                    .top(u(y))
                    .debug_selector(move || sel)
                    .child(paint::bot_face(&spec, size, State::Idle, ink, t.bg)),
            );
        }
        y += size + LADDER_GAP;
    }
    page
}

#[cfg(test)]
mod tests {
    use nova_kit::marks::{body, ribbons};

    #[test]
    fn the_turn_and_the_celebration_columns_hold_their_ribbons_out() {
        let seed = body::ribbon_seed(0.0);
        let into = ribbons::work_turn(seed, super::WORK_AT / 1000.0).expect("the work turn column is inside a turn");
        assert!(ribbons::work_pose(into).1 > 0.99, "with the band all the way out, {into} s in");
        let (party, _) = ribbons::done_cycle(seed, super::PARTY_AT / 1000.0);
        let (since, way) = party.expect("the celebrating column is inside a celebration");
        let (yaw, presence, _, _) = ribbons::done_pose(since, way);
        assert!(presence > 0.99 && yaw.cos() > 0.8, "with the cage out and the body facing front: {presence} {yaw}");
    }
}
