//! What is written in a box, as one reads it. The file has it as one text, so a box stays one thing for the hand, for arrows
//! and for every step back. Bold words, which only an agent's steps make, are a name in the first line and below it what is
//! about that. Close up the name stands larger over the rest. From afar it stands there alone, as large as the box bears.

use std::collections::HashMap;

use stencil_canvas::editor::{Measure, StyleEdit};
use stencil_canvas::geom::{self, DRect};
use stencil_canvas::model::{Align, BoldSpans, Form, Id, Kind, Label, Look, Shape, Styled, Text, TextStyle, VAlign};
use stencil_canvas::text::{LINE_HEIGHT, MIN_SIZE};
use stencil_canvas::theme;
use stencil_math::DVec2;

/// So much larger than the rest a name is, and so much is between the two, in letters of the rest.
const LARGER: f32 = 1.2;
const BETWEEN: f64 = 0.3;
/// So far the words are from the corner of their box. The kit has less air in a low one, and names in a row stand in one line.
const INSET: f64 = 12.0;
/// So high words are when nobody says it.
const LETTERS: f32 = 18.0;
/// So many letters a name has at most. More is a sentence.
const NAME: usize = 40;
/// And so many when one sees it from afar.
const FEW: usize = 32;
/// From afar a name is at most this part of the width of its box, so that nearly all in boxes that are alike are alike.
const MOST: f64 = 0.23;
/// All names on a frame are equally large from afar, so the one that has the least room says how large. But no smaller than so
/// much of what they are close up, or nobody reads them. One without room for that is smaller alone.
const READ: f32 = 1.5;
/// So many lines a name on a frame has at most.
const ROWS: f64 = 2.0;
/// So wide a box is when nobody says it, by how many letters are in it: nearly all that have more than a name are alike, so
/// that they stand in a grid. With its words it gets higher.
const WIDE: [(usize, f64); 3] = [(NAME, 180.0), (200, 240.0), (usize::MAX, 320.0)];
const HIGH: f64 = 100.0;

fn bare(it: &str) -> String {
    it.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn label(it: &Kind) -> Option<&Label> {
    match it {
        Kind::Geo(it) if !it.form.is_open() => Some(&it.label),
        Kind::Polygon(it) => Some(&it.label),
        _ => None,
    }
}

fn label_mut(it: &mut Kind) -> Option<&mut Label> {
    match it {
        Kind::Geo(it) => Some(&mut it.label),
        Kind::Polygon(it) => Some(&mut it.label),
        _ => None,
    }
}

/// The name and what is about it, where it has both.
fn halves<'a>(text: &'a str, style: &TextStyle) -> Option<(&'a str, &'a str)> {
    let (name, about) = text.split_once('\n').filter(|_| style.bold)?;
    (!name.trim().is_empty() && !about.trim().is_empty()).then_some((name, about))
}

/// What it is called by: its name, or all of its words.
pub fn name(it: &Kind) -> Option<&str> {
    let both = label(it).and_then(|it| halves(&it.text, &it.style));
    both.map(|it| it.0).or_else(|| it.text())
}

/// How high the rest would be under a name that is so high.
fn under(name: f32) -> f32 {
    (name / LARGER).round()
}

/// How high the words are, without what a name has more. Nothing where there are none.
pub fn letters(it: &Label) -> Option<f32> {
    let alone = it.style.bold && halves(&it.text, &it.style).is_none();
    let high = if alone { under(it.style.size) } else { it.style.size };
    Some(high).filter(|_| !it.text.trim().is_empty())
}

fn is_name(it: &str) -> bool {
    !it.contains('\n') && (1..=NAME).contains(&it.trim().chars().count())
}

/// What is to be in a box, and how it is set.
pub struct Written {
    pub text: String,
    pub edits: Vec<StyleEdit>,
}

pub fn form(it: &Kind) -> Option<Form> {
    if let Kind::Geo(it) = it { Some(it.form) } else { None }
}

