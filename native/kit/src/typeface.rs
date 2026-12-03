//! Fonts and the type scale (TOKENS 2).
//!
//! Good Company type (docs/brand/concepts/good-company/BRAND.md 5): Inter (variable, OFL, wght 400 to 600) for
//! everything people read and press, Funnel Display (OFL, wght 500 to 600) for headlines and big numbers at 26 and
//! up, Geist Mono (OFL, vercel/geist-font v1.9.2) for the record. Sizes 12, 13, 14, 15 and 17; weights 400, 500, 600.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Arc;

use gpui::{
    div, App, Div, FontFeatures, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
};

use crate::units::u;

/// Inter, not Inter Tight (Inter Tight read narrow and vertical; Inter is the wider, cleaner cut).
pub const UI: &str = "Inter";
pub const DISPLAY: &str = "Funnel Display";
pub const MONO: &str = "Geist Mono";
/// The UI face's bytes: Inter 4.001, subset and cut to wght 400..600 at opsz 14 (assets/fonts/subset.py).
pub static INTER_TTF: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");
pub static DISPLAY_TTF: &[u8] = include_bytes!("../assets/fonts/FunnelDisplay.ttf");
pub static MONO_TTF: &[u8] = include_bytes!("../assets/fonts/GeistMono.ttf");
/// Funnel Display draws any non-mono role at this size or more (BRAND 5: "Funnel Display appears at 26 and up").
pub const DISPLAY_FROM: f32 = 26.0;

pub fn register(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(INTER_TTF),
            Cow::Borrowed(DISPLAY_TTF),
            Cow::Borrowed(MONO_TTF),
        ])
        .expect("embedded fonts load");
}

/// The person's text size (Settings > General > Text size): every [`Role`] drawn through [`styled`] scales by it;
/// lengths, icons and marks do not (a text size that changed nothing was a bug). The
/// words are Small / Default / Large; a saved "medium" still reads as Default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextSize {
    Small,
    #[default]
    Default,
    Large,
}

impl TextSize {
    pub const ALL: [TextSize; 3] = [TextSize::Small, TextSize::Default, TextSize::Large];

    /// The word the Settings choice shows.
    pub fn word(self) -> &'static str {
        match self {
            TextSize::Small => "Small",
            TextSize::Default => "Default",
            TextSize::Large => "Large",
        }
    }

    /// A saved word in any case, including the older "Default", "Larger" and "Largest".
    pub fn parse(s: &str) -> Option<TextSize> {
        match s.trim().to_ascii_lowercase().as_str() {
            "small" => Some(TextSize::Small),
            "medium" | "default" => Some(TextSize::Default),
            "large" | "larger" | "largest" => Some(TextSize::Large),
            _ => None,
        }
    }

    /// How much the type grows: Small 13.4/14, Large 16/14 of the body size (0.957, 1, 1.143). Small was
    /// 13/14, too small; Large was 15/14, hard to see.
    pub fn scale(self) -> f32 {
        match self {
            TextSize::Small => 13.4 / 14.0,
            TextSize::Default => 1.0,
            TextSize::Large => 16.0 / 14.0,
        }
    }
}

