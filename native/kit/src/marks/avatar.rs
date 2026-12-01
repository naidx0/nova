//! People and workspaces. Pilots have eyes; people and workspaces never do, so a glance tells an
//! agent from a person.
//!
//! - A person is a disc in one of the twelve bright colours the Pilots wear ([`person_fill`]) with initials (one or
//!   two letters) in the Pilots' dark eye ink ([`initials_ink`]), sized as a share of the disc; a person's real photo
//!   wins over the disc. Inter's cap band centres on the line box, so flex centring is optical centring
//!   (`center.rs`); the web uses `text-box: trim-both cap alphabetic` for the same result.
//! - A workspace is a rounded square tile in a palette fill with a white mark (no eyes, 2 to 4 bars),
//!   one white initial, or the workspace's own image cropped to the tile.

use super::bot_alloc::OFFERED_COLOURS;
use super::palette::{self, hash, Swatch, PALETTE};
use super::spec::{Family, MarkSpec, Rng, Weight};

/// Initials as a share of the disc: two letters, one letter.
pub const INITIALS_TWO: f32 = 0.38;
pub const INITIALS_ONE: f32 = 0.46;
/// Initials weight (TOKENS 1.5: about 10/600 in a 26 px disc).
pub const INITIALS_WEIGHT: u16 = 600;
/// Workspace tile corner radius as a share of the tile (TOKENS: 26 px tile, radius 6).
pub const TILE_RADIUS: f32 = 0.24;
/// Workspace mark size as a share of the tile.
pub const TILE_MARK: f32 = 0.62;