/// What a step writes into a box. `was`: what is in it. `words` without `about` leaves what is about it, and the other way
/// round, but nothing is about a thing without a name. What was not made by a step stays as it looks until something is said
/// about it.
pub fn written(
    form: Option<Form>,
    was: Option<&Label>,
    words: Option<&str>,
    about: Option<&str>,
    high: Option<f32>,
) -> Result<Written, String> {
    let is = was.map(|it| halves(&it.text, &it.style).unwrap_or((&it.text, "")));
    let (mut name, mut rest) = is.unwrap_or_default();
    if let Some(words) = words {
        // Who writes both into one means the same.
        let both = words.split_once('\n').filter(|it| about.is_none() && is_name(it.0) && !it.1.trim().is_empty());
        (name, rest) = both.unwrap_or((words, rest));
    }
    let rest = about.unwrap_or(rest).trim();
    if !rest.is_empty() && name.trim().is_empty() {
        return Err("about needs words: its name. \"about\": \"\" takes it away.".into());
    }
    let (has_both, note) = (!rest.is_empty(), form == Some(Form::Note));
    let was_named = was.is_none_or(|it| it.style.bold);
    let bold = has_both || !note && was_named && is_name(name);
    let high = high.or_else(|| was.and_then(letters)).or_else(|| (!note || has_both).then_some(LETTERS));
    let mut edits = vec![StyleEdit::Bold(bold)];
    // A way that somebody else set stays.
    if has_both || was.is_none_or(|it| halves(&it.text, &it.style).is_some()) {
        let left = has_both && matches!(form, Some(Form::Rect | Form::Cylinder | Form::Note));
        let (align, valign) = if left { (Align::Start, VAlign::Top) } else { (Align::Center, VAlign::Middle) };
        edits.extend([StyleEdit::Align(align), StyleEdit::VAlign(valign)]);
    }
    edits.extend(high.map(|it| StyleEdit::FontSize(if bold && !has_both { (it * LARGER).round() } else { it })));
    let text = if has_both { format!("{}\n{rest}", bare(name)) } else { name.to_owned() };
    Ok(Written { text, edits })
}

/// So large a box begins that has these words.
pub fn size(form: Form, it: &Written) -> DVec2 {
    let high = it.edits.iter().find_map(|it| if let StyleEdit::FontSize(it) = it { Some(*it) } else { None });
    let alone = !it.text.contains('\n') && it.edits.contains(&StyleEdit::Bold(true));
    let high = high.map_or(1.0, |it| f64::from(if alone { under(it) } else { it } / LETTERS)).max(1.0);
    if form == Form::Note {
        return DVec2::splat(160.0 * high);
    }
    let count = it.text.chars().count();
    let wide = WIDE.iter().find(|it| count <= it.0).map_or(HIGH, |it| it.1);
    DVec2::new(wide, HIGH) * high
}

/// The largest of these sizes that fits, or the least one.
fn largest(least: f32, most: f32, mut fits: impl FnMut(f32) -> bool) -> f32 {
    if fits(most) {
        return most;
    }
    let (mut good, mut bad) = (least, most);
    while bad - good > 0.5 {
        let size = f32::midpoint(good, bad);
        if fits(size) { good = size } else { bad = size }
    }
    good
}

fn set(style: &TextStyle) -> [TextStyle; 2] {
    let rest = TextStyle { bold: false, ..*style };
    [TextStyle { size: (style.size * LARGER).round(), bold: true, ..rest }, rest]
}

/// How high the name is, where the rest begins, and how large both are.
fn measured(
    (name, rest): (&str, &str),
    style: &TextStyle,
    look: Look,
    wide: Option<f64>,
    m: &mut dyn Measure,
) -> (f64, f64, DVec2) {
    let [a, b] = set(style);
    let (a, b) = (m.measure(Styled::plain(name, &a), look, wide), m.measure(Styled::plain(rest, &b), look, wide));
    let begins = a.y + BETWEEN * f64::from(style.size);
    (a.y, begins, DVec2::new(a.x.max(b.x), begins + b.y))
}

/// Words are as large as one sees them, so a box gets as high as its name and the rest need.
pub struct AsSeen<'a>(pub &'a mut dyn Measure);

impl Measure for AsSeen<'_> {
    fn measure(&mut self, text: Styled<'_>, look: Look, wide: Option<f64>) -> DVec2 {
        match halves(text.text, text.style) {
            Some(both) => measured(both, text.style, look, wide, self.0).2,
            None => self.0.measure(text, look, wide),
        }
    }
}

/// Where the name and the rest lie on a box, and how they are set.
#[derive(Clone, Copy)]
pub struct Laid([(TextStyle, DRect); 2]);