thread_local! {
    /// The type scale of the calling thread's windows (the app's main thread; a test's own thread), so one test's
    /// text size never changes another's measurements.
    static TEXT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// The type scale now in force ([`TextSize::scale`]); set through `theme::set_text_size`.
pub fn text_scale() -> f32 {
    TEXT_SCALE.with(Cell::get)
}

pub(crate) fn set_text_scale(s: f32) {
    TEXT_SCALE.with(|c| c.set(s));
}

/// The saved text size, before the first window opens (no `App` yet); later changes go through
/// `theme::set_text_size`.
pub fn set_launch_text_size(size: TextSize) {
    set_text_scale(size.scale());
}

thread_local! {
    /// The code font the person chose (Settings > Appearance > Code font); `None` is ours, [`MONO`].
    static CODE_FAMILY: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
    /// The size code blocks draw at, before the text size.
    static CODE_SIZE: Cell<f32> = const { Cell::new(Role::CODE.size) };
}

/// The family code blocks, diffs and inline code draw in: the person's choice, else Geist Mono.
pub fn code_family() -> SharedString {
    CODE_FAMILY.with(|c| c.borrow().clone()).unwrap_or(SharedString::new_static(MONO))
}

/// The size code blocks draw at, after the text size.
pub fn code_size() -> f32 {
    scaled(CODE_SIZE.with(Cell::get))
}

/// Sets the code font (`None` for ours) and its size; read by the next frame.
pub fn set_code_font(family: Option<SharedString>, size: f32) {
    CODE_FAMILY.with(|c| *c.borrow_mut() = family.filter(|f| f.as_ref() != MONO));
    CODE_SIZE.with(|c| c.set(size));
}

/// A role's size after the person's text size.
pub fn scaled(size: f32) -> f32 {
    size * text_scale()
}

/// The drawn line box of `role` after the text size, as [`styled`] sets it.
pub fn line_px(role: Role) -> f32 {
    scaled(line_of(role)).ceil()
}

pub fn ui_features() -> FontFeatures {
    FontFeatures(Arc::new(vec![("cv11".into(), 0), ("zero".into(), 0)]))
}

/// [`ui_features`] plus OpenType `tnum`: Inter's proportional face with every figure on one advance, so times, counts,
/// money and sizes line up and do not jitter as they change (UI pass decisions 2026-11-13, item 8). Mono stays for
/// machine text only. GPUI passes the feature list to CoreText (macOS) and DirectWrite (Windows); the embedded Inter
/// carries the `tnum` lookup, so the figures change advance and nothing else.
pub fn tabular_features() -> FontFeatures {
    FontFeatures(Arc::new(vec![
        ("cv11".into(), 0),
        ("zero".into(), 0),
        ("tnum".into(), 1),
    ]))
}

/// One line of `role` text in Inter with tabular figures ([`tabular_features`]): the label for a time, a count, an
/// amount or a size. A mono role is drawn in Inter too: figures are never mono.
pub fn figures(s: impl Into<SharedString>, role: Role, color: Hsla) -> Div {
    label(
        s,
        Role {
            mono: false,
            ..role
        },
        color,
    )
    .font_family(UI)
    .font_features(tabular_features())
}

/// A text role: size in CSS px, weight, face. Values copied from TOKENS 2 and the 001 scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Role {
    pub size: f32,
    pub weight: FontWeight,
    pub mono: bool,
}

/// The UI weight (Reason R1, SOT Tokens): rows, labels and titles, at 420 as the SOT writes it (at 500
/// everything read bold). Body and chat text are 400; the one strong level in a block is 500.
pub const UI_WEIGHT: FontWeight = FontWeight(420.0);

/// The line of a wrapped message (Reason R1, SOT: chat body 14/20; measured again on demo.reasonmachines.com Nov 27 2026,
/// where 15/24 read too big and too wide).
pub const MESSAGE_LINE: f32 = 20.0;

/// BRAND §5 "Size / line": the line a run of `role` text sets when it wraps (message 14/20, row 14/18, step 13/18,
/// meta 12/16, page title 17/24, Settings' row 15/24; mono: code 13/20, meta 12/16, label 11/14; display 26 on 28, a
/// larger display on its own size).
pub fn line_of(role: Role) -> f32 {
    let size = role.size.round() as u32;
    if role.mono {
        return match size {
            0..=11 => 14.0,
            12 => 16.0,
            _ => 20.0,
        };
    }
    match size {
        0..=12 => 16.0,
        // Reading text at 14 sets Reason's 20 line; a row or label at 14 keeps 18.
        14 if role.weight == FontWeight::NORMAL => MESSAGE_LINE,
        13 | 14 => 18.0,
        15 => 24.0,
        16 => 22.0,
        // Reason's page title, 17 on 24 (was 22).
        17 => 24.0,
        n => (n as f32).max(28.0),
    }
}

const fn role(size: f32, weight: FontWeight) -> Role {
    Role {
        size,
        weight,
        mono: false,
    }
}

