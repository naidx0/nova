//! Markdown in the kit's type: the block model a parser fills (the chat parses CommonMark with pulldown-cmark,
//! `scenes/src/chat/markdown.rs`) and its renderer. Prose keeps the caller's size, line and colour; strong text is
//! 600, inline code is the mono face on the quiet fill, links are the link colour with a soft underline only under the
//! pointer, open in the system browser and show the pointing hand; a file link is its kind's icon and its file name. Code blocks sit on the quiet fill in the mono face; lists indent by a fixed gutter per level;
//! quotes carry a rule on the left. Every block takes the width it is given and wraps, so nothing overflows.

use std::ops::Range;

use gpui::{
    div, px, AnyElement, App, Div, ElementId, FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, InteractiveText,
    IntoElement, ParentElement, SharedString, StrikethroughStyle, Styled, StyledText, UnderlineStyle,
};

use crate::theme::ActiveTheme;
use crate::units::{sp_4, u};

/// How a run of inline text is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub strike: bool,
    pub code: bool,
    /// Where a click goes: a web or mail address ([`openable`]), or a [`LOCAL_LINK`] the app opens.
    pub link: Option<SharedString>,
    /// A colour of its own (a pilot's @mention).
    pub color: Option<Hsla>,
    /// A file link's icon (as T3 Code's file links): the run shows this icon and the file's name, the
    /// whole path in its tooltip, and a copy gives the path as written.
    pub file: Option<&'static str>,
}

/// Inline text in one style.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Run { text: text.into(), style: Style::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Vec<Run>),
    /// Level 1 to 6.
    Heading(u8, Vec<Run>),
    /// `start` is the first number of an ordered list, `None` for bullets; each item is its own blocks.
    List { start: Option<u64>, items: Vec<Vec<Block>> },
    Code { lang: Option<SharedString>, text: String },
    Quote(Vec<Block>),
    Rule,
    Table { head: Vec<Vec<Run>>, rows: Vec<Vec<Vec<Run>>> },
}

/// A parsed message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc(pub Vec<Block>);

impl Doc {
    /// Every string the renderer draws, in order (tests: no markup survives).
    pub fn text(&self) -> String {
        let mut out = String::new();
        fn runs(out: &mut String, r: &[Run]) {
            for x in r {
                out.push_str(&x.text);
            }
            out.push('\n');
        }
        fn blocks(out: &mut String, b: &[Block]) {
            for b in b {
                match b {
                    Block::Paragraph(r) | Block::Heading(_, r) => runs(out, r),
                    Block::List { items, .. } => items.iter().for_each(|i| blocks(out, i)),
                    Block::Code { text, .. } => {
                        out.push_str(text);
                        out.push('\n');
                    }
                    Block::Quote(b) => blocks(out, b),
                    Block::Rule => {}
                    Block::Table { head, rows } => {
                        head.iter().for_each(|c| runs(out, c));
                        rows.iter().flatten().for_each(|c| runs(out, c));
                    }
                }
            }
        }
        blocks(&mut out, &self.0);
        out
    }

    /// The one paragraph a plain message is, if that is all it is.
    pub fn single_paragraph(&self) -> Option<&[Run]> {
        match self.0.as_slice() {
            [Block::Paragraph(r)] => Some(r),
            _ => None,
        }
    }

    /// Colours every `needle` in prose (not code or links) with `color`: a pilot's "@Name".
    pub fn highlight(&mut self, needle: &str, color: Hsla) {
        fn runs(r: &mut Vec<Run>, needle: &str, color: Hsla) {
            let mut out = Vec::with_capacity(r.len());
            for run in r.drain(..) {
                if run.style.code || run.style.link.is_some() || run.style.color.is_some() || !run.text.contains(needle) {
                    out.push(run);
                    continue;
                }
                let mut rest = run.text.as_str();
                while let Some(i) = rest.find(needle) {
                    if i > 0 {
                        out.push(Run { text: rest[..i].to_string(), style: run.style.clone() });
                    }
                    out.push(Run { text: needle.to_string(), style: Style { color: Some(color), ..run.style.clone() } });
                    rest = &rest[i + needle.len()..];
                }
                if !rest.is_empty() {
                    out.push(Run { text: rest.to_string(), style: run.style.clone() });
                }
            }
            *r = out;
        }
        fn blocks(b: &mut [Block], needle: &str, color: Hsla) {
            for b in b {
                match b {
                    Block::Paragraph(r) | Block::Heading(_, r) => runs(r, needle, color),
                    Block::List { items, .. } => items.iter_mut().for_each(|i| blocks(i, needle, color)),
                    Block::Quote(b) => blocks(b, needle, color),
                    Block::Table { head, rows } => {
                        head.iter_mut().for_each(|c| runs(c, needle, color));
                        rows.iter_mut().flatten().for_each(|c| runs(c, needle, color));
                    }
                    Block::Code { .. } | Block::Rule => {}
                }
            }
        }
        if !needle.is_empty() {
            blocks(&mut self.0, needle, color);
        }
    }

    /// Fades a streaming reply's newest prose ([`crate::motion::present::stream_tail`]): `tail` holds (first character,
    /// opacity) in order, counted on [`Self::text`], and each character from one start to the next takes its run's
    /// colour (or `color`) at that opacity. Links and code keep their look, so a link never reads as plain text.
    pub fn fade_tail(&mut self, tail: &[(usize, f32)], color: Hsla) {
        fn alpha(tail: &[(usize, f32)], i: usize) -> f32 {
            tail.iter().rev().find(|(at, _)| *at <= i).map_or(1.0, |(_, a)| *a)
        }
        fn runs(r: &mut Vec<Run>, at: &mut usize, tail: &[(usize, f32)], color: Hsla) {
            let from = tail[0].0;
            let mut out = Vec::with_capacity(r.len());
            for run in r.drain(..) {
                let n = run.text.chars().count();
                let start = *at;
                *at += n;
                if start + n <= from || run.style.link.is_some() || run.style.code {
                    out.push(run);
                    continue;
                }
                let base = run.style.color.unwrap_or(color);
                let mut piece = String::new();
                let mut piece_a = alpha(tail, start);
                for (i, ch) in run.text.chars().enumerate() {
                    let a = alpha(tail, start + i);
                    if a != piece_a && !piece.is_empty() {
                        out.push(Run { text: std::mem::take(&mut piece), style: faded(&run.style, base, piece_a) });
                    }
                    piece_a = a;
                    piece.push(ch);
                }
                if !piece.is_empty() {
                    out.push(Run { text: piece, style: faded(&run.style, base, piece_a) });
                }
            }
            *r = out;
            *at += 1;
        }
        fn faded(s: &Style, base: Hsla, a: f32) -> Style {
            Style { color: (a < 1.0).then(|| base.opacity(a)).or(s.color), ..s.clone() }
        }
        fn blocks(b: &mut [Block], at: &mut usize, tail: &[(usize, f32)], color: Hsla) {
            for b in b {
                match b {
                    Block::Paragraph(r) | Block::Heading(_, r) => runs(r, at, tail, color),
                    Block::List { items, .. } => items.iter_mut().for_each(|i| blocks(i, at, tail, color)),
                    Block::Code { text, .. } => *at += text.chars().count() + 1,
                    Block::Quote(b) => blocks(b, at, tail, color),
                    Block::Rule => {}
                    Block::Table { head, rows } => {
                        head.iter_mut().for_each(|c| runs(c, at, tail, color));
                        rows.iter_mut().flatten().for_each(|c| runs(c, at, tail, color));
                    }
                }
            }
        }
        if !tail.is_empty() {
            blocks(&mut self.0, &mut 0, tail, color);
        }
    }
}