/// Close up. Nothing for one that has only words. Without room for them both get smaller.
pub fn near(it: &Kind, room: DRect, look: Look, m: &mut dyn Measure) -> Option<Laid> {
    let label = label(it)?;
    let both = halves(&label.text, &label.style)?;
    let mut style = label.style;
    style.size = largest(MIN_SIZE, style.size, |size| {
        measured(both, &TextStyle { size, ..style }, look, Some(room.w), m).2.y <= room.h + 0.5
    });
    if let Kind::Geo(it) = it
        && it.form == Form::Note
    {
        style.color = theme::note_ink(it.stroke.color);
    }
    let (high, begins, all) = measured(both, &style, look, Some(room.w), m);
    let over = match style.valign {
        VAlign::Top => 0.0,
        VAlign::Middle => (room.h - all.y) / 2.0,
        VAlign::Bottom => room.h - all.y,
    };
    let at_corner = style.align == Align::Start && style.valign == VAlign::Top;
    let by = if at_corner { (INSET - room.x).clamp(0.0, (room.x / 2.0).max(0.0)) } else { 0.0 };
    let (x, y, top) = (room.x + by, room.y + over.max(0.0) + by, VAlign::Top);
    let [a, b] = set(&style).map(|it| TextStyle { valign: top, ..it });
    let is = DRect { x, y, h: high, ..room };
    Some(Laid([(a, is), (b, DRect { y: y + begins, h: (all.y - begins).max(1.0), ..is })]))
}

/// What the two texts of a box are called while it is seen close up. No drawing has them.
pub fn texts(id: Id) -> [Id; 2] {
    [1, 2].map(|n| Id(id.0.wrapping_add(n)))
}

/// The box without its words, and those as two texts right over it.
pub fn pieces(it: &Shape, laid: &Laid) -> Vec<Shape> {
    let mut bare = it.clone();
    let text = label_mut(&mut bare.kind).map(|it| std::mem::take(&mut it.text)).unwrap_or_default();
    let (name, rest) = text.split_once('\n').unwrap_or_default();
    let mut all = vec![bare];
    for ((id, text), (style, lies)) in texts(it.id).into_iter().zip([name, rest]).zip(laid.0) {
        let at = DVec2::new(it.x, it.y) + DVec2::from_angle(it.rotation).rotate(lies.origin());
        let text = Text { text: text.into(), w: lies.w, h: lies.h, style, bold: BoldSpans::NONE, autosize: false };
        let of = Shape::new(id, it.index.clone(), Kind::Text(text));
        all.push(Shape { parent: it.parent, x: at.x, y: at.y, rotation: it.rotation, opacity: it.opacity, ..of });
    }
    all
}

/// In few words: all of them, or the first line, or what stands before the first sign in that, or its first words.
fn short(words: &str) -> String {
    let few = |it: &str| it.chars().count() <= FEW;
    let line = words.lines().map(bare).find(|it| !it.is_empty()).unwrap_or_default();
    if let Some(it) = [bare(words), line.clone()].into_iter().find(|it| few(it)) {
        return it;
    }
    const SIGNS: [&str; 8] = [": ", "; ", ". ", ", ", " (", " - ", " \u{2013} ", " \u{2014} "];
    let ends = SIGNS.iter().flat_map(|it| line.match_indices(it)).map(|it| it.0).filter(|at| *at > 2);
    if let Some(it) = ends.min().map(|at| &line[..at]).filter(|it| few(it)) {
        return it.to_owned();
    }
    let mut name = String::new();
    for word in line.split(' ') {
        if !name.is_empty() && !few(&format!("{name} {word}")) {
            break;
        }
        name = if name.is_empty() { word.to_owned() } else { format!("{name} {word}") };
    }
    name
}

/// How wide each bold letter is, in parts of its size. The kit would lay out each name a dozen times to find how large it can
/// be.
#[derive(Default)]
pub struct Widths(HashMap<char, f64>);

impl Widths {
    fn wide(&mut self, word: &str, look: Look, m: &mut dyn Measure) -> f64 {
        const SIZE: f32 = 100.0;
        let style = TextStyle { size: SIZE, bold: true, ..TextStyle::default() };
        let mut one = |it: char| {
            *self
                .0
                .entry(it)
                .or_insert_with(|| m.measure(Styled::plain(&it.to_string(), &style), look, None).x / f64::from(SIZE))
        };
        word.chars().map(&mut one).sum()
    }

    /// So large these words can be there, in no more rows than that and without a word in two of them.
    fn largest(&mut self, it: &Afar, most: f32, max_rows: f64, look: Look, m: &mut dyn Measure) -> f32 {
        let (words, room, least) = (&it.name, it.room, it.own);
        let space = self.wide(" ", look, m);
        let words: Vec<_> = words.split(' ').map(|it| self.wide(it, look, m)).collect();
        let fits = |size: f32| {
            let size = f64::from(size);
            // Two letters may stand a little wider beside each other than alone.
            let wide = room.x / size * 0.97;
            let (mut rows, mut at) = (1.0, -space);
            for word in &words {
                at += space + word;
                if at > wide {
                    (rows, at) = (rows + 1.0, *word);
                }
                if at > wide {
                    return false;
                }
            }
            rows <= max_rows && rows * size * f64::from(LINE_HEIGHT) <= room.y
        };
        // Whole ones, so that the letters of a large drawing are not made in a hundred sizes.
        largest(least, most.max(least), fits).floor().max(least)
    }
}