impl Role {
    /// Page title (Reason R1, SOT Type scale: the settings page title 17): 17/420, at the UI weight; hierarchy by
    /// colour, not by bold.
    pub const PAGE_TITLE: Role = role(17.0, UI_WEIGHT);
    /// A Pilot's name in its chat's top bar: the screen title's 17 at the name's 500 (smaller read
    /// too small).
    pub const PILOT_TITLE: Role = role(17.0, FontWeight::MEDIUM);
    /// Settings page titles are the page title (UI-RULES 10, batch 2).
    pub const SETTINGS_TITLE: Role = Role::PAGE_TITLE;
    /// Settings' own page title, row label and rail label, a step over the rest, big enough that the
    /// step shows: 20, and 15 over a 14 line.
    pub const SETTINGS_PAGE: Role = role(20.0, UI_WEIGHT);
    pub const SETTINGS_ROW: Role = role(15.0, FontWeight::NORMAL);
    pub const SETTINGS_NAV: Role = role(15.0, UI_WEIGHT);
    /// The hero (UI-RULES 10, batch 2): 26 on 28, the strongest text on the page, in Funnel Display at its BRAND 5 size
    /// (audit r2 #55; it was 28), at 500.
    pub const PAGE_HEAD: Role = role(26.0, FontWeight::MEDIUM);
    /// Sidebar rows, nav rows and settings rows (Reason R1, SOT Type scale: sidebar row label 14): 14/420. The embedded
    /// Inter is variable; the `wght` axis draws as written: DirectWrite instantiates it, and on macOS the vendored text
    /// system builds one instance per weight, in steps of 25, so 420 draws at 425 there (vendor/README.md,
    /// `kit/tests/inter_weights.rs`).
    pub const ROW: Role = role(14.0, UI_WEIGHT);
    /// A stat value (Home's "3", "$9.40"): 26/500, its own role so the stats do not move with the page title.
    pub const STAT: Role = role(26.0, FontWeight::MEDIUM);
    /// A Settings section head ("Appearance", "Startup"): 15/500 (Reason R1: nothing above 17, no 600 headings).
    pub const SECTION_HEAD: Role = role(15.0, FontWeight::MEDIUM);
    /// A step's question inside a card ("What is its name?"): 26, the other role above 17 (Reason R1), at 500.
    pub const QUESTION: Role = role(26.0, FontWeight::MEDIUM);
    /// A card's own header ("New Pilot"): 14/500, quieter than the question under it.
    pub const CARD_HEAD: Role = role(14.0, FontWeight::MEDIUM);
    /// Section and window header titles: 12/420 (Reason R1's SOT section header is 13).
    pub const SECTION: Role = role(12.0, UI_WEIGHT);
    /// A section name over a list's rows, in [`head_ink`]: Reason's, measured on its sidebar ("Reasons", "Sessions")
    /// and its Search's groups, 13 / 420 on 18. The sidebar's heads, Search's and @'s, a menu's and a pick list's groups.
    pub const HEAD: Role = role(13.0, UI_WEIGHT);
    /// A section head in a side pane, in [`head_ink`]: Reason's Details ("Computer", "Loops"), measured at 14 / 420 on 18,
    /// the size of the rows under it and lighter.
    pub const PANEL_HEAD: Role = role(14.0, UI_WEIGHT);
    /// Message body, composer text and placeholder (Reason R1, SOT: chat body 14/20 weight 400): 14/400; a wrapped
    /// message sets [`MESSAGE_LINE`].
    pub const MESSAGE: Role = role(14.0, FontWeight::NORMAL);
    /// 001 "Body 14/400"; sidebar nav labels.
    pub const BODY: Role = role(14.0, FontWeight::NORMAL);
    /// Names, card titles: 14/500.
    pub const NAME: Role = role(14.0, FontWeight::MEDIUM);
    /// A list item's own name (a provider's name at 600 over its 500 row action).
    pub const ITEM_NAME: Role = role(14.0, FontWeight::SEMIBOLD);
    /// An account's plan ("Max"), its one signed-in state (13 at 600 in text).
    pub const PLAN: Role = role(13.0, FontWeight::SEMIBOLD);
    /// 001 "Secondary 13/400"; menu rows, settings labels, chip labels.
    pub const SECONDARY: Role = role(13.0, FontWeight::NORMAL);
    /// Buttons and chips: 13/500.
    pub const CONTROL: Role = role(13.0, FontWeight::MEDIUM);
    /// A tray's title over the composer (the goal tray's, the sessions line's).
    pub const TRAY_TITLE: Role = role(13.0, UI_WEIGHT);
    /// The large primary's label (#889 PrimaryLarge, 114): 15/500.
    pub const CONTROL_LARGE: Role = role(15.0, FontWeight::MEDIUM);
    /// Section and group labels (Reason R1, SOT: settings group label 12/16): 12/420.
    pub const LABEL: Role = role(12.0, UI_WEIGHT);
    /// A count badge's figure: 12/500 in an 18 signal pill. Twelve is the smallest of the five product sizes (BRAND 5),
    /// so the owner's "a little bit smaller" (Nov 19) is the pill, 20 to 18, and the "9+" cap.
    pub const BADGE: Role = role(12.0, FontWeight::MEDIUM);
    /// Status lines and sublines (Reason R1, SOT: sub-lines 12): 12/400.
    pub const CAPTION: Role = role(12.0, FontWeight::NORMAL);
    /// A button's label (BRAND 16): 15/500.
    pub const BUTTON: Role = role(15.0, FontWeight::MEDIUM);
    /// The label of the glass's large action (Apple's large control): 17/500.
    pub const ACTION: Role = role(17.0, FontWeight::MEDIUM);
    /// A mark, the grey pill a decision leaves (BRAND 8): 13/500, ink on grey, words only.
    pub const MARK: Role = role(13.0, FontWeight::MEDIUM);
    /// The working line of a run (BRAND 9): 14/500 in third text.
    pub const WORKING: Role = role(14.0, FontWeight::MEDIUM);
    /// Meta text (counts, durations): 12/400.
    pub const META: Role = role(12.0, FontWeight::NORMAL);
    /// Mono 13/400 on 20 (001 drew 12.5); timestamps use [`Role::MONO_META`], 12.
    pub const MONO: Role = Role {
        size: 13.0,
        weight: FontWeight::NORMAL,
        mono: true,
    };
    pub const MONO_META: Role = Role {
        size: 12.0,
        weight: FontWeight::NORMAL,
        mono: true,
    };
    /// Code: mono 13 on 20.
    pub const CODE: Role = Role {
        size: 13.0,
        weight: FontWeight::NORMAL,
        mono: true,
    };
}