/// Whether a link may open in the system browser: web and mail addresses, never a file, script or app scheme.
pub fn openable(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|p| lower.starts_with(p))
}

/// A link the app opens itself (a file an answer names, which must be clickable, not plain text): its target follows
/// this prefix and goes to the app's [`LocalOpen`], never to the system.
pub const LOCAL_LINK: &str = "nova-open:";

/// Opens a local link's target.
pub type OpenLocal = std::rc::Rc<dyn Fn(&str, &mut gpui::Window, &mut App)>;

/// Where the app opens a [`LOCAL_LINK`]'s target (set once by the app; with none set, such a link is plain text).
pub struct LocalOpen(pub OpenLocal);
impl gpui::Global for LocalOpen {}

/// Whether a click on `url` does something: a web address, or an app link the app has an opener for.
fn clickable(url: &str, cx: &App) -> bool {
    openable(url) || (url.starts_with(LOCAL_LINK) && cx.has_global::<LocalOpen>())
}

/// The prose look a document takes from its host: size and line height in CSS px, and the text colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub size: f32,
    pub line: f32,
    pub color: Hsla,
}

/// Inline code's fill: a faint wash of ink, one quiet step off whatever it sits on, the page and a bubble alike (on the
/// fill grey a Pilot's bubble shares, code drew as loose mono words with gaps, hard to read). The solid pill grey drew
/// a hard block the line's full height; a wash keeps the step and loses the block.
pub fn code_fill(t: &crate::theme::Theme) -> Hsla {
    t.text1.opacity(CODE_WASH)
}

/// Inline code this many characters long or shorter never breaks inside (`docs/PEER-CHATS-PLAN.md` once
/// split over two lines, its fill broken with it): when a line would end inside it, the line ends before it and the code
/// starts the next one whole. Longer code still wraps to the column.
pub const CODE_KEEP: usize = 48;
/// The narrow no-break space that pads code and makes a file link's room (it never parts from what it pads), and the
/// thin space code's end was padded with before; a copy drops both.
const PAD_IN: char = '\u{202F}';
const PAD_OUT: char = '\u{2009}';

/// Where each inline text's short code spans were split by its last layout, and the width that layout had: the next
/// draw ends a line before each of them. A new width starts over.
#[derive(Default)]
struct Kept {
    width: f32,
    before: std::collections::BTreeSet<usize>,
    /// Each short span's first and last character's line, as last laid out (tests read it, [`code_lines`]).
    lines: Vec<(f32, f32)>,
}

/// Remembered layouts kept beyond those on screen, so scrolling a long chat never grows `KEPT` without bound; what is
/// drawn now is never forgotten ([`crate::frame_cache`]).
const KEPT_CAP: usize = 512;

impl crate::frame_cache::Held for Kept {
    fn cost(&self) -> usize {
        1
    }
    fn release(self, _: &mut gpui::Window, _: &mut App) {}
}

thread_local! {
    static KEPT: std::cell::RefCell<crate::frame_cache::FrameCache<SharedString, Kept>> = std::cell::RefCell::new(crate::frame_cache::FrameCache::new(KEPT_CAP));
}

/// What one inline text last painted, in window pixels: each code chip and each file link's icon (debug builds only;
/// tests read it, [`drawn`]).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub chips: Vec<DrawnChip>,
    pub icons: Vec<DrawnIcon>,
}

#[derive(Clone, Copy, Debug)]
pub struct DrawnChip {
    pub bounds: gpui::Bounds<gpui::Pixels>,
    pub radius: gpui::Pixels,
    /// The row the chip sits on: its top and height.
    pub row: (gpui::Pixels, gpui::Pixels),
    /// Where the code's glyphs start and end on that row, and the code's size.
    pub text: (gpui::Pixels, gpui::Pixels),
    pub size: gpui::Pixels,
}

#[derive(Clone, Copy, Debug)]
pub struct DrawnIcon {
    pub bounds: gpui::Bounds<gpui::Pixels>,
    /// Where the file's name starts, and the middle of its capitals.
    pub name_x: gpui::Pixels,
    pub cap_mid: gpui::Pixels,
}