/// How much of the room for its words a large name has.
fn bears(it: &Kind) -> DVec2 {
    match it {
        Kind::Geo(it) => match it.form {
            Form::Ellipse => DVec2::new(0.74, 0.66),
            Form::Diamond => DVec2::new(0.6, 0.5),
            Form::Triangle => DVec2::new(0.5, 0.4),
            _ => DVec2::ONE,
        },
        _ => DVec2::ONE,
    }
}

/// What a box shows from afar.
struct Afar {
    name: String,
    /// So high it is close up, and never lower.
    own: f32,
    room: DVec2,
    most: f32,
}

/// `first`: where the first thing that lies on it begins, from its top.
fn afar(it: &Shape, first: Option<f64>) -> Option<Afar> {
    let label = label(&it.kind).filter(|it| !it.text.trim().is_empty())?;
    let room = geom::text_box(it)?;
    let (own, name) = match halves(&label.text, &label.style) {
        Some((name, _)) => (set(&label.style)[0].size, short(name)),
        None => (label.style.size, short(&label.text)),
    };
    // Words in the middle of a box with something on it have no room that one could know.
    let high = match first {
        Some(_) if label.style.valign != VAlign::Top => 0.0,
        Some(first) => (first - room.y).clamp(0.0, room.h),
        None => room.h,
    };
    let room = DVec2::new(room.w, high) * bears(&it.kind);
    Some(Afar { name, own, room, most: (0.6 * room.y).min(MOST * room.x) as f32 })
}

/// How large the name in a box on a frame is close up, and how large it can be from afar.
pub fn sizes(it: &Shape, look: Look, widths: &mut Widths, m: &mut dyn Measure) -> Option<[f32; 2]> {
    let is = afar(it, None)?;
    Some([is.own, widths.largest(&is, is.most, ROWS, look, m)])
}

/// How large all of these are on one frame.
pub fn alike(its: &[[f32; 2]]) -> Option<f32> {
    let [own, most] = its.iter().copied().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])?;
    Some(most.max((READ * own).floor()))
}

