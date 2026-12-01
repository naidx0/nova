//! Inline atoms in a text area: a `[[...]]` token the owner's hook names draws as a chip (icon, label, optional x) and
//! moves, selects and deletes as one character, while the text keeps the token (copy and send are unchanged). The chip
//! is laid out as a run of no-break spaces as wide as it, so wrapping keeps it whole and the caret steps over it.

use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{div, px, AnyElement, App, Font, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, TextRun, Window};

use crate::controls::{fade_listener, hover_mix, hover_state, mix};
use crate::icons::icon;
use crate::theme::ActiveTheme;
use crate::units::{hair, u};

/// Which theme token colours a chip (T13): a file stays grey; a skill, a command and a slash entry each carry a tint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AtomTone {
    #[default]
    File,
    Skill,
    Command,
    Slash,
}

impl AtomTone {
    /// The theme token's ink for this tone (None: the grey chip).
    pub fn ink(self, t: &crate::theme::Theme) -> Option<gpui::Hsla> {
        match self {
            AtomTone::File => None,
            AtomTone::Skill => Some(t.tag_skill),
            AtomTone::Command => Some(t.tag_command),
            AtomTone::Slash => Some(t.tag_slash),
        }
    }
}

/// What a token draws as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Atom {
    pub icon: &'static str,
    pub label: SharedString,
    pub tone: AtomTone,
    /// An x on the chip takes the token out of the text.
    pub removable: bool,
}

/// From a whole token (`[[...]]`) to its chip; None leaves the token as text.
pub type AtomHook = Rc<dyn Fn(&str) -> Option<Atom>>;
/// What dropped or pasted files become in the text (inserted at the caret as a word).
pub type PathsHook = Rc<dyn Fn(&[PathBuf], &mut App) -> String>;

/// The tokens of `text` the hook names, in order, with their byte ranges. No hook: none.
pub fn find(text: &str, hook: Option<&AtomHook>) -> Vec<(Range<usize>, Atom)> {
    let Some(hook) = hook else { return Vec::new() };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("[[").map(|a| from + a) {
        let Some(end) = text[at + 2..].find("]]").map(|e| at + 2 + e + 2) else { break };
        let inner = &text[at + 2..end - 2];
        match (!inner.contains('\n') && !inner.contains("[[")).then(|| hook(&text[at..end])).flatten() {
            Some(a) => {
                out.push((at..end, a));
                from = end;
            }
            None => from = at + 1,
        }
    }
    out
}

// The chip (the message's inline chip: 22 high, a full pill as BRAND.md 6 and 14 ask of every chip, glyph 12, label
// 14), and its 1 px margin in its run. The pad is 8 so the glyph clears the round cap.
const PAD: f32 = 8.0;
const ICON: f32 = 12.0;
const GAP: f32 = 5.0;
const X: f32 = 16.0;
const X_PAD: f32 = 3.0;
const BORDER: f32 = 0.5;
pub(crate) const MARGIN: f32 = 1.0;
/// Glue: the line breaker never breaks inside or beside a chip's run.
const SPACE: char = '\u{a0}';

/// A chip's width for a label `label_w` wide: the whole label in whole pixels (no cap: names showed cut, ticket 1043)
/// and the hairline border on each side, which takes from the label's box.
pub(crate) fn chip_width(label_w: Pixels, removable: bool) -> Pixels {
    u(PAD + ICON + GAP) + label_w.ceil() + hair(BORDER) * 2. + if removable { u(X_PAD + X + X_PAD) } else { u(PAD) }
}

fn width_of(text: &str, font: &Font, size: Pixels, window: &Window) -> Pixels {
    let run = TextRun { len: text.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
    window.text_system().shape_line(SharedString::from(text.to_string()), size, &[run], None).width
}

/// One atom as laid out: its token in the text, its run in the shown text, and the run's width.
pub(crate) struct Slot {
    pub stored: Range<usize>,
    /// Its run, after a line break when the chip starts a row (`lead` bytes, 0 or 1).
    pub shown: Range<usize>,
    pub lead: usize,
    pub atom: Atom,
    pub width: Pixels,
}

/// The text as laid out: each atom's token replaced by its run of no-break spaces.
#[derive(Default)]
pub(crate) struct Mirror {
    pub text: String,
    pub slots: Vec<Slot>,
}

impl Mirror {
    pub fn plain(text: &str) -> Self {
        Self { text: text.to_string(), slots: Vec::new() }
    }

    /// `found` laid as runs of `space`-wide no-break spaces, each at least its chip's `widths` plus the margins; an atom
    /// whose `breaks` entry is true starts a new row (a line break before its run, inside its slot).
    pub fn new(text: &str, found: Vec<(Range<usize>, Atom)>, widths: impl Fn(&Atom) -> Pixels, space: Pixels, breaks: &[bool]) -> Self {
        if found.is_empty() || space < px(1.) {
            return Self::plain(text);
        }
        let mut out = String::with_capacity(text.len());
        let mut slots = Vec::new();
        let mut at = 0;
        for (i, (r, atom)) in found.into_iter().enumerate() {
            out.push_str(&text[at..r.start]);
            let n = (f32::from(widths(&atom) + u(2. * MARGIN)) / f32::from(space)).ceil().max(1.) as usize;
            let start = out.len();
            let lead = usize::from(breaks.get(i).copied().unwrap_or(false));
            if lead == 1 {
                out.push('\n');
            }
            out.extend(std::iter::repeat_n(SPACE, n));
            slots.push(Slot { stored: r.clone(), shown: start..out.len(), lead, atom, width: space * n as f32 });
            at = r.end;
        }
        out.push_str(&text[at..]);
        Self { text: out, slots }
    }

    /// Lays `text` out in `font` at `size`, its chip labels a size smaller, each chip at most `max` wide (a name wider
    /// than the line ends in an ellipsis), the atoms `breaks` names starting a row.
    pub fn build(text: &str, found: Vec<(Range<usize>, Atom)>, font: &Font, size: Pixels, max: Option<Pixels>, breaks: &[bool], window: &Window) -> Self {
        if found.is_empty() {
            return Self::plain(text);
        }
        let label = size - u(1.);
        let space = width_of(&SPACE.to_string(), font, size, window);
        let max = max.map(|m| (m - u(2. * MARGIN) - space).max(px(0.)));
        Self::new(
            text,
            found,
            |a| {
                let w = chip_width(width_of(&a.label, font, label, window), a.removable);
                max.map_or(w, |m| w.min(m))
            },
            space,
            breaks,
        )
    }

    /// A text offset in the shown text (inside a token: its nearer edge).
    pub fn shown(&self, o: usize) -> usize {
        Self::map(o, self.slots.iter().map(|s| (&s.stored, &s.shown)))
    }

    /// A shown offset in the text (inside a chip: its nearer edge).
    pub fn stored(&self, o: usize) -> usize {
        Self::map(o, self.slots.iter().map(|s| (&s.shown, &s.stored)))
    }

    fn map<'a>(o: usize, pairs: impl Iterator<Item = (&'a Range<usize>, &'a Range<usize>)>) -> usize {
        let mut shift = 0isize;
        for (from, to) in pairs {
            if o >= from.end {
                shift += to.len() as isize - from.len() as isize;
            } else if o > from.start {
                return if o - from.start < from.end - o { to.start } else { to.end };
            } else {
                break;
            }
        }
        (o as isize + shift).max(0) as usize
    }

    /// The atom whose chip covers shown offset `o` (strictly inside its run).
    pub fn inside(&self, o: usize) -> Option<&Slot> {
        self.slots.iter().find(|s| s.shown.start < o && o < s.shown.end)
    }
}