/// A one-line label's width in CSS px at `role`, as [`label`] lays it out.
pub fn text_width(text: &str, role: Role, window: &gpui::Window) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = gpui::Font { family: UI.into(), features: ui_features(), fallbacks: None, weight: role.weight, style: gpui::FontStyle::Normal };
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
    let shaped = window.text_system().shape_line(text.to_string().into(), u(scaled(role.size)), &[run], None);
    f32::from(shaped.width) / crate::units::zoom()
}

/// How many lines `text` takes at `role` wrapped at `width` CSS px, as a wrapping [`label`] lays it out.
pub fn wrapped_lines(text: &str, role: Role, width: f32, window: &gpui::Window) -> usize {
    if text.is_empty() {
        return 0;
    }
    let font = gpui::Font { family: UI.into(), features: ui_features(), fallbacks: None, weight: role.weight, style: gpui::FontStyle::Normal };
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None };
    let shaped = window.text_system().shape_text(text.to_string().into(), u(scaled(role.size)), &[run], Some(u(width)), None);
    shaped.map(|lines| lines.iter().map(|l| l.wrap_boundaries.len() + 1).sum()).unwrap_or(1)
}

/// A section head's ink, as a share of the full ink: Reason's section names are its ink at 40%, lighter than its rows'
/// second lines (56%).
pub const HEAD_INK: f32 = 0.40;
/// The dark head ink: our dark sidebar is darker than Reason's (#0e0e0e against #141414) and our ink a step off white,
/// so 40% read 3.5:1 there against Reason's 3.7:1; 42% reads as Reason's.
pub const HEAD_INK_DARK: f32 = 0.42;

/// A section head's ink ([`Role::HEAD`], [`Role::PANEL_HEAD`]): the full ink at [`HEAD_INK`], [`HEAD_INK_DARK`] in dark.
/// Under AA on purpose (BRAND 15).
pub fn head_ink(t: &crate::Theme) -> Hsla {
    let k = if t.mode == crate::Mode::Dark { HEAD_INK_DARK } else { HEAD_INK };
    Hsla { a: t.text1.a * k, ..t.text1 }
}

/// One line of text in `role` and `color`. The line box is the role's line from BRAND 5 ([`line_of`]: 14 on 18, 12 on
/// 16, 15 on 24); GPUI centres the ascent-to-descent band in it, which keeps Inter's cap band on the box centre
/// (see `center`). Before, the box was the font size, which packed stacked lines tight; line height is always
/// comfortable.
pub fn label(s: impl Into<SharedString>, role: Role, color: Hsla) -> Div {
    let s: SharedString = s.into();
    #[cfg(debug_assertions)]
    WORDS.with(|w| {
        if let Some(v) = w.borrow_mut().as_mut() {
            v.push(s.clone());
        }
    });
    styled(role, color).child(s)
}