/// From afar: its name alone, as large as those `alike` on its frame or as there is room for it, and an arrow without its words.
/// `first`: where the first thing that lies on it begins, from its top. Nothing: it looks as it does close up.
pub fn far(
    it: &Shape,
    (first, alike): (Option<f64>, Option<f32>),
    look: Look,
    widths: &mut Widths,
    m: &mut dyn Measure,
) -> Option<Shape> {
    let mut is = it.clone();
    if let Kind::Arrow(arrow) = &mut is.kind {
        let said = !arrow.label.is_empty();
        arrow.label.clear();
        return said.then_some(is);
    }
    let has = afar(it, first)?;
    let (most, rows) = alike.map_or((has.most, f64::MAX), |it| (it, ROWS));
    let label = label_mut(&mut is.kind)?;
    label.style.size = widths.largest(&has, most, rows, look, m);
    label.style.bold = true;
    label.text = has.name;
    Some(is)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(
        form: Option<Form>,
        was: Option<&Label>,
        words: Option<&str>,
        about: Option<&str>,
        high: Option<f32>,
    ) -> Written {
        super::written(form, was, words, about, high).unwrap()
    }

    fn is(it: &Written) -> (&str, Option<f32>, bool, Option<Align>) {
        let size = it.edits.iter().find_map(|it| if let StyleEdit::FontSize(it) = it { Some(*it) } else { None });
        let align = it.edits.iter().find_map(|it| if let StyleEdit::Align(it) = it { Some(*it) } else { None });
        (&it.text, size, it.edits.contains(&StyleEdit::Bold(true)), align)
    }

    /// What a box has once a step wrote this into it.
    fn after(was: Option<&Label>, it: &Written) -> Label {
        let mut style = was.map(|it| it.style).unwrap_or_default();
        for edit in &it.edits {
            match edit {
                StyleEdit::Bold(it) => style.bold = *it,
                StyleEdit::FontSize(it) => style.size = *it,
                StyleEdit::Align(it) => style.align = *it,
                StyleEdit::VAlign(it) => style.valign = *it,
                it => panic!("{it:?}"),
            }
        }
        Label::new(it.text.clone(), style)
    }

    #[test]
    fn a_box_has_a_name_and_what_is_about_it() {
        let new = |words, about, high| written(Some(Form::Rect), None, Some(words), about, high);
        assert_eq!(is(&new("Payment", None, None)), ("Payment", Some(22.0), true, Some(Align::Center)));
        let both = new("Payment", Some("Takes the card"), None);
        assert_eq!(is(&both), ("Payment\nTakes the card", Some(18.0), true, Some(Align::Start)));
        assert_eq!(is(&new("Payment\nTakes the card", None, None)), is(&both), "in one text it is the same");
        assert_eq!(is(&new("Pay\nment", Some("Takes it"), Some(28.0))).0, "Pay ment\nTakes it", "a name is one line");
        assert_eq!(is(&new("Payment", None, Some(28.0))).1, Some(34.0));
        let long = "The one who sells it says when it can be fetched, and where";
        assert_eq!(is(&new(long, None, None)), (long, Some(18.0), false, Some(Align::Center)), "a sentence is no name");
        assert_eq!(is(&written(Some(Form::Ellipse), None, Some("Paid"), Some("or not"), None)).3, Some(Align::Center));
        let note = written(Some(Form::Note), None, Some("Ask for the tax"), None, None);
        assert_eq!(is(&note), ("Ask for the tax", None, false, Some(Align::Center)), "a note is as the kit makes it");
    }

    #[test]
    fn a_step_changes_only_what_it_names() {
        let first = after(None, &written(Some(Form::Rect), None, Some("Payment"), Some("Takes the card"), None));
        let then =
            |words, about, high| after(Some(&first), &written(Some(Form::Rect), Some(&first), words, about, high));
        assert_eq!(then(Some("Till"), None, None).text, "Till\nTakes the card");
        assert_eq!(then(None, Some("Cash only"), None).text, "Payment\nCash only");
        assert_eq!(then(Some("Till\nCash only"), None, None).text, "Till\nCash only");
        let bare = then(None, Some(""), None);
        assert_eq!((&*bare.text, bare.style.size, bare.style.bold), ("Payment", 22.0, true));
        assert_eq!((bare.style.align, bare.style.valign), (Align::Center, VAlign::Middle));
        let again = after(Some(&bare), &written(Some(Form::Rect), Some(&bare), None, Some("Takes the card"), None));
        assert_eq!(again, first, "and back again it is as it was");
        assert_eq!(then(None, None, Some(28.0)).style.size, 28.0);
        // What was there before stays as it looks.
        let old = Label::new("Pay".into(), TextStyle::default());
        let next = after(Some(&old), &written(Some(Form::Rect), Some(&old), Some("Pay by card"), None, None));
        assert_eq!(next, Label { text: "Pay by card".into(), ..old.clone() });
        let next = after(Some(&old), &written(Some(Form::Rect), Some(&old), None, Some("By card"), None));
        assert_eq!((&*next.text, next.style.bold, next.style.align), ("Pay\nBy card", true, Align::Start));
    }

    #[test]
    fn a_name_from_afar_is_short() {
        for (words, is) in [
            ("Payment", "Payment"),
            ("Pay\nby card", "Pay by card"),
            ("Checkout: takes the order and keeps what is in stock for it", "Checkout"),
            ("Checkout\ntakes the order and keeps what is in stock for it", "Checkout"),
            ("1. Checkout. It takes the order and keeps what is in stock", "1. Checkout"),
            ("Bikes (also those for a load), to be fetched or to be brought", "Bikes"),
            ("The person who orders gets a letter with all that they need", "The person who orders gets a"),
            ("", ""),
        ] {
            assert_eq!(short(words), is, "{words}");
        }
    }

    #[test]
    fn a_box_begins_larger_with_more_words() {
        let of = |words: &str, about: Option<&str>, high| {
            size(Form::Rect, &written(Some(Form::Rect), None, Some(words), about, high)).to_array()
        };
        assert_eq!(of("Payment", None, None), [180.0, 100.0]);
        assert_eq!(of("Payment", None, Some(12.0)), [180.0, 100.0], "small letters make no small box");
        assert_eq!(of("Payment", None, Some(36.0)), [360.0, 200.0]);
        assert_eq!(of("Payment", Some("Takes the card and tells the one who sells it"), None), [240.0, 100.0]);
        assert_eq!(of("Payment", Some(&"it ".repeat(60)), None), [240.0, 100.0]);
        assert_eq!(of("Payment", Some(&"it ".repeat(80)), None), [320.0, 100.0]);
    }
}