thread_local! {
    static DRAWN: std::cell::RefCell<std::collections::HashMap<SharedString, Drawn>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// What inline text `key` last painted.
pub fn drawn(key: &str) -> Drawn {
    DRAWN.with(|d| d.borrow().get(key).cloned().unwrap_or_default())
}

/// Everything inline text painted since the thread started, by key.
pub fn drawn_all() -> Vec<(SharedString, Drawn)> {
    DRAWN.with(|d| d.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

/// Debug builds only: release builds paint without keeping a record.
fn record(key: &SharedString, f: impl FnOnce(&mut Drawn)) {
    #[cfg(debug_assertions)]
    DRAWN.with(|d| f(d.borrow_mut().entry(key.clone()).or_default()));
    #[cfg(not(debug_assertions))]
    let _ = (key, f);
}

/// The lines (top of the first character's, top of the last's) each short code span of inline text `key` sat on when
/// it was last laid out.
pub fn code_lines(key: &str) -> Vec<(f32, f32)> {
    KEPT.with(|k| k.borrow().get(key).map(|x| x.lines.clone()).unwrap_or_default())
}

/// Laid-out words as the person copies them: no code padding, and no line break the layout put before a code span.
pub fn plain(text: &str) -> String {
    text.replace(&format!("\n{PAD_IN}"), "").chars().filter(|c| !matches!(*c, PAD_IN | PAD_OUT)).collect()
}

/// Inline code's chip corner (round, not square, as the Apple design kit): 6, the
/// step of Apple's corner scale for a small control about 20 high, drawn as a continuous corner as every kit quad is.
/// Fenced code blocks take the same 6.
pub const CODE_RADIUS: f32 = 6.0;
/// The chip's padding as a share of the code's size, the same on every side of the code's em box.
pub const CODE_PAD: f32 = 0.25;

/// A file's glyph and the gap to its name: one spec for a file link in text and the attachment tile and chip (the
/// gap between a file's icon and its name must be visible).
pub const FILE_GLYPH: f32 = 16.0;
pub const FILE_GLYPH_GAP: f32 = 10.0;
/// A file link's glyph to its name in running text: a word space (the space scale's first step), as the word before
/// it sits from it. The tile's chip gap left the name floating off its icon in a line of words.
pub const FILE_LINK_GAP: f32 = 4.0;

/// How much ink inline code's wash holds.
pub const CODE_WASH: f32 = 0.06;

/// Inline code's size inside text at `size`: BRAND's mono 13 in a message's 15, in the same ratio at other sizes,
/// and after the person's code size.
pub fn inline_code_size(size: f32) -> f32 {
    size * crate::typeface::code_size() / crate::typeface::scaled(crate::typeface::Role::MESSAGE.size)
}

/// Room of `width` made of narrow no-break spaces in the UI face (they never part from what they pad): how many, and
/// the size that makes them exactly that wide together, never above `max` so the line keeps its height.
fn slot(width: f32, max: f32, cx: &App) -> (usize, f32) {
    let ts = cx.text_system();
    let id = ts.resolve_font(&gpui::font(crate::typeface::UI));
    let per = ts.advance(id, px(100.), PAD_IN).map_or(0.18, |s| f32::from(s.width) / 100.);
    let n = (width / (per * max)).ceil().max(1.);
    (n as usize, width / (n * per))
}

/// The rows a span of laid-out text covers, from the positions of its character boundaries `at`: each row's top and
/// the span's left and right on it.
fn rows(layout: &gpui::TextLayout, at: &[usize]) -> Vec<(gpui::Pixels, gpui::Pixels, gpui::Pixels)> {
    let mut out: Vec<(gpui::Pixels, gpui::Pixels, gpui::Pixels)> = Vec::new();
    for p in at.iter().filter_map(|&i| layout.position_for_index(i)) {
        match out.last_mut() {
            Some(r) if r.0 == p.y => r.2 = p.x,
            _ => out.push((p.y, p.x, p.x)),
        }
    }
    out
}

/// The link the pointer is over: the run's key and the link's place among the run's links.
#[derive(Default)]
struct LinkHover(Option<(SharedString, usize)>);
impl gpui::Global for LinkHover {}

/// Whether the pointer is over link `i` of the run `key`.
pub fn link_hovered(key: &str, i: usize, cx: &App) -> bool {
    cx.try_global::<LinkHover>().and_then(|h| h.0.as_ref()).is_some_and(|(k, at)| k == key && *at == i)
}

/// What a file link shows: its name without its folders.
pub fn file_label(path: &str) -> &str {
    let p = path.trim().trim_end_matches(['/', '\\']);
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

/// A path in prose (the T3 and Reason references): "/api/signup", "~/notes", "src/main.rs" or
/// "docs/a/b". A web address, a fraction or a word pair ("and/or", "TCP/IP") is not one.
fn is_path(s: &str) -> bool {
    if s.len() < 2 || s.contains("://") || !s.contains('/') || !s.chars().all(|c| c.is_ascii_alphanumeric() || "._-~/@".contains(c)) {
        return false;
    }
    let rooted = ["/", "~/", "./", "../"].iter().any(|p| s.starts_with(p)) && s.trim_start_matches(['.', '~', '/']).chars().any(|c| c.is_ascii_alphabetic());
    let ext = s.rsplit('/').next().and_then(|last| last.rsplit_once('.')).is_some_and(|(stem, e)| !stem.is_empty() && (1..=8).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()) && e.chars().any(|c| c.is_ascii_alphabetic()));
    let slashes = s.matches('/').count();
    s.chars().any(|c| c.is_ascii_alphabetic()) && (rooted || slashes >= 2 || (slashes == 1 && ext))
}

/// The byte ranges of the paths in `text`: each word less the punctuation around it.
fn path_spans(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += word.len();
        let w = word.trim_end();
        let core = w.trim_start_matches(['(', '[', '"', '\'', '\u{201c}', '\u{2018}']);
        let lead = w.len() - core.len();
        let core = core.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '\u{201d}', '\u{2019}']);
        if is_path(core) {
            out.push(start + lead..start + lead + core.len());
        }
    }
    out
}

/// Prose with each path in it set as inline code ("It posts to /api/" ended a line and "signup" began the next), so it reads as a path and keeps to one line as short code does ([`CODE_KEEP`]). Runs of prose side by
/// side are read as one text, so a path a streaming fade cut in two is still one span; code, links and file links are
/// left as they are.
pub fn code_paths(runs: &[Run]) -> std::borrow::Cow<'_, [Run]> {
    let prose = |r: &Run| !r.style.code && r.style.link.is_none() && r.style.file.is_none();
    if !runs.iter().any(|r| prose(r) && r.text.contains('/')) {
        return std::borrow::Cow::Borrowed(runs);
    }
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut i = 0;
    while i < runs.len() {
        if !prose(&runs[i]) {
            out.push(runs[i].clone());
            i += 1;
            continue;
        }
        let j = (i..runs.len()).find(|&k| !prose(&runs[k])).unwrap_or(runs.len());
        let group = &runs[i..j];
        let text: String = group.iter().map(|r| r.text.as_str()).collect();
        // Each run's start in `text`.
        let starts: Vec<usize> = group.iter().scan(0, |a, r| {
            let s = *a;
            *a += r.text.len();
            Some(s)
        }).collect();
        let owner = |at: usize| starts.iter().rposition(|&s| s <= at).unwrap_or(0);
        let plain = |from: usize, to: usize, out: &mut Vec<Run>| {
            for (k, r) in group.iter().enumerate() {
                let (a, b) = (starts[k].max(from), (starts[k] + r.text.len()).min(to));
                if a < b {
                    out.push(Run { text: text[a..b].to_string(), style: r.style.clone() });
                }
            }
        };
        let mut cursor = 0;
        for span in path_spans(&text) {
            plain(cursor, span.start, &mut out);
            let style = &group[owner(span.start)].style;
            out.push(Run { text: text[span.clone()].to_string(), style: Style { code: true, color: style.color, ..Style::default() } });
            cursor = span.end;
        }
        plain(cursor, text.len(), &mut out);
        i = j;
    }
    std::borrow::Cow::Owned(out)
}