/// The chip of atom `n` in area `area_id`, `width` wide and `height` high, `alpha` of the way in (a new mention chip
/// fades in over 120 ms, BRAND 19); its x runs `on_remove`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chip(
    area_id: u64,
    n: usize,
    atom: &Atom,
    width: Pixels,
    height: Pixels,
    label_size: Pixels,
    alpha: f32,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let ink = atom.tone.ink(&t);
    let mut d = div()
        .debug_selector(move || format!("text-atom-{n}"))
        .opacity(alpha)
        .w(width)
        .h(height)
        .pl(u(PAD))
        .pr(if atom.removable { u(X_PAD) } else { u(PAD) })
        .flex()
        .items_center()
        .gap(u(GAP))
        .rounded_full()
        .bg(ink.map_or(t.fill, |c| c.opacity(0.14)))
        .border(hair(BORDER))
        .border_color(ink.map_or(t.border_control, |c| c.opacity(0.4)))
        .child(icon(atom.icon, ICON, ink.unwrap_or(t.text2)))
        .child(
            div()
                .debug_selector(move || format!("text-atom-label-{n}"))
                .flex_1()
                .min_w(px(0.))
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(label_size)
                .line_height(u(20.).min(height))
                .text_color(ink.unwrap_or(t.text1))
                .child(atom.label.clone()),
        );
    if atom.removable {
        let id = gpui::ElementId::Name(format!("text-atom-x-{area_id}-{n}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        d = d.child(
            div()
                .id(id)
                .debug_selector(move || format!("text-atom-x-{n}"))
                .flex_none()
                .ml(u(X_PAD - GAP))
                .size(u(X))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_remove(window, cx);
                })
                .child(icon("x", 12., mix(t.text3, t.text1, h))),
        );
    }
    d.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook() -> AtomHook {
        Rc::new(|tok: &str| tok.strip_prefix("[[+").and_then(|s| s.strip_suffix("]]")).map(|n| Atom { icon: "file", label: n.to_string().into(), tone: AtomTone::File, removable: true }))
    }

    #[test]
    fn tokens_the_hook_names_are_atoms_and_the_rest_is_text() {
        let text = "a [[+x.csv]] [[nope]] [[[+y.png]] [[+\nz]]";
        let found: Vec<&str> = find(text, Some(&hook())).into_iter().map(|(r, _)| &text[r]).collect();
        assert_eq!(found, ["[[+x.csv]]", "[[+y.png]]"]);
        assert!(find(text, None).is_empty(), "no hook: every token is text");
    }

    #[test]
    fn offsets_map_both_ways_and_snap_out_of_a_chip() {
        let text = "ab [[+x.csv]] cd";
        let m = Mirror::new(text, find(text, Some(&hook())), |_| u(20.), u(4.), &[]);
        // 20 + 2 margins over 4 px spaces: 6 no-break spaces (2 bytes each) for the 10-byte token.
        assert_eq!(m.slots[0].shown, 3..15);
        assert_eq!(m.text.chars().filter(|c| *c == SPACE).count(), 6);
        assert_eq!((m.shown(3), m.shown(13), m.shown(16)), (3, 15, 18));
        assert_eq!((m.stored(15), m.stored(18)), (13, 16));
        assert_eq!((m.shown(5), m.shown(12)), (3, 15), "inside a token: the nearer edge");
        assert_eq!((m.stored(5), m.stored(13)), (3, 13), "inside a chip: the nearer edge");
        assert!(m.inside(9).is_some() && m.inside(3).is_none() && m.inside(15).is_none());
    }
}
