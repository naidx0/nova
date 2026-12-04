//! The homepage's sky (Good Company backgrounds/blend.js): day in light, night in dark. The app draws the generator's
//! renders (the plates); the numbers here are the generator's own, written by site/scripts/make-sky.mjs into
//! `sky_gen.rs`, never typed by hand.

#[path = "sky_gen.rs"]
mod gen;
pub use gen::{Preset, DAY, NIGHT};

/// The sky for the mode on screen.
pub fn preset(night: bool) -> &'static Preset {
    if night { &NIGHT } else { &DAY }
}

/// The colour under the plate while it draws: the day's pale blue stop (the site's `--plate`, #bfe1ff), and by night the
/// artwork's own darkest stop, #0c0c0c, as the site's `GROUND` (`site/src/sky/Plate.tsx`). Not the night `--plate`
/// (`var(--night)`, the book's #121212): the sky's last band is that stop, so a ground of the same colour never seams.
pub fn ground(night: bool) -> gpui::Hsla {
    let s = if night { NIGHT.stops[4] } else { DAY.stops[3] };
    gpui::Rgba { r: s[1], g: s[2], b: s[3], a: 1. }.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLEND: &str = include_str!("../../../docs/brand/concepts/good-company/backgrounds/blend.js");

    /// `name`'s colour stops in blend.js, as (position, r, g, b) in 0 to 1.
    fn stops_in(src: &str, name: &str) -> Vec<[f32; 4]> {
        let at = src.find(&format!("{name}:{{seed:")).unwrap_or_else(|| panic!("{name} in blend.js"));
        let body = &src[at..];
        let body = &body[body.find("stops:[").unwrap() + 7..];
        let body = &body[..body.find("]]").unwrap() + 1];
        body.split("],").map(|e| {
            let e = e.trim_matches(|c| c == '[' || c == ']');
            let (pos, hex) = e.split_once(',').unwrap();
            let hex = hex.trim_matches(|c| c == '\'' || c == '#');
            let ch = |i: usize| f32::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.;
            [pos.parse().unwrap(), ch(0), ch(2), ch(4)]
        }).collect()
    }

    /// Where `ours` and the generator's stops differ (beyond the four places the generated table keeps).
    fn differ(ours: &[[f32; 4]], theirs: &[[f32; 4]]) -> Vec<usize> {
        if ours.len() != theirs.len() {
            return vec![usize::MAX];
        }
        ours.iter().zip(theirs).enumerate().filter(|(_, (a, b))| a.iter().zip(b.iter()).any(|(x, y)| (x - y).abs() > 1e-4)).map(|(i, _)| i).collect()
    }

    /// The app's sky stops are the generator's, day and night, read from blend.js itself.
    #[test]
    fn the_sky_stops_are_the_generators() {
        assert_eq!(differ(DAY.stops, &stops_in(BLEND, "day")), Vec::<usize>::new(), "day");
        assert_eq!(differ(NIGHT.stops, &stops_in(BLEND, "night")), Vec::<usize>::new(), "night");
        const { assert!(DAY.streak > 0. && NIGHT.streak > 0., "the streaks are drawn") };
        // Control: a stop planted one shade off is caught.
        let mut planted = DAY.stops.to_vec();
        planted[2][1] += 0.01;
        assert_eq!(differ(&planted, &stops_in(BLEND, "day")), vec![2], "control: a planted change is caught");
    }

    /// The ground under the plate: the site's `--plate` by day (#bfe1ff), and by night the sky's own darkest stop
    /// (#0c0c0c), the site's `GROUND`, not the book's #121212 night.
    #[test]
    fn the_ground_is_the_plates_day_and_the_skys_darkest_band_by_night() {
        let rgb = |c: gpui::Hsla| {
            let c = gpui::Rgba::from(c);
            [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8)
        };
        assert_eq!(rgb(ground(false)), [0xbf, 0xe1, 0xff]);
        assert_eq!(rgb(ground(true)), [0x0c, 0x0c, 0x0c]);
    }
}
