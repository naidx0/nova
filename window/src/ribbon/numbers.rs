//! The four rows that `ribbon.wgsl` reads: how large the place is, which piece of the ribbon is seen there, and where its words
//! stand. Everything else of it is the same everywhere and stands in the program.

/// Where words stand: there the ribbon goes.
#[derive(Clone, Copy)]
pub enum Words {
    Nowhere,
    /// On the left, as in a head.
    Beside,
    /// Below. They begin so many px above the lower edge: 52 on a card, 76 on one that invites, 64 in a narrow head.
    Below(f64),
    /// All over it, in a place that is low. It is there as a shade.
    Over,
}

#[derive(Clone, Copy)]
pub struct Ask {
    pub wide: f64,
    pub high: f64,
    /// Device px in one logical px.
    pub scale: f64,
    pub words: Words,
    /// Samples along each edge of a dot: 3 at rest, 2 while it moves.
    pub samples: f64,
    /// How much of it is there. Less than 1 while it still grows.
    pub whole: f64,
    /// Without it a slow change shows its steps. Nothing but a test takes it away.
    pub grain: bool,
}

const GRAIN: f64 = 0.03;

pub fn record(ask: &Ask) -> [[f32; 4]; 4] {
    // A long place leaves the beginning to its words.
    let long = ask.wide > ask.high * 2.6;
    let across = if long { 0.52 } else { 0.3 };
    // So far away that its arch is all there. A sign has only a piece of it.
    let away = if long {
        1.45
    } else if ask.high < 100.0 {
        1.0
    } else {
        1.3
    };
    // And there the end on the left goes on.
    let longer = 1.0 + 0.9 * ((ask.wide / ask.high).powf(0.72) / 1.34 - 1.0).max(0.0);
    let words = match ask.words {
        Words::Nowhere => [0.0, 1.0, 1.0, 0.0],
        Words::Beside => [0.2, 0.62, 0.06, 1.0],
        // Everywhere the same, so that what stands at the right can be read as well.
        Words::Over => [-1.0, -0.5, 0.35, 0.0],
        Words::Below(high) => [(0.5 - high / ask.high).max(0.0), 1.0 - high / ask.high, 0.06, 0.0],
    };
    [
        [ask.wide, ask.high, ask.scale, ask.samples],
        [across, 0.1, 3.0 * longer, 1.0 - ask.whole],
        words,
        [if ask.grain { GRAIN } else { 0.0 }, away, 0.0, 0.0],
    ]
    .map(|row| row.map(|it| it as f32))
}