/// One or two letters for a name: first and last word ("Priya Shah" PS), the first two letters of
/// a single word ("Jordan" JO), the local part of an email ("jordan.lee@x.com" JL). Letters only,
/// upper case; a name with no letters gives "?".
pub fn initials(name: &str) -> String {
    let local = name.split('@').next().unwrap_or(name);
    let words: Vec<Vec<char>> = local
        .split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-' | '+'))
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<Vec<char>>())
        .filter(|w| !w.is_empty())
        .collect();
    let up = |c: char| c.to_uppercase().collect::<String>();
    match words.as_slice() {
        [] => "?".into(),
        [w] => {
            // Scripts without case (CJK) read best as one character.
            if !w[0].is_alphabetic() || w[0].is_uppercase() == w[0].is_lowercase() {
                up(w[0])
            } else {
                w.iter().take(2).map(|c| up(*c)).collect()
            }
        }
        [first, .., last] => format!("{}{}", up(first[0]), up(last[0])),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Avatar {
    pub initials: String,
    pub swatch: usize,
}

impl Avatar {
    /// A person: the colour comes from the stable `id`, so renaming keeps the colour.
    pub fn person(id: &str, name: &str) -> Self {
        Avatar { initials: initials(name), swatch: (hash(id) % PALETTE.len() as u64) as usize }
    }
    /// A colour the person picked (stored on the profile), instead of the one from the id.
    pub fn with_swatch(mut self, swatch: usize) -> Self {
        self.swatch = swatch % PALETTE.len();
        self
    }
    pub fn fill(&self) -> u32 {
        palette::swatch(self.swatch).fill
    }
    /// Font size in px for a disc of `size` px, on a half pixel.
    pub fn font_px(&self, size: f32) -> f32 {
        let share = if self.initials.chars().count() > 1 { INITIALS_TWO } else { INITIALS_ONE };
        ((size * share) * 2.0).round() / 2.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LogoContent {
    Mark(MarkSpec),
    Letter(String),
    /// The workspace's own image, drawn by the caller and clipped to the tile.
    Image,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Logo {
    pub content: LogoContent,
    pub swatch: usize,
}

impl Logo {
    /// The default for a new workspace: a mark generated from its id.
    pub fn workspace(id: &str) -> Self {
        let h = hash(id);
        Logo { content: LogoContent::Mark(logo_mark(h)), swatch: (h % PALETTE.len() as u64) as usize }
    }
    pub fn letter(id: &str, name: &str) -> Self {
        let l = initials(name).chars().next().unwrap_or('?').to_string();
        Logo { content: LogoContent::Letter(l), swatch: (hash(id) % PALETTE.len() as u64) as usize }
    }
    pub fn fill(&self) -> Swatch {
        palette::swatch(self.swatch)
    }
}

/// A person's default colour in a workspace: an index into [`palette::all`], always one of the twelve the Pilots wear
/// ([`super::bot_alloc::OFFERED_COLOURS`], one bright value in both themes, in order round the hue wheel). People take
/// colours in the order they joined (`roster`; a key not in it joins last), so a newcomer never changes an earlier
/// person's. Each takes the hue `key` (their stable id) hashes to, or the next free one round the wheel; the first six
/// take every other hue (the first person's side of the wheel), so no two of them sit side by side, the next six take
/// the hues between, and a thirteenth starts the wheel again.
pub fn person_colour(key: &str, roster: &[&str]) -> usize {
    let n = OFFERED_COLOURS.len();
    let mut worn = vec![false; n];
    let mut side = None;
    let mut placed: Vec<&str> = Vec::with_capacity(roster.len() + 1);
    for k in roster.iter().copied().chain(std::iter::once(key)) {
        if placed.contains(&k) {
            continue;
        }
        placed.push(k);
        if worn.iter().all(|w| *w) {
            worn.fill(false);
            side = None;
        }
        let start = (hash(k) % n as u64) as usize;
        let side = *side.get_or_insert(start % 2);
        let round = (0..n).map(|i| (start + i) % n);
        let c = round.clone().find(|&c| c % 2 == side && !worn[c]).or_else(|| round.clone().find(|&c| !worn[c])).unwrap_or(start);
        if k == key {
            return OFFERED_COLOURS[c];
        }
        worn[c] = true;
    }
    OFFERED_COLOURS[(hash(key) % n as u64) as usize]
}

/// [`person_colour`]'s value: the bright colour a person's disc is filled with, in both themes.
pub fn person_fill(key: &str, roster: &[&str]) -> u32 {
    colour_fill(person_colour(key, roster))
}

/// The bright value of colour `c` (one of [`super::bot_alloc::OFFERED_COLOURS`]): a person's disc in that colour, in
/// both themes, whether it came from [`person_colour`] or the person picked it.
pub fn colour_fill(c: usize) -> u32 {
    palette::swatch(c).ink_light
}

/// The ink a person's initials take on `fill`: the Pilots' dark eye ink ([`palette::SHAPE_EYE`]) on a person's bright
/// colour, white on any other fill (a workspace's, a house colour a person picked).
pub fn initials_ink(fill: u32) -> u32 {
    if is_person_colour(fill) {
        palette::SHAPE_EYE
    } else {
        0xffffff
    }
}

/// Whether `fill` is one of the twelve bright colours a person wears ([`person_fill`], [`colour_fill`]).
pub fn is_person_colour(fill: u32) -> bool {
    let fill = super::own::colour(fill);
    OFFERED_COLOURS.iter().any(|&c| colour_fill(c) == fill)
}

/// A logo mark: 2 to 4 stripes (they must read at 20 px inside a tile), any angle, regular or bold.
/// Tile stripes, not the Pilot face (#347).
pub fn logo_mark(seed: u64) -> MarkSpec {
    let mut r = Rng::new(seed ^ 0x6c6f_676f);
    let lines = r.pick(&[(2u8, 25), (3, 50), (4, 25)]);
    let angle = r.pick(&[(-45.0f32, 25), (0.0, 30), (45.0, 25), (90.0, 20)]);
    let weight = r.pick(&[(Weight::Regular, 60), (Weight::Bold, 40)]);
    MarkSpec::new(Family::Lines, lines, angle, seed).weight(weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// People wear the Pilots' bright colours: in a workspace of twelve each person wears an offered colour of their
    /// own, the same one every time; a newcomer changes no one's colour and wears an offered one too. The planted
    /// control: two people whose keys hash to one colour still wear two.
    #[test]
    fn people_wear_the_offered_colours_one_each_in_a_workspace() {
        let keys: Vec<String> = (0..12).map(|i| format!("person-{i}")).collect();
        let roster: Vec<&str> = keys.iter().map(String::as_str).collect();
        let worn: Vec<usize> = roster.iter().map(|k| person_colour(k, &roster)).collect();
        assert!(worn.iter().all(|c| OFFERED_COLOURS.contains(c)), "every person wears an offered colour: {worn:?}");
        let mut apart = worn.clone();
        apart.sort_unstable();
        apart.dedup();
        assert_eq!(apart.len(), roster.len(), "twelve people, twelve colours: {worn:?}");
        assert_eq!(worn, roster.iter().map(|k| person_colour(k, &roster)).collect::<Vec<_>>(), "the same every time");
        let mut grown = roster.clone();
        grown.push("newcomer");
        assert_eq!(worn, roster.iter().map(|k| person_colour(k, &grown)).collect::<Vec<_>>(), "a newcomer changes no one's colour");
        assert!(OFFERED_COLOURS.contains(&person_colour("newcomer", &grown)), "the thirteenth wears an offered colour");
        assert_eq!(person_colour("newcomer", &roster), person_colour("newcomer", &grown), "a key outside the roster joins last");
        let n = OFFERED_COLOURS.len() as u64;
        let twin = (0..).map(|i| format!("twin-{i}")).find(|k| hash(k) % n == hash("first") % n).expect("a key that hashes alike");
        let pair = ["first", twin.as_str()];
        assert_ne!(person_colour("first", &pair), person_colour(&twin, &pair), "control: two people who hash alike wear two colours");
    }

    /// Whether two offered colours sit side by side on the twelve-colour wheel (it closes: pink meets orange).
    fn neighbours(a: usize, b: usize) -> bool {
        let n = OFFERED_COLOURS.len();
        let at = |c: usize| OFFERED_COLOURS.iter().position(|&o| o == c).expect("an offered colour");
        let d = (at(a) + n - at(b)) % n;
        d == 1 || d == n - 1
    }

    /// People who share a workspace wear hues apart: in every workspace the first six to join wear six hues no two of
    /// which sit side by side on the wheel, and the next to join changes none of them. The planted controls: the check
    /// catches neighbours, round the wheel's end too, and lets one hue between pass.
    #[test]
    fn the_first_six_people_never_wear_neighbouring_hues() {
        assert!(neighbours(OFFERED_COLOURS[10], OFFERED_COLOURS[11]) && neighbours(OFFERED_COLOURS[11], OFFERED_COLOURS[0]), "control: neighbours are caught");
        assert!(!neighbours(OFFERED_COLOURS[0], OFFERED_COLOURS[2]), "control: one hue between is apart");
        for w in 0..200 {
            let keys: Vec<String> = (0..6).map(|i| format!("w{w}-person-{i}")).collect();
            let roster: Vec<&str> = keys.iter().map(String::as_str).collect();
            let worn: Vec<usize> = roster.iter().map(|k| person_colour(k, &roster)).collect();
            for i in 0..worn.len() {
                for j in i + 1..worn.len() {
                    let (a, b) = (palette::swatch(worn[i]).name, palette::swatch(worn[j]).name);
                    assert!(worn[i] != worn[j] && !neighbours(worn[i], worn[j]), "workspace {w}: {} wears {a}, {} wears {b}", roster[i], roster[j]);
                }
            }
            let mut grown = roster.clone();
            grown.push("newcomer");
            assert_eq!(worn, roster.iter().map(|k| person_colour(k, &grown)).collect::<Vec<_>>(), "workspace {w}: a newcomer changes no one's colour");
        }
    }

    /// A person's initials take the Pilots' dark eye ink on their bright fill and hold 4.5:1 on all twelve; white stays
    /// on any other fill. The planted control: white initials would fall under 4.5:1 on the bright set.
    #[test]
    fn a_persons_initials_take_the_pilot_eyes_dark_ink() {
        let mut weakest = f32::MAX;
        for c in OFFERED_COLOURS {
            let fill = palette::swatch(c).ink_light;
            assert_eq!(initials_ink(fill), palette::SHAPE_EYE, "{}: the eyes' dark ink", palette::swatch(c).name);
            weakest = weakest.min(palette::contrast(initials_ink(fill), fill));
        }
        assert!(weakest >= 4.5, "the initials hold 4.5:1 on every person's colour ({weakest:.2})");
        assert_eq!(initials_ink(crate::theme::avatar::MAX), 0xffffff, "white on a fill that is not a person's colour");
        let white = OFFERED_COLOURS.iter().map(|&c| palette::contrast(0xffffff, palette::swatch(c).ink_light)).fold(f32::MAX, f32::min);
        assert!(white < 4.5, "control: white initials fall under 4.5:1 on the bright set ({white:.2})");
        let fill = person_fill("u_1", &[]);
        assert!(is_person_colour(fill), "a person drawn from their id wears an offered colour");
        assert_eq!(initials_ink(fill), palette::SHAPE_EYE, "and carries the dark initials");
    }
}
