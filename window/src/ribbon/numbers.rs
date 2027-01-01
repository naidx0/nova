//! The four rows that `ribbon.wgsl` reads: how large the place is, where in it the ribbon begins and ends, and where its words
//! stand. Everything else of it is the same everywhere and stands in the program.

/// Where words stand: there the ribbon goes.
#[derive(Clone, Copy)]
pub enum Words {
    Nowhere,
    /// On the left.
    Beside,
    /// On the left, in a head that ends where its page does.
    Head,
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
    /// It goes out at the right edge, where the page ends. Otherwise it ends before.
    pub leaves: bool,
    /// Samples along each edge of a dot: 3 at rest, 2 while it moves.
    pub samples: f64,
    /// How much of it is there. Less than 1 while it still grows.
    pub whole: f64,
    /// Without it a slow change shows its steps. Nothing but a test takes it away.
    pub grain: bool,
}

const GRAIN: f64 = 0.03;
/// So far from the left the words of a head and of the set up go.
pub const NAMES: f64 = 208.0;

pub fn record(ask: &Ask) -> [[f32; 4]; 4] {
    // Its strands begin behind the longest name that stands there.
    let begins = if matches!(ask.words, Words::Beside | Words::Head) { NAMES } else { 0.0 };
    let free = if let Words::Below(words) = ask.words { ask.high - 0.8 * words } else { ask.high };
    // A high place has more room than the ribbon takes: it keeps its shape, in the middle of it.
    let tall = free.min(0.36 * ask.wide);
    let words = match ask.words {
        Words::Nowhere | Words::Beside | Words::Head => [2.0, 3.0, 1.0],
        // Everywhere the same, so that what stands at the right can be read as well.
        Words::Over => [-1.0, -0.5, 0.35],
        Words::Below(high) => [(0.5 - high / ask.high).max(0.0), 1.0 - high / ask.high, 0.06],
    };
    [
        [ask.wide, ask.high, ask.scale, ask.samples],
        [begins, ask.wide, 0.5 * (free - tall), tall],
        [words[0], words[1], words[2], 1.0 - ask.whole],
        [if ask.grain { GRAIN } else { 0.0 }, f64::from(u8::from(ask.leaves)), 0.0, 0.0],
    ]
    .map(|row| row.map(|it| it as f32))
}
