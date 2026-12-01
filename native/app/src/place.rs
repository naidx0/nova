//! Window restore: the window opens where the person left it, as a Mac app's frame autosave does. The frame (and
//! whether it was zoomed or full screen) is noted as it changes, kept in memory, and written to `ui-settings.json`
//! once, when the app quits. A saved frame that no display still shows (a monitor unplugged) or that is smaller than
//! the window's minimum is ignored and the window opens centred, as on a first launch.

use gpui::{point, px, size, Bounds, Pixels, Size, WindowBounds};
use std::sync::Mutex;

/// The `ui-settings.json` key.
pub const KEY: &str = "window.place";

/// How much of the title strip must sit on some display for a saved frame to be used: enough to grab and drag it.
const GRAB: f32 = 80.0;
const STRIP: f32 = 28.0;

static LAST: Mutex<Option<String>> = Mutex::new(None);

/// `win|max|full x y w h`, in points.
pub fn encode(b: WindowBounds) -> String {
    let (tag, r) = match b {
        WindowBounds::Windowed(r) => ("win", r),
        WindowBounds::Maximized(r) => ("max", r),
        WindowBounds::Fullscreen(r) => ("full", r),
    };
    let f = |p: Pixels| f32::from(p).round() as i64;
    format!("{tag} {} {} {} {}", f(r.origin.x), f(r.origin.y), f(r.size.width), f(r.size.height))
}

/// The saved frame, if it is well formed, at least `min`, and its title strip shows on one of `displays`. A frame
/// larger than the display it sits on is shrunk to fit it.
pub fn decode(s: &str, displays: &[Bounds<Pixels>], min: Size<Pixels>) -> Option<WindowBounds> {
    let mut it = s.split_whitespace();
    let tag = it.next()?;
    let n: Vec<f32> = it.map(|v| v.parse::<f32>().ok()).collect::<Option<_>>()?;
    let [x, y, w, h] = n[..] else { return None };
    if !(w.is_finite() && h.is_finite() && x.is_finite() && y.is_finite()) || w < f32::from(min.width) || h < f32::from(min.height) {
        return None;
    }
    let on = displays.iter().find(|d| {
        let (dx, dy, dw, dh) = (f32::from(d.origin.x), f32::from(d.origin.y), f32::from(d.size.width), f32::from(d.size.height));
        let across = (x + w).min(dx + dw) - x.max(dx);
        let down = (y + STRIP).min(dy + dh) - y.max(dy);
        across >= GRAB.min(w) && down >= STRIP / 2.0
    })?;
    let r = Bounds { origin: point(px(x), px(y)), size: size(px(w.min(f32::from(on.size.width))), px(h.min(f32::from(on.size.height)))) };
    match tag {
        "win" => Some(WindowBounds::Windowed(r)),
        "max" => Some(WindowBounds::Maximized(r)),
        "full" => Some(WindowBounds::Fullscreen(r)),
        _ => None,
    }
}

/// Notes the window's frame as it changes (cheap: no file is written until [`save`]).
pub fn note(b: WindowBounds) {
    *LAST.lock().unwrap() = Some(encode(b));
}

/// Writes the last noted frame. Called once, as the app quits.
pub fn save() {
    if let Some(s) = LAST.lock().unwrap().take() {
        nova_scenes::pages::foundations::settings::set(KEY, &s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }
    }
    const MIN: Size<Pixels> = Size { width: px(640.), height: px(480.) };

    #[test]
    fn a_window_reopens_where_it_was_left() {
        let screens = [r(0., 0., 1512., 982.)];
        for b in [WindowBounds::Windowed(r(100., 60., 1200., 800.)), WindowBounds::Maximized(r(10., 30., 900., 700.)), WindowBounds::Fullscreen(r(0., 0., 1512., 982.))] {
            assert_eq!(decode(&encode(b), &screens, MIN), Some(b), "{}", encode(b));
        }
        // On a second display to the left of the main one (negative x).
        let two = [r(0., 0., 1512., 982.), r(-1920., 0., 1920., 1080.)];
        let left = WindowBounds::Windowed(r(-1500., 100., 1000., 700.));
        assert_eq!(decode(&encode(left), &two, MIN), Some(left));
    }

    #[test]
    fn a_frame_no_display_shows_opens_centred_instead() {
        let screens = [r(0., 0., 1512., 982.)];
        // The display it was on is gone.
        assert_eq!(decode("win -1500 100 1000 700", &screens, MIN), None);
        // Only a sliver of the title strip shows: it could not be grabbed.
        assert_eq!(decode("win 1480 100 1000 700", &screens, MIN), None);
        assert_eq!(decode("win 100 975 1000 700", &screens, MIN), None);
        // Smaller than the window's minimum, or not a frame at all.
        assert_eq!(decode("win 100 100 300 200", &screens, MIN), None);
        for bad in ["", "win", "win 1 2 3", "tab 0 0 800 600", "win a b c d", "win NaN 0 800 600"] {
            assert_eq!(decode(bad, &screens, MIN), None, "{bad:?}");
        }
        // Larger than the display now: shrunk to fit it, kept where it was.
        assert_eq!(decode("win 0 0 3000 2000", &screens, MIN), Some(WindowBounds::Windowed(r(0., 0., 1512., 982.))));
    }
}
