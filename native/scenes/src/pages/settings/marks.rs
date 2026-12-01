//! Pilot marks for the mark editor (605b), the Look card (606) and the pilot rows, drawn by the
//! shared mark (`nova_kit::marks`, docs/redesign/MARKS.md). `draw_mark` is the one place a mark is
//! painted. Every Pilot wears the approved face (#347); the editor picks its colour.

use gpui::{AnyElement, App, Hsla};
use nova_kit::marks::{self, allocate, MarkSpec};
use nova_kit::ActiveTheme;

/// The mark editor (605b): the pilot's design in each offered colour. `selected` is the chosen
/// tile; `pinned` is the pilot's current mark, shown first and selected when the editor opens;
/// `seed` picks the design and the motion's phase (Shuffle draws a new one through `allocate`).
/// Pilots are always bare (#1041): there is no container to pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkEditor {
    pub selected: usize,
    pub seed: u64,
    pub pinned: Option<MarkSpec>,
}

impl Default for MarkEditor {
    fn default() -> Self {
        // The default look: the circle in ink, the motion phase from the high bits.
        let base: u64 = 0x5e5e_a2bd;
        Self { selected: 0, seed: base - base % marks::LOOK_SEEDS + marks::seed_with(marks::Shape::Circle, 0), pinned: None }
    }
}

/// The colours the editor offers, as colour indices: the eight Pilot swatches the bot marks draw in, ink first, then the
/// vivid row (owner, Nov 28 walk: "There's not enough colours to choose from").
pub fn offered() -> impl Iterator<Item = usize> {
    marks::OFFERED_COLOURS.iter().copied()
}

/// The shapes the editor offers: every Pilot shape, as indices into [`marks::Shape::ALL`].
pub fn shapes() -> std::ops::Range<usize> {
    0..marks::Shape::ALL.len()
}

impl MarkEditor {
    /// The editor opened on a pilot's current mark: it keeps its seed and design, and is the
    /// selected first tile, until a pick replaces the grid.
    pub fn for_mark(m: MarkSpec) -> Self {
        Self { selected: 0, seed: m.seed, pinned: Some(m) }
    }

    /// The pinned mark first (when there is one), then the face in each offered colour; the pinned
    /// colour's own tile is skipped so no two tiles repeat.
    pub fn tiles(&self) -> Vec<MarkSpec> {
        let pin = self.pinned.map(|p| marks::wearing(&p));
        let mut t: Vec<MarkSpec> = offered()
            .filter(|c| Some(*c) != pin)
            .map(|c| MarkSpec::from_seed(self.seed).colour(c))
            .collect();
        if let Some(p) = self.pinned {
            t.insert(0, p);
        }
        t
    }

    /// A new seed from the generator's allocation against the workspace's other pilots: the
    /// motion's phase changes (the face is shared), and the grid starts over.
    pub fn shuffle(&mut self, taken: &[MarkSpec]) {
        let cand = allocate(taken, self.seed.wrapping_add(1)).seed;
        // The look rides the seed: never land on a (shape, swatch) another Pilot wears, and always change the shape
        // (review of PR 1292: the legacy allocation knew nothing of pairs).
        use nova_kit::marks::{look_of, next_free_shape, seed_with, swatch_of_colour, LOOK_SEEDS};
        let looks: Vec<_> = taken.iter().map(look_of).collect();
        let now = self.chosen();
        let s = swatch_of_colour(now.swatch_index()).unwrap_or_else(|| look_of(&now).1);
        let (from, cs) = look_of(&MarkSpec::from_seed(cand));
        let d = next_free_shape(from, look_of(&now).0, s, &looks);
        self.seed = cand - cand % LOOK_SEEDS + seed_with(d, cs);
        self.selected = 0;
        self.pinned = None;
    }

    /// Picks the offered colour `c` (a swatch index): a colour pick replaces the grid like any
    /// other, so the pinned mark is spent and the chosen tile becomes the face in that colour.
    pub fn pick_colour(&mut self, c: usize) {
        self.pinned = None;
        self.selected = self.tiles().iter().position(|t| t.swatch_index() == c).unwrap_or(0);
    }

    /// The chosen colour tile.
    pub fn chosen(&self) -> MarkSpec {
        let t = self.tiles();
        t[self.selected.min(t.len() - 1)]
    }

    /// The chosen mark's shape, an index into [`shapes`] (the shape its seed carries).
    pub fn shape(&self) -> usize {
        marks::shape_of(&self.chosen()).index()
    }

    /// Picks shape `i`: the seed becomes that shape's look seed, keeping the chosen swatch, so the shape is saved with
    /// the mark's seed and every colour tile follows.
    pub fn pick_shape(&mut self, i: usize) {
        let swatch_of = |s: &MarkSpec| s.colour.and_then(marks::swatch_of_colour).unwrap_or_else(|| marks::pair_of(s).1);
        let seed_for = |s: &MarkSpec| marks::seed_with(marks::Shape::ALL[i % marks::Shape::ALL.len()], swatch_of(s));
        self.seed = seed_for(&self.chosen());
        self.pinned = self.pinned.map(|p| MarkSpec { seed: seed_for(&p), look: None, ..p });
    }
}