thread_local! {
    /// The words [`label`] drew while [`words_in`] listens; `None` the rest of the time. Debug builds only (tests read
    /// it); a release build records nothing.
    static WORDS: std::cell::RefCell<Option<Vec<SharedString>>> = const { std::cell::RefCell::new(None) };
}

/// Every word [`label`] drew while `f` ran, so a screen's test can say what a frame shows and what it holds back.
/// Recorded in debug builds only: a release build returns none.
pub fn words_in<R>(f: impl FnOnce() -> R) -> (R, Vec<SharedString>) {
    let outer = WORDS.with(|w| w.borrow_mut().replace(Vec::new()));
    let out = f();
    let got = WORDS.with(|w| std::mem::replace(&mut *w.borrow_mut(), outer)).unwrap_or_default();
    (out, got)
}

/// A channel's name as it reads everywhere (header, mentions, search, places): "#" against the name, no space
/// between.
pub fn channel_name(name: &str) -> String {
    format!("#{}", channel_input(name))
}

/// A channel's name as a person typed it: any "#" and spaces before it dropped, so "# site-launch" and
/// "#site-launch" keep the same name.
pub fn channel_input(typed: &str) -> String {
    typed.trim().trim_start_matches(|c: char| c == '#' || c.is_whitespace()).to_string()
}

/// The separator a copy string joins its parts with (AGENTS.md: "copy strings use `" | "` (`SEP`) and render with a
/// gap between parts"): never drawn, never a middle dot (rule 6). [`parted`] draws the parts.
pub const SEP: &str = " | ";

/// The gap between a string's parts on screen.
pub const SEP_GAP: f32 = 8.0;

/// One line of text whose parts are joined by [`SEP`]: each part its own label, [`SEP_GAP`] apart, in `role` and
/// `color`. A string with no separator is a plain [`label`].
pub fn parted(s: impl Into<SharedString>, role: Role, color: Hsla) -> Div {
    let s: SharedString = s.into();
    if !s.contains(SEP) {
        return label(s, role, color);
    }
    let mut row = gpui::div().flex_none().flex().items_center().gap(u(SEP_GAP));
    for part in s.split(SEP) {
        row = row.child(label(part.to_string(), role, color));
    }
    row
}

thread_local! {
    /// The roles text was built in while [`roles_in`] listens; `None` the rest of the time.
    static SEEN: std::cell::RefCell<Option<Vec<Role>>> = const { std::cell::RefCell::new(None) };
}

/// Every role text took while `f` ran ([`styled`], and text that sets a role's size itself and says so with [`seen`]),
/// so a screen's test can hold it to its few roles (never three or four different fonts and sizes).
pub fn roles_in<R>(f: impl FnOnce() -> R) -> (R, Vec<Role>) {
    let outer = SEEN.with(|s| s.borrow_mut().replace(Vec::new()));
    let out = f();
    let got = SEEN.with(|s| std::mem::replace(&mut *s.borrow_mut(), outer)).unwrap_or_default();
    (out, got)
}

/// Text in `role` drawn without [`styled`] (a chat bubble's words): [`roles_in`] sees it too.
pub fn seen(role: Role) {
    SEEN.with(|s| {
        if let Some(v) = s.borrow_mut().as_mut() {
            v.push(role);
        }
    });
}

/// The text style of `role` on an empty box, for callers that add their own text element.
pub fn styled(role: Role, color: Hsla) -> Div {
    seen(role);
    let size = scaled(role.size);
    let line = line_px(role);
    let d = div()
        .flex_none()
        .whitespace_nowrap()
        .text_size(u(size))
        .line_height(u(line))
        .font_weight(role.weight)
        .text_color(color);
    if role.mono {
        d.font_family(MONO)
    } else if role.size >= DISPLAY_FROM {
        d.font_family(DISPLAY)
    } else {
        d
    }
}

/// Mono text (times, counts, kbd hints).
pub fn mono(s: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    label(
        s,
        Role {
            size,
            weight: FontWeight::NORMAL,
            mono: true,
        },
        color,
    )
}

