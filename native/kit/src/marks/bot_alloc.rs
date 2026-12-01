//! Pilot pair allocation (lanes/design/bots/README.md "Allocation", bm3): each new Pilot takes
//! a (design, swatch) pair not yet used in the workspace — 9 designs x 8 swatches = 72 pairs —
//! the least-used design then the least-used swatch so a workspace looks varied, and never the
//! newest neighbour's swatch while another pair remains. The pair rides the persisted mark's seed
//! (`pair_of` reads `seed % 80` back), so a Pilot keeps it across launches; a Pilot with no
//! stored mark keeps the pair its id's seed derives.

use super::bot_marks::BotDesign;
use super::shapes::Shape;
use super::spec::MarkSpec;

/// The pairs a workspace holds before it must reuse one.
pub const BOT_PAIRS: usize = BotDesign::ALL.len() * 8;

/// The Pilot palette's colour indices in `pilot_swatches()` order (ink, green, violet, orange,
/// teal, magenta, amber, cyan — blue and red stay out, MARKS.md).
pub const PILOT_COLOURS: [usize; 8] = [0, 1, 2, 3, 5, 6, 7, 9];

/// Every colour a Pilot may wear, the one list every colour picker reads (Pilot settings, the New Pilot look step,
/// onboarding): the twelve bright swatches ([`super::palette::BRIGHT`]), one value in both themes, each clearly apart
/// from every other side by side, in two rows of six round the hue wheel from orange to the pinks. Blue (the one signal)
/// and red (errors) stay out, and no grey. A colour this list dropped is worn as its nearest ([`WEARS`]).
pub const OFFERED_COLOURS: [usize; 12] = [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31];

/// The offered colour each colour index draws as (index = colour index): an offered colour is itself; a dropped one is
/// the offered colour nearest in hue (oklch, light and dark inks together), so a Pilot saved in it keeps its family:
/// orange and the coral to orange, amber to peach, the vivid amber to yellow, green to green, teal, the vivid teal and
/// emerald to mint, both cyans to cyan, violet and purple to lavender, magenta to fuchsia, the vivid pink to pink.
/// Graphite, a grey with no hue of its own, wears indigo, the cool hue it leans to after lavender, so the eight swatches
/// a seed names still draw eight colours (blue to indigo and red to orange, though a mark never wears those,
/// [`wearing`]).
pub const WEARS: [usize; super::palette::ALL] = [28, 24, 29, 20, 28, 25, 30, 21, 20, 26, 25, 29, 20, 25, 22, 31, 29, 23, 26, 30, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31];

/// The offered colour a mark draws in: its picked colour (never blue or red, MARKS.md), else the one its seed's pair
/// names, worn as [`WEARS`] says.
pub fn wearing(spec: &MarkSpec) -> usize {
    let blue_or_red = |c: &usize| matches!(super::palette::swatch(*c).name, "blue" | "red");
    let c = spec.colour.filter(|c| *c < super::palette::ALL && !blue_or_red(c)).unwrap_or_else(|| PILOT_COLOURS[pair_of(spec).1]);
    WEARS[c]
}

/// A stored mark's colour: the one kept beside its seed, else the one its seed's pair has always named, so a mark
/// stored before colours were kept reads exactly as it did.
pub fn stored_colour(seed: u32, colour: Option<u32>) -> usize {
    colour.map(|c| c as usize % super::palette::ALL).unwrap_or_else(|| PILOT_COLOURS[pair_of(&MarkSpec::from_seed(seed as u64)).1])
}

/// The (design, swatch) pair a Pilot's mark draws: `seed % 72` names it (`p % 9` the design,
/// `p / 9` the swatch), so the pair survives the profile's stored seed and the `marks.<slug>`
/// string alike, and a seed drawn from the Pilot's id derives a stable pair.
const DESIGNS: usize = BotDesign::ALL.len();

pub fn pair_of(spec: &MarkSpec) -> (BotDesign, usize) {
    let p = (spec.seed % BOT_PAIRS as u64) as usize;
    (BotDesign::ALL[p % DESIGNS], p / DESIGNS)
}

/// The seed a pair persists as; `pair_of` reads it back.
pub fn seed_of(design: BotDesign, swatch: usize) -> u64 {
    (swatch % 8) as u64 * DESIGNS as u64 + design.index() as u64
}

/// The Pilot swatch a colour index is, when it is one; a colour the Pilot palette does not
/// offer (a saved saturated-row index, blue or red) maps to nothing.
pub fn swatch_of_colour(colour: usize) -> Option<usize> {
    PILOT_COLOURS.iter().position(|&k| k == colour)
}