/// A colour choice (walk r6, owner, Nov 29 2026: "the colours don't look too HD"): a flat swatch, no hairline round it,
/// in a control-tall circle; the chosen one is ringed in its own colour two pixels wide with a clear gap, and the
/// pointer shows the ring in the control border. Whole pixels throughout.
pub fn colour_dot(sel: String, ink: Hsla, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
    use gpui::{div, prelude::FluentBuilder, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled};
    let t = cx.theme();
    let (hover, sel2) = (t.border_control, sel.clone());
    div()
        .id(gpui::ElementId::Name(sel.into()))
        .debug_selector(move || sel2.clone())
        .cursor_pointer()
        .size(nova_kit::u(nova_kit::controls::card::PILL_H))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border(nova_kit::u(2.))
        .border_color(if on { ink } else { gpui::transparent_black() })
        .when(!on, |d| d.hover(move |s| s.border_color(hover)))
        .child(div().size(nova_kit::u(super::general::ACCENT_DOT)).rounded_full().bg(ink))
}

/// The ink a swatch draws in this theme.
pub fn ink(spec: &MarkSpec, cx: &App) -> Hsla {
    nova_kit::icons::spec_ink(spec, cx.theme())
}

/// A Pilot's bot mark at rest in `size` px (bm3): the pair its spec's seed carries in its swatch.
pub fn draw_mark(spec: MarkSpec, size: f32, ink: Hsla, surface: Hsla) -> AnyElement {
    marks::paint::bot_face(&spec, size, marks::State::Idle, ink, surface)
}

/// The preset mark of a named pilot ("researcher").
pub fn preset(slug: &str) -> MarkSpec {
    marks::preset(slug).map(|p| p.spec).unwrap_or_else(|| MarkSpec::from_seed(marks::palette::hash(slug)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_picks_colours_of_the_one_face() {
        let mut e = MarkEditor::default();
        let tiles = e.tiles();
        assert_eq!(tiles.len(), offered().count());
        // Every tile is the same shape in its own swatch (the shared face is the seed's shape, the tile's colour pick
        // wins the swatch).
        let shape = marks::shape_of(&MarkSpec::from_seed(e.seed));
        for (i, t) in tiles.iter().enumerate() {
            assert_eq!(marks::shape_of(t), shape, "tile {i} draws another shape");
            assert_eq!(t.swatch_index(), offered().nth(i).unwrap());
        }
        // Contract change (Pilot shapes r3: no grey on offer; was graphite).
        assert_eq!(e.chosen().swatch_index(), offered().next().unwrap(), "a new pilot starts in the first offered colour");
        e.selected = 3;
        assert_eq!(e.chosen().swatch_index(), offered().nth(3).unwrap());
        let before = e.chosen();
        e.shuffle(&[preset("scout"), preset("atlas")]);
        assert_ne!(e.chosen().seed, before.seed, "shuffle draws a new seed");
        assert_eq!(e.selected, 0);
    }

    #[test]
    fn the_editor_opens_on_the_pilots_mark() {
        let own = preset("scout");
        let e = MarkEditor::for_mark(own);
        assert_eq!(e.chosen(), own, "the current mark is the selected tile");
        assert_eq!(e.tiles()[0], own);
        // Its colour's own tile is not repeated.
        let colours: Vec<usize> = e.tiles().iter().map(|m| m.swatch_index()).collect();
        let mut sorted = colours.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(colours.len(), sorted.len(), "two tiles share a colour");
        let mut e2 = e;
        e2.shuffle(&[]);
        assert!(e2.pinned.is_none(), "Shuffle replaces the grid");
    }

    /// Contract change (Pilot shapes): a new Pilot starts as the circle in the first offered colour (was bm3's Bell bot
    /// in graphite).
    #[test]
    fn a_new_pilot_starts_as_the_circle_in_the_first_offered_colour() {
        let m = MarkEditor::default().chosen();
        assert_eq!(marks::shape_of(&m), marks::Shape::Circle, "the default seed's shape");
        assert_eq!(m.swatch_index(), offered().next().unwrap(), "in the first offered colour");
    }

    /// Reviewer (PR 1092): the shape picked in the editor is the shape the core keeps (32-bit seed, Ui::set_mark).
    #[test]
    fn rev_a_picked_design_survives_the_saved_seed() {
        let mut bad = Vec::new();
        for k in 0..12u64 {
            let mut e = MarkEditor::default();
            for _ in 0..=k {
                e.shuffle(&[preset("scout"), preset("atlas")]);
            }
            for i in shapes() {
                e.pick_shape(i);
                assert_eq!(e.shape(), i, "the editor shows the pick");
                let saved = MarkSpec { seed: e.chosen().seed & 0xffff_ffff, ..e.chosen() };
                if marks::shape_of(&saved).index() != i {
                    bad.push((k, i, marks::shape_of(&saved).index()));
                }
            }
        }
        assert!(bad.is_empty(), "{} of 144 picks save another shape (shuffle, picked, saved): {:?}", bad.len(), &bad[..bad.len().min(6)]);
    }
}