/// Lets a caller write `label(..).into_any_element()` style chains without importing traits.
pub fn any(e: impl IntoElement) -> gpui::AnyElement {
    e.into_any_element()
}

/// How far (CSS px) a one-line clip reaches above and below its line box. A [`label`]'s line box is the font size,
/// but Inter's ascent-to-descent band is 1.21 em, so a clip at the line box cut the descenders of g, p, y and the
/// bowls under them (401 "Review waiting on you"). Covers every role at the largest text size; locked below.
pub const INK_OVERHANG: f32 = 6.0;

/// `text` (a [`label`]) cut to one `width`-wide line that ends in an ellipsis. The clip is horizontal only in effect:
/// it reaches [`INK_OVERHANG`] past the line box above and below (padding, cancelled by a negative margin so the
/// layout keeps the line box's height), and the label itself never clips, so descenders draw whole.
pub fn clip_line(text: Div, width: f32) -> Div {
    div()
        .w(u(width))
        .flex_none()
        .flex()
        .items_center()
        .py(u(INK_OVERHANG))
        .my(u(-INK_OVERHANG))
        .overflow_hidden()
        .child(text.flex_shrink(1.).min_w_0().text_ellipsis())
}

/// [`clip_line`] for a line that takes the room its row leaves (a flex child, no fixed width): cut to one line with an
/// ellipsis, its descenders whole.
pub fn clip_fill(text: Div) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .py(u(INK_OVERHANG))
        .my(u(-INK_OVERHANG))
        .overflow_hidden()
        .child(text.flex_shrink(1.).min_w_0().text_ellipsis())
}

#[cfg(test)]
mod tests {
    /// A screen's type check reads the roles its text was built in, and only while it asks.
    #[test]
    fn roles_in_sees_the_roles_built_inside_it_and_nothing_outside() {
        let _ = label("before", Role::PAGE_HEAD, gpui::black());
        let ((), seen) = super::roles_in(|| {
            let _ = label("a name", Role::NAME, gpui::black());
            let _ = mono("cmd", 13.0, gpui::black());
            super::seen(Role::MESSAGE);
        });
        let _ = label("after", Role::CAPTION, gpui::black());
        assert_eq!(seen, vec![Role::NAME, Role { size: 13.0, weight: gpui::FontWeight::NORMAL, mono: true }, Role::MESSAGE]);
        let ((), none) = super::roles_in(|| ());
        assert!(none.is_empty(), "nothing built, nothing seen");
    }

    /// "#name" with no space, the same when people type it.
    #[test]
    fn a_channel_reads_hash_against_its_name() {
        assert_eq!(super::channel_name("site-launch"), "#site-launch");
        assert_eq!(super::channel_name("# site-launch"), "#site-launch");
        assert_eq!(super::channel_name("#site-launch"), "#site-launch");
        assert_eq!(super::channel_input("  #  pricing page "), "pricing page");
        assert_eq!(super::channel_input("a#b"), "a#b");
    }

    /// Reason's chat body (size, line) as its live app computes it (demo.reasonmachines.com, Nov 27 2026).
    const REASON_BODY: (f32, f32) = (14.0, 20.0);
    /// Reason's Settings page title (size, line), same walk.
    const REASON_PAGE_TITLE: (f32, f32) = (17.0, 24.0);
    use super::*;
    use crate::center::FontMetrics;
    use gpui::{px, Context, InteractiveElement, Render, TestAppContext, Window};

    /// Every role's ink band (ascent to descent) fits in its line box plus the overhang, at the largest text size.
    #[test]
    fn clip_overhang_covers_every_roles_descenders() {
        let roles = [
            Role::PAGE_TITLE,
            Role::SETTINGS_TITLE,
            Role::SETTINGS_PAGE,
            Role::SETTINGS_ROW,
            Role::SETTINGS_NAV,
            Role::PAGE_HEAD,
            Role::ROW,
            Role::SECTION,
            Role::HEAD,
            Role::PANEL_HEAD,
            Role::MESSAGE,
            Role::BODY,
            Role::NAME,
            Role::SECONDARY,
            Role::CONTROL,
            Role::LABEL,
            Role::CAPTION,
            Role::META,
            Role::MONO,
            Role::MONO_META,
            Role::CODE,
        ];
        let inter = FontMetrics::read(INTER_TTF).unwrap();
        let mono = FontMetrics::read(MONO_TTF).unwrap();
        for r in roles {
            let m = if r.mono { mono } else { inter };
            let size = r.size * TextSize::Large.scale();
            let band = (m.ascent + m.descent) * size / m.units_per_em;
            let over = (band - size.ceil()) / 2.0;
            assert!(
                over <= INK_OVERHANG,
                "{r:?}: ink reaches {over} px past the line box, clip covers {INK_OVERHANG}"
            );
        }
        // Negative control: the old clip (at the line box, overhang 0) cuts Inter's descenders.
        let band = (inter.ascent + inter.descent) * 13.5 / inter.units_per_em;
        assert!(
            band > 14.0,
            "a 13.5 px label's ink overruns its 14 px line box"
        );
    }