/// Inline runs as one text element at `size`: highlights over the inherited style, the mono face for code at
/// [`inline_code_size`] on the same baseline, and the link ranges clickable (pointing hand, opens the address). Links
/// take the link colour and no underline until the pointer is over one (a standing underline looks too squared off;
/// T3 Code's look); a file link shows its icon and name, its path in a tooltip.
/// Inline code sits on a chip with a continuous corner, centred on its line and padded evenly (square
/// chips around commands read as unclean).
pub fn inline(id: ElementId, runs: &[Run], size: f32, cx: &App) -> AnyElement {
    let runs = code_paths(runs);
    let runs = &*runs;
    let code_px = inline_code_size(size);
    let code_size = u(code_px);
    let pad = code_px * CODE_PAD;
    let t = cx.theme();
    let key: SharedString = format!("{id}").into();
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut mono: Vec<(Range<usize>, SharedString)> = Vec::new();
    let mut links: Vec<(Range<usize>, SharedString)> = Vec::new();
    // Per link: the path a file link names (its tooltip); the icons to draw before their names; the copy of a shown name.
    let mut paths: Vec<Option<SharedString>> = Vec::new();
    let mut icons: Vec<(usize, &'static str)> = Vec::new();
    let mut swaps: Vec<(Range<usize>, SharedString)> = Vec::new();
    // Each code span's character boundaries, for its chip.
    let mut chips: Vec<Vec<usize>> = Vec::new();
    let before = KEPT.with(|k| k.borrow().get(&key).map(|x| x.before.clone()).unwrap_or_default());
    // Each short code span: its place among them and the bytes of its first and last characters.
    let mut short: Vec<(usize, usize, usize)> = Vec::new();
    let ui: SharedString = crate::typeface::UI.into();
    // A run of glue `n` wide at size `s`, in the style `h`.
    let glue = |text: &mut String, highlights: &mut Vec<(Range<usize>, HighlightStyle)>, mono: &mut Vec<(Range<usize>, SharedString)>, (n, s): (usize, f32), h: HighlightStyle| {
        let at = text.len();
        text.extend(std::iter::repeat_n(PAD_IN, n));
        highlights.push((at..text.len(), HighlightStyle { font_size: Some(u(s)), ..h }));
        mono.push((at..text.len(), ui.clone()));
    };
    for r in runs {
        if r.text.is_empty() {
            continue;
        }
        let s = &r.style;
        let link = s.link.clone().filter(|l| clickable(l, cx));
        let file = s.file.filter(|_| link.is_some());
        let code = s.code && file.is_none();
        let keep = code && r.text.chars().count() <= CODE_KEEP;
        // The last layout ended a line inside it: end the line before it instead.
        if keep && before.contains(&short.len()) && !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        let start = text.len();
        let hovered = link.is_some() && link_hovered(&key, links.len(), cx);
        let h = HighlightStyle {
            color: s.color.or(if link.is_some() { Some(t.primary) } else if code { Some(t.text1) } else { None }),
            font_weight: s.strong.then_some(FontWeight::SEMIBOLD),
            font_style: s.emphasis.then_some(FontStyle::Italic),
            background_color: None,
            underline: hovered.then(|| UnderlineStyle { thickness: u(1.), color: Some(t.primary.opacity(0.5)), wavy: false }),
            strikethrough: s.strike.then_some(StrikethroughStyle { thickness: u(1.), color: None }),
            fade_out: None,
            font_size: None,
        };
        if let Some(glyph) = file {
            // Room for the icon and the link's gap; the icon is drawn over it.
            glue(&mut text, &mut highlights, &mut mono, slot(FILE_GLYPH + FILE_LINK_GAP, size, cx), h);
            icons.push((text.len(), glyph));
            let at = text.len();
            text.push_str(file_label(&r.text));
            highlights.push((at..text.len(), h));
        } else if code {
            // The chip's padding is glue, so the chip never parts from its code and never covers its neighbours.
            let room = slot(pad, size, cx);
            glue(&mut text, &mut highlights, &mut mono, room, HighlightStyle::default());
            let a = text.len();
            text.push_str(&r.text);
            highlights.push((a..text.len(), HighlightStyle { font_size: Some(code_size), ..h }));
            mono.push((a..text.len(), crate::typeface::code_family()));
            chips.push(r.text.char_indices().map(|(i, _)| a + i).chain(std::iter::once(text.len())).collect());
            if keep {
                short.push((short.len(), a, a + r.text.char_indices().last().map_or(0, |(i, _)| i)));
            }
            glue(&mut text, &mut highlights, &mut mono, room, HighlightStyle::default());
        } else {
            text.push_str(&r.text);
            if h != HighlightStyle::default() {
                highlights.push((start..text.len(), h));
            }
        }
        let range = start..text.len();
        if file.is_some() {
            swaps.push((range.clone(), r.text.clone().into()));
        }
        if let Some(l) = link {
            links.push((range, l));
            paths.push(file.map(|_| SharedString::from(r.text.clone())));
        }
    }
    let highlights: Vec<_> = highlights.into_iter().filter(|(_, h)| *h != HighlightStyle::default()).collect();
    let mut styled = StyledText::new(text).with_highlights(highlights);
    if !mono.is_empty() {
        styled = styled.with_font_family_overrides(mono);
    }
    // Every run of words can be selected and copied (crate::selectable), keyed by its element id.
    let layout = styled.layout().clone();
    let keeper = (!short.is_empty()).then(|| keep_code_whole(key.clone(), layout.clone(), short));
    // The chips paint under the words, so they come first.
    let chip_layer = (!chips.is_empty()).then(|| {
        let (layout, wash, rkey) = (layout.clone(), code_fill(t), key.clone());
        let (pad, high, radius) = (u(pad), u(code_px + 2. * pad), u(CODE_RADIUS));
        gpui::canvas(|_, _, _| (), move |_, _, window, _| {
            let line = layout.line_height();
            record(&rkey, |d| d.chips.clear());
            for at in &chips {
                for (top, x0, x1) in rows(&layout, at) {
                    let b = gpui::Bounds::new(gpui::point(x0 - pad, top + (line - high) / 2.), gpui::size(x1 - x0 + pad * 2., high));
                    window.paint_quad(gpui::fill(b, wash).corner_radii(radius));
                    record(&rkey, |d| d.chips.push(DrawnChip { bounds: b, radius, row: (top, line), text: (x0, x1), size: code_size }));
                }
            }
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    });
    let under = |words: AnyElement| match chip_layer {
        Some(chips) => div().relative().child(chips).child(words).into_any_element(),
        None => words,
    };
    if links.is_empty() {
        return crate::selectable::selectable_over(key, layout, under(styled.into_any_element())).children(keeper).into_any_element();
    }
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    let link_at = {
        let ranges = ranges.clone();
        move |ix: usize| ranges.iter().position(|r| r.contains(&ix))
    };
    let hover_key = key.clone();
    let hover_at = link_at.clone();
    let linked = InteractiveText::new(id, styled)
        .on_click(ranges, move |i, window, cx| {
            let Some(url) = urls.get(i) else { return };
            match url.strip_prefix(LOCAL_LINK) {
                Some(target) => {
                    if let Some(open) = cx.try_global::<LocalOpen>().map(|o| o.0.clone()) {
                        open(target, window, cx);
                    }
                }
                None => cx.open_url(url),
            }
        })
        .on_hover(move |ix, _, window, cx| {
            let now = ix.and_then(&hover_at).map(|i| (hover_key.clone(), i));
            let was = cx.default_global::<LinkHover>();
            let mine = |h: &Option<(SharedString, usize)>| h.as_ref().is_some_and(|(k, _)| *k == hover_key);
            if was.0 != now && (now.is_some() || mine(&was.0)) {
                was.0 = now;
                window.refresh();
            }
        })
        .tooltip(move |ix, window, cx| {
            let path = link_at(ix).and_then(|i| paths.get(i).cloned().flatten())?;
            Some(crate::overlays::tooltip::Tooltip::text(path)(window, cx))
        });
    let mark = (!icons.is_empty()).then(|| {
        let (layout, ink, rkey) = (layout.clone(), t.primary, key.clone());
        let (side, gap) = (u(FILE_GLYPH), u(FILE_LINK_GAP));
        gpui::canvas(|_, _, _| (), move |_, _, window, cx| {
            // The icon ends the link's gap before the name, its middle on the middle of the name's capitals.
            let font = window.text_system().resolve_font(&window.text_style().font());
            let cap = window.text_system().cap_height(font, u(size));
            record(&rkey, |d| d.icons.clear());
            for (name, glyph) in &icons {
                let (Some(n), Some(path)) = (layout.position_for_index(*name), crate::icons::path_at(glyph, FILE_GLYPH)) else { continue };
                let (asc, desc) = layout.line_layout_for_index(*name).map(|l| (l.unwrapped_layout.ascent, l.unwrapped_layout.descent)).unwrap_or_default();
                let mid = n.y + (layout.line_height() - asc - desc) / 2. + asc - cap / 2.;
                let b = gpui::Bounds::new(gpui::point(n.x - gap - side, mid - side / 2.), gpui::size(side, side));
                record(&rkey, |d| d.icons.push(DrawnIcon { bounds: b, name_x: n.x, cap_mid: mid }));
                let _ = window.paint_svg(b, path.into(), None, gpui::TransformationMatrix::unit(), ink, cx);
            }
        })
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    });
    crate::selectable::selectable_over_as(key, layout, under(linked.into_any_element()), swaps.into()).children(mark).children(keeper).into_any_element()
}

/// After the text is laid out: a short code span whose first and last characters landed on different lines is
/// remembered, and the window draws again with the line ended before it. A new width forgets what an old one kept.
fn keep_code_whole(key: SharedString, layout: gpui::TextLayout, short: Vec<(usize, usize, usize)>) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let width = f32::from(bounds.size.width);
            let lines: Vec<(f32, f32)> = short
                .iter()
                .map(|&(_, a, b)| {
                    let y = |i: usize| layout.position_for_index(i).map_or(0., |p| f32::from(p.y));
                    (y(a), y(b))
                })
                .collect();
            let again = KEPT.with(|k| {
                let mut k = k.borrow_mut();
                let kept = k.entry(key.clone(), Kept::default);
                let mut again = false;
                if (kept.width - width).abs() > 0.5 {
                    again = !kept.before.is_empty();
                    kept.before.clear();
                    kept.width = width;
                }
                for (&(n, _, _), &(top, bottom)) in short.iter().zip(&lines) {
                    if bottom > top && kept.before.insert(n) {
                        again = true;
                    }
                }
                kept.lines = lines;
                again
            });
            crate::frame_cache::after_frame(&KEPT, window);
            if again {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A paragraph in `look`: the same box a plain message body is (size, line height, colour, then the text).
pub fn paragraph(id: ElementId, runs: &[Run], look: Look, cx: &App) -> Div {
    let has_link = runs.iter().any(|r| r.style.link.as_deref().is_some_and(|l| clickable(l, cx)));
    div()
        .text_size(u(look.size))
        .line_height(u(look.line))
        .text_color(look.color)
        .when_link(has_link)
        .child(inline(id, runs, look.size, cx))
}

trait WhenLink {
    fn when_link(self, on: bool) -> Self;
}

impl WhenLink for Div {
    fn when_link(self, on: bool) -> Self {
        if on {
            self.debug_selector(|| "md-link".into())
        } else {
            self
        }
    }
}

/// Space above a block that follows another. Paragraphs stand 14 apart, the reference reply's rhythm (was 10).
fn gap(prev: &Block, next: &Block) -> f32 {
    match (prev, next) {
        (_, Block::Heading(..)) => 16.0,
        (Block::Heading(..), _) => 6.0,
        _ => 14.0,
    }
}

const GUTTER: f32 = 24.0;
/// A code block's line height over its size (20 at the 13 default).
const CODE_LINE: f32 = 20.0 / 13.0;

fn heading_look(level: u8, look: Look) -> (f32, f32) {
    match level {
        1 => (look.size + 3.0, look.line + 3.0),
        2 => (look.size + 1.0, look.line + 1.0),
        _ => (look.size, look.line),
    }
}

fn blocks(id: &str, list: &[Block], look: Look, depth: usize, cx: &App) -> Div {
    let mut col = div().w_full().min_w(px(0.)).flex().flex_col();
    for (i, b) in list.iter().enumerate() {
        let el = block(&format!("{id}.{i}"), b, look, depth, cx);
        // Inside a list item (a nested list under its line) the blocks sit as close as the items do.
        let top = match i {
            0 => 0.0,
            _ if depth > 0 => 4.0,
            _ => gap(&list[i - 1], b),
        };
        col = col.child(if top > 0.0 { div().mt(u(top)).child(el).into_any_element() } else { el });
    }
    col
}

fn block(id: &str, b: &Block, look: Look, depth: usize, cx: &App) -> AnyElement {
    let t = cx.theme();
    let eid = |s: &str| ElementId::Name(format!("{id}{s}").into());
    match b {
        Block::Paragraph(runs) => paragraph(eid(""), runs, look, cx).into_any_element(),
        Block::Heading(level, runs) => {
            let (size, line) = heading_look(*level, look);
            let strong: Vec<Run> = runs.iter().map(|r| Run { text: r.text.clone(), style: Style { strong: true, ..r.style.clone() } }).collect();
            paragraph(eid(""), &strong, Look { size, line, color: t.text1 }, cx)
                .font_weight(FontWeight::SEMIBOLD)
                .debug_selector(|| "md-heading".into())
                .into_any_element()
        }
        Block::List { start, items } => {
            let mut col = div().w_full().min_w(px(0.)).flex().flex_col().gap(u(4.)).debug_selector(|| "md-list".into());
            for (i, item) in items.iter().enumerate() {
                let marker: AnyElement = match start {
                    Some(n) => div()
                        .text_size(u(look.size))
                        .line_height(u(look.line))
                        .text_color(t.text2)
                        .child(format!("{}.", n + i as u64))
                        .into_any_element(),
                    // Filled at the first level, a ring below it.
                    None if depth == 0 => div().size(u(5.)).rounded_full().bg(look.color).into_any_element(),
                    None => div().size(u(5.)).rounded_full().border(u(1.)).border_color(look.color).into_any_element(),
                };
                let gutter = div().flex_none().w(u(GUTTER)).h(u(look.line)).flex().items_center();
                let gutter = if start.is_some() { gutter.justify_end().pr(u(sp_4)) } else { gutter.pl(u(8.)) };
                col = col.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .child(gutter.child(marker))
                        .child(div().flex_1().min_w(px(0.)).child(blocks(&format!("{id}.{i}"), item, look, depth + 1, cx))),
                );
            }
            col.into_any_element()
        }
        Block::Code { text, .. } => div()
            .w_full()
            .min_w(px(0.))
            .rounded(u(CODE_RADIUS))
            .bg(t.fill)
            .px(u(12.))
            .py(u(10.))
            .text_size(u(crate::typeface::code_size()))
            .line_height(u((crate::typeface::code_size() * CODE_LINE).round()))
            .font_family(crate::typeface::code_family())
            .text_color(t.text1)
            .debug_selector(|| "md-code".into())
            .child(text.trim_end_matches('\n').replace('\t', "    "))
            .into_any_element(),
        Block::Quote(inner) => div()
            .w_full()
            .min_w(px(0.))
            .border_l(u(2.))
            .border_color(t.border_card)
            .pl(u(12.))
            .debug_selector(|| "md-quote".into())
            .child(blocks(&format!("{id}q"), inner, Look { color: t.text2, ..look }, depth, cx))
            .into_any_element(),
        Block::Rule => div().w_full().my(u(4.)).h(u(1.)).bg(t.hairline).into_any_element(),
        Block::Table { head, rows } => {
            let small = Look { size: look.size - 1.0, line: look.line - 3.0, color: look.color };
            let cell = |id: String, runs: &[Run], strong: bool| {
                let runs: Vec<Run> = runs.iter().map(|r| Run { text: r.text.clone(), style: Style { strong: strong || r.style.strong, ..r.style.clone() } }).collect();
                div().flex_1().min_w(px(0.)).px(u(10.)).py(u(6.)).child(paragraph(ElementId::Name(id.into()), &runs, small, cx))
            };
            let mut table = div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .rounded(u(6.))
                .border(crate::units::hair(0.5))
                .border_color(t.border_card)
                .overflow_hidden()
                .debug_selector(|| "md-table".into());
            if !head.is_empty() {
                let mut row = div().w_full().flex().bg(t.fill);
                for (c, runs) in head.iter().enumerate() {
                    row = row.child(cell(format!("{id}h{c}"), runs, true));
                }
                table = table.child(row);
            }
            for (r, cells) in rows.iter().enumerate() {
                let mut row = div().w_full().flex().border_t(crate::units::hair(0.5)).border_color(t.border_card);
                for (c, runs) in cells.iter().enumerate() {
                    row = row.child(cell(format!("{id}r{r}c{c}"), runs, false));
                }
                table = table.child(row);
            }
            table.into_any_element()
        }
    }
}

/// A document in `look`. A single paragraph is exactly the plain message box (same element tree as before
/// Markdown), so plain text renders as it always did.
pub fn view(id: &str, doc: &Doc, look: Look, cx: &App) -> Div {
    if let Some(runs) = doc.single_paragraph() {
        return paragraph(ElementId::Name(format!("{id}.0").into()), runs, look, cx);
    }
    blocks(id, &doc.0, look, 0, cx)
}

/// One message as a preview's plain words, never raw Markdown: its first line with words on it,
/// with no heading, quote or list lead, no emphasis, strike or code marks, and a link as its words. The one place a
/// sidebar row, an inbox card or a notification turns Markdown into a line; `None` when nothing has words.
pub fn preview(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| l.chars().any(char::is_alphanumeric))?;
    let line = line.trim_start_matches(['#', '>', ' ']);
    let line = ["- [ ] ", "- [x] ", "- ", "* ", "+ "].iter().find_map(|p| line.strip_prefix(p)).unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        // A link or an image, [words](where): its words.
        let at = rest.trim_start_matches('!');
        if let Some(inner) = at.strip_prefix('[') {
            if let Some((words, after)) = inner.split_once("](") {
                if let Some((_, tail)) = after.split_once(')').filter(|_| !words.contains('[')) {
                    out.push_str(words);
                    rest = tail;
                    continue;
                }
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    let out = out.replace("**", "").replace("__", "").replace("~~", "").replace('`', "");
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preview is plain words: no Markdown marks show in a row's line.
    #[test]
    fn a_preview_is_the_first_line_in_plain_words() {
        assert_eq!(preview("**Thread audit:** The workspace reports **0 threads**").as_deref(), Some("Thread audit: The workspace reports 0 threads"));
        assert_eq!(preview("\n---\n## Plan\nmore").as_deref(), Some("Plan"), "a rule is passed over, a heading loses its marks");
        assert_eq!(preview("- read `main.rs` and [the doc](https://x.y/z) ~~now~~").as_deref(), Some("read main.rs and the doc now"));
        assert_eq!(preview("> __quoted__ ![shot](a.png)").as_deref(), Some("quoted shot"));
        assert_eq!(preview("snake_case stays and 2 * 3 too").as_deref(), Some("snake_case stays and 2 * 3 too"));
        assert_eq!(preview("  \n---\n"), None);
    }

    /// Inline code's fill is a faint wash of
    /// ink, one quiet step off whatever it sits on (the page or a bubble), never the solid pill-grey block.
    /// A short path in code keeps to one line wherever the line ends: where a line would end inside
    /// it, the line ends before it and the code starts the next line whole. A copy gives back the words as written.
    /// Contract change (orchestrator, U+2060 has no glyph in our faces): no joiner characters inside the code.
    #[gpui::test]
    fn short_inline_code_starts_a_line_whole_instead_of_breaking_inside(cx: &mut gpui::TestAppContext) {
        struct Host;
        impl gpui::Render for Host {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let code = Style { code: true, ..Default::default() };
                let runs = [
                    Run { text: "Before you start, read the plan written in ".into(), style: Style::default() },
                    Run { text: "docs/PEER-CHATS-PLAN.md".into(), style: code.clone() },
                    Run { text: " and the list.".into(), style: Style::default() },
                ];
                gpui::div().w(gpui::px(420.)).child(paragraph("wrap-probe".into(), &runs, Look { size: 15., line: 22., color: cx.theme().text1 }, cx))
            }
        }
        cx.update(crate::theme::init);
        let (_, vcx) = cx.add_window_view(|_, _| Host);
        for _ in 0..3 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            vcx.run_until_parked();
        }
        let lines = code_lines("wrap-probe");
        assert_eq!(lines.len(), 1, "control: the one code span was laid out: {lines:?}");
        let (top, bottom) = lines[0];
        assert_eq!(top, bottom, "the path keeps to one line: {lines:?}");
        assert!(top > 0.5, "control: at this width it starts the second line, not the first: {lines:?}");
        assert_eq!(plain(&format!("in \n{PAD_IN}docs/PEER-CHATS-PLAN.md{PAD_OUT} and")), "in docs/PEER-CHATS-PLAN.md and", "copied as written");
    }

    /// A path in prose becomes one code run; a web address, a fraction and a word pair stay prose, and
    /// code and links are left alone. A path a streaming fade cut in two is one run.
    #[test]
    fn paths_in_prose_are_code_and_nothing_else_is() {
        let code = |t: &str| Run { text: t.into(), style: Style { code: true, ..Default::default() } };
        let got = code_paths(&[Run::plain("It posts to /api/signup, reads src/main.rs and (~/notes). Not and/or, 1/2, TCP/IP or https://x.io/a/b.")]).into_owned();
        assert_eq!(
            got,
            vec![Run::plain("It posts to "), code("/api/signup"), Run::plain(", reads "), code("src/main.rs"), Run::plain(" and ("), code("~/notes"), Run::plain("). Not and/or, 1/2, TCP/IP or https://x.io/a/b.")]
        );
        let link = Run { text: "docs/a/b".into(), style: Style { link: Some("https://x.io".into()), ..Default::default() } };
        assert!(matches!(code_paths(&[link.clone(), code("a/b/c")]), std::borrow::Cow::Borrowed(_)), "control: a link and code are left alone");
        let faded = Style { color: Some(gpui::red()), ..Default::default() };
        let got = code_paths(&[Run::plain("See /api/sig"), Run { text: "nup now".into(), style: faded.clone() }]).into_owned();
        assert_eq!(got, vec![Run::plain("See "), code("/api/signup"), Run { text: " now".into(), style: faded }], "one span across the fade's cut");
        assert!(matches!(code_paths(&[Run::plain("No path here.")]), std::borrow::Cow::Borrowed(_)));
    }

    /// 201 and 201n: "It posts to /api/" ended a line and "signup" started the next. A path in an answer
    /// is inline code and keeps to one line wherever the line ends: at every width the path is one code span on one
    /// line, and at some width it moved whole to the next line.
    #[gpui::test]
    fn a_path_in_prose_is_code_and_never_breaks_at_a_line_end(cx: &mut gpui::TestAppContext) {
        struct Host(f32);
        impl gpui::Render for Host {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let runs = [Run::plain("The form is built and its tests pass. It posts to /api/signup and shows the consent line under the button.")];
                let key = format!("path-probe-{}", self.0);
                gpui::div().w(gpui::px(self.0)).child(paragraph(key.into(), &runs, Look { size: 15., line: 22., color: cx.theme().text1 }, cx))
            }
        }
        cx.update(crate::theme::init);
        let (host, vcx) = cx.add_window_view(|_, _| Host(200.));
        let mut moved = false;
        for w in (200..=420).step_by(10) {
            host.update(vcx, |h, cx| {
                h.0 = w as f32;
                cx.notify();
            });
            for _ in 0..3 {
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx)
                });
                vcx.run_until_parked();
            }
            let lines = code_lines(&format!("path-probe-{}", w as f32));
            assert_eq!(lines.len(), 1, "at {w}: the path is one code span: {lines:?}");
            assert_eq!(lines[0].0, lines[0].1, "at {w}: the path keeps to one line: {lines:?}");
            moved |= lines[0].0 > 0.5;
        }
        assert!(moved, "control: at some width the path starts a later line");
    }

    /// The reference reply: its paragraphs stand about 14 apart at a 22 line, so a
    /// structured reply reads in clear paragraphs; a heading keeps its own room above and its tight step below.
    #[test]
    fn paragraphs_stand_the_reference_replys_gap_apart() {
        let p = || Block::Paragraph(vec![Run::plain("A line.")]);
        let h = || Block::Heading(2, vec![Run::plain("A head")]);
        assert_eq!(gap(&p(), &p()), 14.0, "paragraph to paragraph");
        assert_eq!(gap(&p(), &h()), 16.0, "room above a heading");
        assert_eq!(gap(&h(), &p()), 6.0, "a heading's tight step to its text");
    }

    #[test]
    fn inline_codes_fill_is_a_faint_wash_not_a_block() {
        for t in [crate::theme::Theme::light(), crate::theme::Theme::dark()] {
            let f = code_fill(&t);
            assert!(f.a > 0.0 && f.a <= 0.08, "a faint wash: {f:?}");
            assert_ne!(f, t.pill, "not the solid pill grey");
        }
    }

    #[test]
    fn only_web_and_mail_links_open() {
        assert!(openable("https://example.com/a") && openable("HTTP://x.io") && openable("mailto:a@b.co"));
        assert!(!openable("file:///C:/Windows") && !openable("javascript:alert(1)") && !openable("docs/plan.md") && !openable("ms-settings:"));
    }

    #[test]
    fn mentions_split_prose_runs_and_leave_code_alone() {
        let red = gpui::red();
        let mut d = Doc(vec![Block::Paragraph(vec![
            Run::plain("ask @Shipper and @Shipper"),
            Run { text: "@Shipper".into(), style: Style { code: true, ..Style::default() } },
        ])]);
        d.highlight("@Shipper", red);
        let Block::Paragraph(r) = &d.0[0] else { unreachable!() };
        let colored: Vec<&str> = r.iter().filter(|x| x.style.color == Some(red)).map(|x| x.text.as_str()).collect();
        assert_eq!(colored, ["@Shipper", "@Shipper"]);
        assert_eq!(r[0].text, "ask ");
        assert!(r.last().unwrap().style.code && r.last().unwrap().style.color.is_none(), "code keeps its colour");
        assert_eq!(d.text(), "ask @Shipper and @Shipper@Shipper\n");
    }

    /// Streaming text motion: a streaming reply's newest characters take its colour at
    /// their fade, counted as `text()` reads, across paragraphs and past a code block; links and code keep their look
    /// and what came before the tail is untouched.
    #[test]
    fn a_streaming_tail_fades_its_newest_prose_and_keeps_links_and_code() {
        let ink = gpui::black();
        let link = Style { link: Some("https://a.dev".into()), ..Style::default() };
        let mut d = Doc(vec![
            Block::Paragraph(vec![Run::plain("One two")]),
            Block::Code { lang: None, text: "x".into() },
            Block::Paragraph(vec![Run::plain("three "), Run { text: "four".into(), style: link.clone() }, Run::plain(" five")]),
        ]);
        let before = d.text();
        // "One two\n" is 0..8, "x\n" 8..10, "three " 10..16, "four" 16..20, " five" 20..25.
        d.fade_tail(&[(4, 0.5), (13, 0.25)], ink);
        assert_eq!(d.text(), before, "the words are the same words");
        let Block::Paragraph(a) = &d.0[0] else { unreachable!() };
        assert_eq!(a.iter().map(|r| (r.text.as_str(), r.style.color)).collect::<Vec<_>>(), [("One ", None), ("two", Some(ink.opacity(0.5)))]);
        let Block::Paragraph(b) = &d.0[2] else { unreachable!() };
        let got: Vec<_> = b.iter().map(|r| (r.text.as_str(), r.style.color)).collect();
        assert_eq!(got, [("thr", Some(ink.opacity(0.5))), ("ee ", Some(ink.opacity(0.25))), ("four", None), (" five", Some(ink.opacity(0.25)))]);
        assert_eq!(b[2].style, link, "the link keeps its look");
        let mut same = d.clone();
        same.fade_tail(&[], ink);
        assert_eq!(same, d, "no tail, no change");
    }

    /// Contract change (review 307): paragraphs on screen are never forgotten, so the cap bounds what is kept beyond
    /// them. 600 drawn at once are all kept; once only a few are drawn, the rest leave down to the cap.
    #[gpui::test]
    fn kept_code_layout_cache_stays_bounded(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        struct Many(usize);
        impl gpui::Render for Many {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let runs = vec![Run::plain("call "), Run { text: "helper_fn()".into(), style: Style { code: true, ..Style::default() } }];
                let mut col = gpui::div().w(gpui::px(240.)).flex().flex_col();
                for i in 0..self.0 {
                    col = col.child(inline(gpui::ElementId::Name(format!("leak-code-{i}").into()), &runs, 14., cx));
                }
                col
            }
        }
        let (view, vcx) = cx.add_window_view(|_, _| Many(600));
        let frame = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.simulate_next_frame(cx);
            })
        };
        frame(vcx);
        assert_eq!(KEPT.with(|k| k.borrow().len()), 600, "control: every paragraph on screen is kept");
        vcx.update(|_, cx| view.update(cx, |v, _| v.0 = 10));
        for _ in 0..3 {
            frame(vcx);
        }
        let len = KEPT.with(|k| k.borrow().len());
        assert!(len <= KEPT_CAP, "KEPT inline-code layout cache grew unboundedly to {len} entries");
    }

    struct Keys(Vec<usize>);
    impl gpui::Render for Keys {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let code = Style { code: true, ..Default::default() };
            let mut col = gpui::div().flex().flex_col();
            for &i in &self.0 {
                let runs = [
                    Run { text: format!("Run {}then ", "word ".repeat(i % 40)), style: Style::default() },
                    Run { text: "cargo nextest run -p kit".into(), style: code.clone() },
                    Run { text: " and the list.".into(), style: Style::default() },
                ];
                col = col.child(gpui::div().w(gpui::px(420.)).child(paragraph(format!("rev-{i}").into(), &runs, Look { size: 15., line: 22., color: cx.theme().text1 }, cx)));
            }
            col
        }
    }
    fn split(i: usize) -> bool {
        code_lines(&format!("rev-{i}")).iter().any(|(t, b)| b > t)
    }
    fn kept_whole(i: usize) -> bool {
        KEPT.with(|k| k.borrow().get(&SharedString::from(format!("rev-{i}"))).is_some_and(|x| !x.before.is_empty()))
    }
    fn frame(vcx: &mut gpui::VisualTestContext) {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        vcx.run_until_parked();
    }

    /// REV307: a paragraph on screen whose code span was kept whole must not lay out split again when other
    /// paragraphs fill the cache.
    #[gpui::test]
    fn rev307_visible_code_span_never_resplits(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (view, vcx) = cx.add_window_view(|_, _| Keys((0..40).collect()));
        for _ in 0..3 {
            frame(vcx);
        }
        let p = (0..40).find(|&i| kept_whole(i)).expect("control: some code span straddled a line and is kept whole");
        assert!(!split(p), "control: P settled whole");
        let mut keys = vec![p];
        keys.extend(2000..2472);
        vcx.update(|_, cx| view.update(cx, |v, _| v.0 = keys));
        frame(vcx);
        frame(vcx);
        assert!(kept_whole(p) && !split(p), "control: P still whole with the cache full");
        // A new paragraph Q scrolls in under P.
        vcx.update(|_, cx| view.update(cx, |v, _| v.0 = vec![p, 5000]));
        frame(vcx);
        frame(vcx);
        assert!(!split(p), "P, still on screen, laid out with its code span split again (one-frame reflow)");
    }

    /// REV307: more keepers on screen than the cap: the layout never settles.
    #[gpui::test]
    fn rev307_many_code_spans_settle(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (view, vcx) = cx.add_window_view(|_, _| Keys((0..40).collect()));
        for _ in 0..3 {
            frame(vcx);
        }
        let classes: Vec<usize> = (0..40).filter(|&i| kept_whole(i)).collect();
        assert!(!classes.is_empty(), "control: some spans straddle and are kept whole");
        vcx.update(|_, cx| view.update(cx, |v, _| v.0 = (0..600).collect()));
        for _ in 0..8 {
            frame(vcx);
        }
        let still = (0..600).filter(|&i| classes.contains(&(i % 40)) && (split(i) || !kept_whole(i))).count();
        assert_eq!(still, 0, "{still} of 600 paragraphs still lay out split after 8 frames");
    }
}