/// The pair a new Pilot takes: not one of `taken` while an unused pair remains, never
/// `previous`'s swatch (the Pilot made just before it) while another pair remains, the
/// least-used design then the least-used swatch, deterministic for the same input. Over 72
/// Pilots it reuses the least-used pair.
pub fn allocate_bot(taken: &[(BotDesign, usize)], previous: Option<usize>) -> (BotDesign, usize) {
    let all: Vec<(BotDesign, usize)> = BotDesign::ALL
        .iter()
        .flat_map(|d| (0..8).map(|s| (*d, s)))
        .collect();
    let free: Vec<(BotDesign, usize)> =
        all.iter().copied().filter(|p| !taken.contains(p)).collect();
    let space: &[(BotDesign, usize)] = if free.is_empty() { &all } else { &free };
    let ok: Vec<(BotDesign, usize)> = space
        .iter()
        .copied()
        .filter(|(_, s)| Some(*s) != previous)
        .collect();
    let space = if ok.is_empty() { space } else { &ok };
    let uses = |p: (BotDesign, usize)| taken.iter().filter(|t| **t == p).count();
    let design_uses = |d: BotDesign| taken.iter().filter(|t| t.0 == d).count();
    let swatch_uses = |s: usize| taken.iter().filter(|t| t.1 == s).count();
    *space
        .iter()
        .min_by_key(|&&(d, s)| (uses((d, s)), design_uses(d), swatch_uses(s), d.index(), s))
        .expect("72 pairs, never empty")
}

/// Shuffle's next design for a Pilot wearing swatch `s`: the first design from `from` on, in roster order and
/// wrapping, that is not `current` and whose pair with `s` no Pilot in `taken` wears; `from` when none is free.
pub fn next_free_design(from: BotDesign, current: BotDesign, s: usize, taken: &[(BotDesign, usize)]) -> BotDesign {
    (0..DESIGNS)
        .map(|k| BotDesign::ALL[(from.index() + k) % DESIGNS])
        .find(|d| *d != current && !taken.contains(&(*d, s)))
        .unwrap_or(from)
}

/// The seeds a Pilot's look cycles through: the colour pair (`seed % BOT_PAIRS`) under the shape (`seed / BOT_PAIRS`,
/// [`shape_of`]).
pub const LOOK_SEEDS: u64 = BOT_PAIRS as u64 * (Shape::ALL.len() as u64 + 1);

/// The shape each of the nine retired bot designs' seeds draws, so a Pilot picked before the shapes keeps a look.
const LEGACY: [Shape; DESIGNS] = [Shape::Circle, Shape::Squircle, Shape::Hexagon, Shape::Cloud, Shape::Blob, Shape::Diamond, Shape::Octagon, Shape::Star, Shape::Heart];

/// The Pilot shape a mark draws: `seed / BOT_PAIRS` names it (one past its index; 0, a seed from before the shapes,
/// draws its bot design's [`LEGACY`] shape). The colour pair below it is untouched, so no Pilot's colour moves.
pub fn shape_of(spec: &MarkSpec) -> Shape {
    let k = (spec.seed / BOT_PAIRS as u64 % (Shape::ALL.len() as u64 + 1)) as usize;
    if k == 0 { LEGACY[pair_of(spec).0.index()] } else { Shape::ALL[k - 1] }
}

/// The seed a (shape, swatch) look persists as; [`shape_of`] and [`pair_of`] read it back.
pub fn seed_with(shape: Shape, swatch: usize) -> u64 {
    (shape.index() as u64 + 1) * BOT_PAIRS as u64 + seed_of(BotDesign::ALL[0], swatch)
}

/// A mark's (shape, swatch) look.
pub fn look_of(spec: &MarkSpec) -> (Shape, usize) {
    (shape_of(spec), pair_of(spec).1)
}

/// The look a new Pilot takes, as [`allocate_bot`] over the shapes: not one of `taken` while one is free, never
/// `previous`'s swatch while another remains, the least-used shape then the least-used swatch.
pub fn allocate_look(taken: &[(Shape, usize)], previous: Option<usize>) -> (Shape, usize) {
    let all: Vec<(Shape, usize)> = Shape::ALL.iter().flat_map(|d| (0..8).map(|s| (*d, s))).collect();
    let free: Vec<(Shape, usize)> = all.iter().copied().filter(|p| !taken.contains(p)).collect();
    let space: &[(Shape, usize)] = if free.is_empty() { &all } else { &free };
    let ok: Vec<(Shape, usize)> = space.iter().copied().filter(|(_, s)| Some(*s) != previous).collect();
    let space = if ok.is_empty() { space } else { &ok };
    let uses = |p: (Shape, usize)| taken.iter().filter(|t| **t == p).count();
    let shape_uses = |d: Shape| taken.iter().filter(|t| t.0 == d).count();
    let swatch_uses = |s: usize| taken.iter().filter(|t| t.1 == s).count();
    *space.iter().min_by_key(|&&(d, s)| (uses((d, s)), shape_uses(d), swatch_uses(s), d.index(), s)).expect("96 looks, never empty")
}

/// Shuffle's next shape for a Pilot wearing swatch `s`, as [`next_free_design`] over the shapes.
pub fn next_free_shape(from: Shape, current: Shape, s: usize, taken: &[(Shape, usize)]) -> Shape {
    let n = Shape::ALL.len();
    (0..n).map(|k| Shape::ALL[(from.index() + k) % n]).find(|d| *d != current && !taken.contains(&(*d, s))).unwrap_or(from)
}

/// The mark the hire flow keeps on screen after the store made the Pilot: the editor's spec with the pair the
/// store allocated. The editor's own pair must never be written back over it (two default hires wore one mark).
pub fn hired_mark(stored: &MarkSpec, picked: &MarkSpec) -> MarkSpec {
    MarkSpec { seed: stored.seed, colour: stored.colour, ..*picked }
}