    /// Good Company BRAND 5 (contract change from Reason R1, Nov 19 2026; lighter, so
    /// not everything reads bold): sizes 12, 13, 14, 15 and 17 only, weights 400 to read, 420 to scan and 500 to name
    /// or press, one strong level per block; Funnel Display (26 and up) for the hero, the question and the
    /// stat; mono 13 for code and the record (the mono label at 11 is the one exception the table allows).
    #[test]
    fn roles_follow_the_good_company_table() {
        let pair = |r: Role| (r.size, r.weight, r.mono);
        assert_eq!(UI_WEIGHT, FontWeight(420.0), "rows scan at 420");
        assert_eq!(pair(Role::ROW), (14.0, UI_WEIGHT, false), "sidebar row 14/420");
        // Contract change (Reason Machines' font hierarchy as the reference): the
        // page title is Reason's Settings title, 17 / 420 on 24 (was 17 / 500 on 22); hierarchy by size, not weight.
        assert_eq!((pair(Role::PAGE_TITLE), line_of(Role::PAGE_TITLE)), ((REASON_PAGE_TITLE.0, UI_WEIGHT, false), REASON_PAGE_TITLE.1), "page title");
        assert_eq!(pair(Role::SECTION), (12.0, UI_WEIGHT, false), "section name 12/420");
        // The heads follow Reason's sizes as well as its colours: the heads are Reason's, its section name 13 / 420
        // and its Details head 14 / 420, on 18.
        assert_eq!((pair(Role::HEAD), line_of(Role::HEAD)), ((13.0, UI_WEIGHT, false), 18.0), "section name 13/420 on 18");
        assert_eq!((pair(Role::PANEL_HEAD), line_of(Role::PANEL_HEAD)), ((14.0, UI_WEIGHT, false), 18.0), "pane head 14/420 on 18");
        // Contract change (the thread matches Reason's pixel for pixel): the message reads at Reason's chat
        // body, measured on its live app (Inter 14px, line 20px, weight 400); it was 15/24.
        assert_eq!(pair(Role::MESSAGE), (REASON_BODY.0, FontWeight::NORMAL, false), "message at Reason's body size");
        assert_eq!((MESSAGE_LINE, line_of(Role::MESSAGE)), (REASON_BODY.1, REASON_BODY.1), "message line at Reason's");
        assert_eq!(line_of(Role::ROW), 18.0, "a 14 row keeps its 18 line");
        assert_eq!(pair(Role::NAME), (14.0, FontWeight::MEDIUM, false), "sender and Pilot name 14/500");
        assert_eq!(pair(Role::BUTTON), (15.0, FontWeight::MEDIUM, false), "button 15/500");
        assert_eq!(pair(Role::MARK), (13.0, FontWeight::MEDIUM, false), "mark 13/500");
        assert_eq!(pair(Role::WORKING), (14.0, FontWeight::MEDIUM, false), "working line 14/500");
        assert_eq!(pair(Role::CODE), (13.0, FontWeight::NORMAL, true), "code 13 mono");
        assert_eq!(Role::SETTINGS_TITLE, Role::PAGE_TITLE, "a Settings title is the screen title");
        for r in [Role::PAGE_HEAD, Role::QUESTION, Role::STAT] {
            assert!(r.size >= DISPLAY_FROM, "{r:?}: a display role draws in Funnel Display");
        }
        let all = [
            Role::PAGE_TITLE, Role::ROW, Role::SECTION_HEAD, Role::CARD_HEAD, Role::SECTION, Role::HEAD, Role::PANEL_HEAD, Role::MESSAGE, Role::BODY,
            Role::NAME, Role::SECONDARY, Role::CONTROL, Role::CONTROL_LARGE, Role::TRAY_TITLE, Role::LABEL, Role::BADGE,
            Role::CAPTION, Role::META, Role::BUTTON, Role::MARK, Role::WORKING, Role::MONO, Role::MONO_META, Role::CODE,
            Role::ITEM_NAME, Role::PLAN, Role::ACTION,
        ];
        for r in all {
            assert!([12.0, 13.0, 14.0, 15.0, 17.0].contains(&r.size), "{r:?}: off the five product sizes");
            assert!([400.0, 420.0, 500.0, 600.0].contains(&r.weight.0), "{r:?}: off the four weights");
        }
    }

    /// The choice reads Small / Default / Large; a saved "medium" (the old word) still parses to Default.
    #[test]
    fn text_size_reads_small_default_large() {
        assert_eq!(TextSize::ALL.map(TextSize::word), ["Small", "Default", "Large"]);
        assert_eq!(TextSize::parse("medium"), Some(TextSize::Default), "a saved Medium still reads");
        assert_eq!(TextSize::parse("Default"), Some(TextSize::Default));
        assert_eq!(TextSize::default(), TextSize::Default);
        for t in TextSize::ALL {
            assert_eq!(TextSize::parse(t.word()), Some(t), "{t:?} reads back");
        }
    }

    /// Rewrites the earlier "Large at most a step over": Small keeps 13.4/14, a 12 label stays legible at
    /// 11.5; Large rises to 16/14, since 15/14 was hard to see. The scales are 0.957, 1 and 1.143.
    #[test]
    fn the_scales_are_0_957_1_and_1_143() {
        let s = TextSize::ALL.map(|t| (t.scale() * 1000.0).round() / 1000.0);
        assert_eq!(s, [0.957, 1.0, 1.143]);
        assert!(12.0 * TextSize::Small.scale() >= 11.45, "a 12 label at Small draws at {}", 12.0 * TextSize::Small.scale());
    }

    /// The embedded Inter carries an `fvar` table: the file is variable. That a weight draws as written is locked on
    /// macOS by `kit/tests/inter_weights.rs`; DirectWrite instantiates the `wght` axis itself.
    #[test]
    fn the_embedded_inter_is_variable() {
        let tables = u16::from_be_bytes([INTER_TTF[4], INTER_TTF[5]]) as usize;
        assert!(
            (0..tables).any(|i| &INTER_TTF[12 + 16 * i..16 + 16 * i] == b"fvar"),
            "the embedded Inter is variable"
        );
    }

    struct Probe(Role);
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            div().flex().flex_col().child(
                div().debug_selector(|| "slot".into()).child(
                    clip_line(
                        label("Review waiting on you, Gp", self.0, gpui::black()),
                        120.,
                    )
                    .debug_selector(|| "clip".into()),
                ),
            )
        }
    }

    /// The clip rect (the clip box's bounds) holds the ink band of a G and p heading; the slot keeps the line box.
    #[gpui::test]
    fn clip_line_mask_holds_the_ink_band(cx: &mut TestAppContext) {
        for role in [
            Role::SECTION,
            Role {
                size: 13.5,
                ..Role::BODY
            },
        ] {
            let (_, cx) = cx.add_window_view(|_, _| Probe(role));
            cx.run_until_parked();
            let slot = cx.debug_bounds("slot").expect("slot drawn");
            let clip = cx.debug_bounds("clip").expect("clip drawn");
            let m = FontMetrics::read(INTER_TTF).unwrap();
            let size = role.size;
            // The line box is the role's BRAND 5 line (Nov 23 2026), not the font size.
            let line = line_of(role).ceil();
            let band = (m.ascent + m.descent) * size / m.units_per_em;
            assert_eq!(slot.size.height, px(line), "layout keeps the line box");
            assert_eq!(clip.size.width, px(120.));
            let (top, bottom) = (f32::from(clip.top()), f32::from(clip.bottom()));
            let (ink_top, ink_bottom) = (
                f32::from(slot.top()) + (line - band) / 2.0,
                f32::from(slot.top()) + (line + band) / 2.0,
            );
            assert!(
                top <= ink_top && bottom >= ink_bottom,
                "clip {top}..{bottom} cuts the ink {ink_top}..{ink_bottom}"
            );
        }
    }
}
