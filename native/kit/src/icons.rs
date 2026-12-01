//! Icons and pilot marks. `path` is the one lookup from a catalogue name (TOKENS 8, the 001
//! list) to an embedded file; when the icon lane (branch `redesign/icons`) lands, its files replace
//! `kit/assets/icons` and `kit/assets/marks` and only this table changes.

use gpui::{div, svg, AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Styled, Svg, Window};

use crate::overlays::KitTooltip;
use crate::theme::Theme;
use crate::units::u;

/// The crossed wrench and screwdriver: the one icon of every Tools entry (Settings nav, the "+" menu, a tool's row), T12.
pub const TOOLS_ICON: &str = "tools";

/// "Needs you", and an approval that waits on the person: the exclamation in a circle, one glyph wherever it shows, in
/// second text (Good Company BRAND 14). The hand means a hand only: Take over and Hand back.
pub const NEEDS_YOU: &str = "alert-circle";
/// A failed state: the circle with an x, so it never reads as [`NEEDS_YOU`].
pub const FAILED: &str = "x-circle";

/// The 001 catalogue in its drawn order (43 glyphs).
pub const CATALOGUE: [&str; 43] = [
    "alert-circle", "at", "automation", "bell", "sandbox", "brain", "layout", "card", "check", "clock",
    "code", "file-text", "folder", "globe", "goal", "grid-2x2", "hand", "home", "inbox", "key",
    "layers", "lock", "mail", "git-branch", "mic", "play", "plus", "list-indent", "search", "arrow-up",
    "shield-check", "sparkle", "table", "wrench", "plug", "download", "bot", "arrow-up-right",
    "terminal", "message-square", "check-square", "alert-triangle", "x",
];

/// Catalogue or app name to embedded file: the icon lane's names (docs/redesign/ICONS.md), the 001
/// catalogue's names as aliases, then any embedded `icons/<name>.svg`. `None` = not drawn yet.
pub fn path(name: &str) -> Option<&'static str> {
    // A vendor's own logo (logos.rs) for its brand names; "x" and "calendar" stay the line icons.
    if name.starts_with("brand-") || name.starts_with("provider-") {
        if let Some(k) = crate::logos::key(name) {
            let f = crate::logos::file(k);
            return crate::assets::all().find(|p| *p == f);
        }
    }
    let file = match name {
        "at" => "at-sign",
        "automation" => "automations",
        "card" => "credit-card",
        "grid-2x2" => "factory",
        "list-indent" => "queue",
        "sparkle" => "spark",
        "bot" => "agent",
        "dots" => "more-h",
        "gear" => "settings",
        "file" => "file-text",
        "message" => "message-square",
        "external" => "external-link",
        "sheet" => "table",
        "refresh" => "refresh-cw",
        "return" => "corner-down-left",
        "reply" => "corner-up-left",
        "queued" => "corner-down-right",
        // Brand marks (catalog.rs draws them in one treatment) and devices.
        "anthropic" | "claude" => "logo-claude",
        "openai" | "gpt" => "logo-openai",
        "codex" => "logo-codex",
        "xai" | "grok" => "logo-grok",
        "google" | "gemini" => "logo-gemini",
        "cursor" => "logo-cursor",
        "opencode" => "logo-opencode",
        "devin" => "logo-devin",
        "kiro" => "logo-kiro",
        "pi" => "logo-pi",
        "muse" => "logo-muse",
        "fx" => "logo-fx",
        "github" => "logo-github",
        "apple" | "macos" => "brand-apple",
        "windows" => "brand-windows",
        "iphone" | "device-iphone" => "phone",
        "device-mac-mini" => "mac-mini",
        "device-cloud" => "cloud",
        "device-laptop" => "laptop",
        "attach" => "paperclip",
        "screenshot" => "scan",
        other => other,
    };
    crate::assets::all().find(|p| p.strip_prefix("icons/").and_then(|f| f.strip_suffix(".svg")) == Some(file))
}

/// ICONS.md lookup rule: an icon drawn at S CSS px uses `<name>.<S>.svg` when the lane drew that sharp
/// master (12 and 14), else the 16 px `<name>.svg`.
pub fn path_at(name: &str, size: f32) -> Option<&'static str> {
    let base = path(name)?;
    if size.fract() == 0.0 && (size == 12.0 || size == 14.0) {
        let sized = format!("{}.{}.svg", base.trim_end_matches(".svg"), size as u32);
        if let Some(p) = crate::assets::all().find(|p| *p == sized) {
            return Some(p);
        }
        if size == 12.0 {
            if let Some(p) = made_twelve(base) {
                return Some(p);
            }
        }
    }
    Some(base)
}

/// The `.12` cut [`crate::assets::Assets`] makes for a line master with no hand cut (walk r2 F9), named once per master.
fn made_twelve(base: &'static str) -> Option<&'static str> {
    static MADE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<&'static str, Option<&'static str>>>> = std::sync::OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    *made.entry(base).or_insert_with(|| {
        let sized = format!("{}.12.svg", base.trim_end_matches(".svg"));
        crate::assets::twelve(&sized).map(|_| &*Box::leak(sized.into_boxed_str()))
    })
}

/// A bare icon (README: no tiles behind icons) in a square box of `size`. GPUI snaps the box to
/// device pixels and rasterises the SVG at 2x before sampling it down, so strokes stay crisp.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    let s = svg().flex_none().size(u(size));
    match path_at(name, size) {
        Some(p) => {
            // A vendor logo is filled with the theme's logo gradient; the ink only tells which theme it sits on.
            match p.strip_prefix("icons/logo-").and_then(|f| f.strip_suffix(".svg")).filter(|k| crate::logos::LOGOS.contains(k)) {
                Some(k) => s.text_color(crate::logos::colour(k, ink_mode(color), color)).gradient(crate::logos::fill(ink_mode(color))).path(p),
                None => s.text_color(color).path(p),
            }
        }
        None => s.text_color(color),
    }
}

/// Review 12 (BRAND 16): the chat box's own glyphs, the only icons drawn at stroke 1.5 (every other stays at 1.25).
pub const BOX_ICONS: [&str; 4] = ["plus", "mic", "arrow-up", "stop"];
/// The chat box's icon size.
pub const BOX_ICON: f32 = 18.0;

/// One of [`BOX_ICONS`] at [`BOX_ICON`], from its `.box` cut (the 20 grid at stroke 1.5).
pub fn box_icon(name: &str, color: Hsla) -> Svg {
    debug_assert!(BOX_ICONS.contains(&name), "{name}: only the chat box's glyphs have a box cut");
    let s = svg().flex_none().size(u(BOX_ICON)).text_color(color);
    match path(name).map(|p| format!("{}.box.svg", p.trim_end_matches(".svg"))).and_then(|f| crate::assets::all().find(|p| *p == f)) {
        Some(p) => s.path(p),
        None => s,
    }
}

/// `glyph` turned `deg` degrees clockwise about its centre: a disclosure chevron turning with
/// [`crate::controls::hover::turn_mix`] (`turned(icon("chevron-right", ..), 90. * k)`).
pub fn turned(glyph: Svg, deg: f32) -> Svg {
    if deg.abs() < 0.01 {
        return glyph;
    }
    glyph.with_transformation(gpui::Transformation::rotate(gpui::radians(deg.to_radians())))
}

/// The "open" arrow (owner, Nov 6: "kind of long", and everywhere): one compact arrow-up-right, this many px square.
pub const OPEN_ARROW: f32 = 14.0;
/// The gap between the word an open arrow follows and the arrow.
pub const OPEN_GAP: f32 = 4.0;

/// The one open arrow every site draws.
pub fn open_arrow(color: Hsla) -> Svg {
    icon("arrow-up-right", OPEN_ARROW, color)
}

/// A word and its open arrow, [`OPEN_GAP`] apart: how "Open" reads on a card, a row or a ticket.
pub fn open_link(words: impl Into<gpui::SharedString>, role: crate::typeface::Role, color: Hsla) -> Div {
    use gpui::InteractiveElement as _;
    div()
        .flex()
        .items_center()
        .gap(u(OPEN_GAP))
        .child(crate::typeface::label(words, role, color).debug_selector(|| "open-link-label".into()))
        .child(div().flex_none().size(u(OPEN_ARROW)).debug_selector(|| "open-link-arrow".into()).child(open_arrow(color)))
}

/// A pass or fail mark (owner, Nov 5: "I hate how check marks and crosses look"): the thin masters,
/// muted, a pass in text-3 and a fail in the soft error text; never a heavy green or red glyph.
pub fn tick(passed: bool, size: f32, t: &Theme) -> Svg {
    icon(if passed { "check" } else { "x" }, size, tick_colour(passed, t))
}

/// The colour of a [`tick`].
pub fn tick_colour(passed: bool, t: &Theme) -> Hsla {
    if passed {
        t.text3
    } else {
        t.bad_text
    }
}

/// The theme an ink belongs to: one of a theme's text tokens or its logo tint, else by lightness. The light theme's
/// logo tint is a mid blue, lighter than half, so lightness alone would call it dark.
fn ink_mode(ink: Hsla) -> crate::theme::Mode {
    use crate::theme::Mode;
    let (l, d) = (Theme::light(), Theme::dark());
    if [d.text1, d.text2, d.text3, crate::logos::tint(Mode::Dark)].contains(&ink) {
        crate::theme::Mode::Dark
    } else if [l.text1, l.text2, l.text3, crate::logos::tint(Mode::Light)].contains(&ink) || ink.l < 0.5 {
        crate::theme::Mode::Light
    } else {
        crate::theme::Mode::Dark
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Lead,
    Scout,
    Shipper,
    Reviewer,
    /// A pilot of the person's own roster ([`pilot`]), by its place in the roster.
    Pilot(u16),
}

impl Mark {
    /// The ink the mark draws everywhere: [`look`]'s ink.
    pub fn color(self, t: &Theme) -> Hsla {
        look(self, t).1
    }
    pub fn name(self) -> &'static str {
        match self {
            Mark::Lead => "Lead",
            Mark::Scout => "Scout",
            Mark::Shipper => "Shipper",
            Mark::Reviewer => "Reviewer",
            Mark::Pilot(i) => roster(|r| r.get(i as usize).map(|c| c.1).unwrap_or("Pilot")),
        }
    }
}

thread_local! {
    /// Pilots whose look the person changed (Settings > Pilots, saved as `marks.<slug>`).
    static CUSTOM: std::cell::RefCell<std::collections::HashMap<Mark, crate::marks::MarkSpec>> = Default::default();
}

/// Draws pilot `m` with `spec` everywhere from now on (`None` goes back to its preset).
pub fn set_custom(m: Mark, spec: Option<crate::marks::MarkSpec>) {
    let spec = spec.map(|s| crate::marks::spec::known(&pilot_id(m).unwrap_or_default(), s));
    CUSTOM.with(|c| {
        let mut c = c.borrow_mut();
        match spec {
            Some(s) => c.insert(m, s),
            None => c.remove(&m),
        };
    });
}

/// The look a pilot was given, if any (a roster pilot always has one).
pub fn custom(m: Mark) -> Option<crate::marks::MarkSpec> {
    CUSTOM.with(|c| c.borrow().get(&m).copied()).or_else(|| match m {
        Mark::Pilot(i) => roster(|r| r.get(i as usize).map(|c| c.2)),
        _ => None,
    })
}

/// The person's pilots, as the store names them: (id, name, look). Names are leaked once per pilot, so `Mark::name`
/// stays `&'static str`. One list for the process (walk Dec 1, b/06): a mark made off the UI thread (a thread's rows read
/// in the background) names the same pilot on it.
type Roster = Vec<(String, &'static str, crate::marks::MarkSpec)>;
static ROSTER: std::sync::Mutex<Roster> = std::sync::Mutex::new(Vec::new());

fn roster<T>(f: impl FnOnce(&mut Roster) -> T) -> T {
    f(&mut ROSTER.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// The mark of the person's pilot `id` called `name`, drawn with `spec`; the same pilot keeps its `Mark`.
pub fn pilot(id: &str, name: &str, spec: crate::marks::MarkSpec) -> Mark {
    let spec = crate::marks::spec::known(id, spec);
    roster(|r| {
        if let Some(i) = r.iter().position(|c| c.0 == id) {
            if r[i].1 != name {
                r[i].1 = Box::leak(name.to_string().into_boxed_str());
            }
            r[i].2 = spec;
            return Mark::Pilot(i as u16);
        }
        r.push((id.to_string(), Box::leak(name.to_string().into_boxed_str()), spec));
        Mark::Pilot((r.len() - 1) as u16)
    })
}

/// The mark the roster already holds for pilot `id` (the sidebar's), without drawing or changing one: `None` when no
/// surface has drawn that pilot yet.
pub fn known_pilot(id: &str) -> Option<Mark> {
    roster(|r| r.iter().position(|c| c.0 == id).map(|i| Mark::Pilot(i as u16)))
}

/// Updates a roster pilot's spec in-place when its look is saved, so every surface holding its `Mark` redraws at once.
pub fn update_pilot_spec(id: &str, spec: crate::marks::MarkSpec) {
    let spec = crate::marks::spec::known(id, spec);
    roster(|r| {
        if let Some(entry) = r.iter_mut().find(|c| c.0 == id) {
            entry.2 = spec;
        }
    });
}

/// The store id of a roster pilot.
pub fn pilot_id(m: Mark) -> Option<String> {
    match m {
        Mark::Pilot(i) => roster(|r| r.get(i as usize).map(|c| c.0.clone())),
        _ => m.preset_id().map(str::to_string),
    }
}

/// The ink a mark draws in this theme: the offered colour it wears (`marks::wearing`: its pick, else
/// its seed's pair, a dropped colour worn as its nearest). The one helper for it, so no surface
/// picks a mark's colour itself.
pub fn spec_ink(spec: &crate::marks::MarkSpec, t: &Theme) -> Hsla {
    gpui::rgb(crate::marks::palette::swatch(crate::marks::wearing(spec)).ink(t.mode)).into()
}

/// The (spec, ink) a Mark draws on every surface: a restyled pilot's saved look, else its
/// preset's, in the spec's own swatch ink (the committed `assets/marks/*.svg` carry the same
/// ink). Every mark caller resolves through here so a pilot is identical wherever it is drawn.
/// The `None` arm is unreachable in practice (a roster pilot always carries its spec).
pub fn look(m: Mark, t: &Theme) -> (Option<crate::marks::MarkSpec>, Hsla) {
    let spec = drawn_spec(m);
    (spec, spec.map_or(t.text1, |s| spec_ink(&s, t)))
}

/// The spec a Mark's face is drawn from on every surface: its saved or roster look, else its preset's. A house
/// Pilot that picked nothing wears its edition-3 body (`marks::body::brand`); a picked body or bare face wins, and
/// provider agents keep their own marks.
pub fn drawn_spec(m: Mark) -> Option<crate::marks::MarkSpec> {
    let spec = custom(m).or_else(|| m.preset_id().and_then(crate::marks::preset).map(|p| p.spec))?;
    if crate::marks::body::DRESS && !crate::marks::body::chosen(&spec) {
        if let Some(b) = pilot_id(m).as_deref().and_then(crate::marks::body::brand).and_then(crate::marks::body::gallery) {
            crate::marks::body::route(&spec, b);
        }
    }
    Some(spec)
}

/// A Pilot's bot mark in a `size` slot (bm3): the (design, swatch) pair its spec's seed carries,
/// at rest. A pilot the person restyled draws its saved pair; a coding agent's carries its logo.
pub fn mark(m: Mark, size: f32, t: &Theme) -> Div {
    if let Some((k, spec, ink)) = provider_look(m, t) {
        return with_tip(m, size, div().size_full().relative().child(crate::marks::paint::bot_face(&spec, size, crate::marks::State::Idle, ink, t.bg)).children(logo_badge(k, size, t.bg, t)));
    }
    let (spec, ink) = look(m, t);
    match spec {
        Some(spec) => with_tip(m, size, crate::marks::paint::bot_face(&spec, size, crate::marks::State::Idle, ink, t.bg)),
        None => div().flex_none().size(u(size)),
    }
}

/// What a house Pilot does, by its id (a Pilot hired under an old name keeps it): the second half of its face's tip.
pub fn role(m: Mark) -> Option<&'static str> {
    match pilot_id(m)?.as_str() {
        "lead" | "researcher" => Some("Leads the team"),
        "scout" => Some("Researches"),
        "shipper" | "atlas" => Some("Builds and ships"),
        "reviewer" | "iris" => Some("Reviews the work"),
        _ => None,
    }
}

/// The words under the pointer on a Pilot's face (C5, Nov 22: "a body never has to explain itself"): its name, and
/// what it does where it has a house role (the Reviewer "Devin Bo" says it reviews the work).
pub fn tip(m: Mark) -> gpui::SharedString {
    match role(m) {
        Some(r) => format!("{}{}{r}", m.name(), crate::typeface::SEP).into(),
        None => m.name().into(),
    }
}

/// A face of `size` with its [`tip`] under the pointer. The tip sits on an inner element with an id, so the face
/// keeps its plain `Div` for every caller; the selector names the words for tests.
fn with_tip(m: Mark, size: f32, face: impl IntoElement) -> Div {
    let words = tip(m);
    let id = gpui::ElementId::Name(format!("pilot-tip-{}-{}", pilot_id(m).unwrap_or_else(|| m.name().to_string()), size.round() as u32).into());
    let sel = format!("pilot-tip:{words}");
    div().flex_none().size(u(size)).child(div().id(id).size_full().debug_selector(move || sel).kit_tooltip(words).child(face))
}

/// The mark's share of its tile (104r: a Pilot on the same round disc as a person's initials).
pub const TILE_SHARE: f32 = 0.64;

/// A face tile's fill: a light tint of the Pilot's own ink over the page, so each Pilot reads
/// by colour too.
pub fn tile_tint(m: Mark, t: &Theme) -> Hsla {
    let (_, ink) = look(m, t);
    crate::controls::mix(t.bg, ink, if t.mode == crate::theme::Mode::Dark { 0.24 } else { 0.13 })
}

/// A Pilot's face on the same round tile as a person's initials disc (council 104r and 105w,
/// Nov 6 2026: bare glyphs beside initials discs read unfinished): one disc of `size`, the mark at
/// [`TILE_SHARE`] of it (one size, one weight for every Pilot), its eyes painted in the tint so
/// they read on any surface. `tag` is the tile's debug selector.
pub fn pilot_tile(m: Mark, size: f32, state: MarkState, tag: impl Into<gpui::SharedString>, t: &Theme) -> AnyElement {
    let (spec, ink) = look(m, t);
    let tint = tile_tint(m, t);
    let inner = pilot_face_in(size);
    let glyph = match spec {
        Some(spec) => crate::marks::paint::bot_face(&spec, inner, state, ink, tint),
        None => mark(m, inner, t).into_any_element(),
    };
    let tag: gpui::SharedString = tag.into();
    let tile = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .debug_selector(move || tag.to_string())
        .child(glyph);
    with_tip(m, size, tile).into_any_element()
}

/// A tool's family, by its glyph: the painted tile a tool, plugin or routine wears (owner, Nov 15 night: "get creative"
/// with tool icons, the way Codex paints computer use). Pilots never wear one.
pub fn tool_paint(glyph: &str) -> (u32, u32, u32) {
    match glyph {
        "globe" | "search" | "link" | "browser" => (0x2f6bff, 0x38c8ff, 0x8a7dff),
        "table" | "sheet" | "csv" | "chart" | "bar-chart" => (0x0e9f57, 0x8bdc6a, 0x00b3a4),
        "terminal" | "code" | "git" | "branch" | "git-branch" | "git-pull-request" => (0x232323, 0x5d5d66, 0x3f7bff),
        "file" | "folder" | "doc" | "pencil" | "attach" | "paperclip" | "layers" => (0xff7a2f, 0xffc857, 0xff4f7b),
        "cursor" | "computer" | "monitor" | "pointer" => (0xb83cff, 0xff7a59, 0x3f8cff),
        "plug" | "puzzle" | "tool" | "wrench" => (0x6a4dff, 0xc38bff, 0xff6fb1),
        "clock" | "refresh" | "calendar" | "spinner" => (0x009e9e, 0x5ad8b6, 0x2f8bff),
        "mail" | "chat" | "at" | "message" => (0xff4f6d, 0xffa24c, 0xb44dff),
        "sparkle" | "wand" => (0xe0369a, 0xffb35c, 0x7d5cff),
        "shield" | "shield-check" | "lock" | "key" => (0xe8452c, 0xffa13d, 0xff4f7b),
        "check" | "check-square" | "check-circle" | "goal" => (0x0e9f57, 0x7fd858, 0x00a8c6),
        "automation" | "automations" | "repeat" | "loop" => (0x009e9e, 0x5ad8b6, 0x2f8bff),
        _ => (0x55606e, 0x8d99a8, 0x6a7dff),
    }
}

/// The painted tool tile: a rounded square washed in its family's two tones, a third tone streaked up from one corner
/// and a soft light streak across the top, the glyph in white on it. One look in light and dark.
pub fn tool_tile(glyph: &'static str, size: f32) -> Div {
    let (a, b, c) = tool_paint(glyph);
    let (a, b, c): (Hsla, Hsla, Hsla) = (gpui::rgb(a).into(), gpui::rgb(b).into(), gpui::rgb(c).into());
    let radius = (size * 0.3).round();
    let streak = |angle: f32, from: Hsla, reach: f32| {
        div().absolute().top_0().left_0().size_full().rounded(u(radius)).bg(gpui::linear_gradient(angle, gpui::linear_color_stop(from, 0.), gpui::linear_color_stop(from.opacity(0.), reach)))
    };
    div()
        .flex_none()
        .relative()
        .size(u(size))
        .rounded(u(radius))
        .bg(gpui::linear_gradient(135., gpui::linear_color_stop(a, 0.), gpui::linear_color_stop(b, 1.)))
        .child(streak(30., c.opacity(0.75), 0.6))
        .child(streak(200., gpui::white().opacity(0.32), 0.45))
        .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(icon(glyph, (size * 0.58).round(), gpui::white())))
}

/// The coding agents with their own Pilot mark (T61, owner Nov 6): Claude Code, Codex, Antigravity, Cursor.
pub const CODING: [&str; 4] = ["claude", "codex", "antigravity", "cursor"];

/// The logo key of the coding agent a roster pilot stands for (its id `agent:<provider>`), if it is one.
pub fn provider_logo(m: Mark) -> Option<&'static str> {
    let id = pilot_id(m)?;
    let k = crate::logos::key(id.strip_prefix("agent:")?)?;
    CODING.contains(&k).then_some(k)
}

/// A coding agent's look: its own roster face on its plate (`marks::spec::KNOWN`), in the theme's logo tint.
fn provider_look(m: Mark, t: &Theme) -> Option<(&'static str, crate::marks::MarkSpec, Hsla)> {
    let k = provider_logo(m)?;
    Some((k, drawn_spec(m)?, crate::logos::colour(k, t.mode, t.text1)))
}

/// The provider's real logo at 10 px in the mark's corner, on a ring of `surface`; a mark under 18 px has no room.
fn logo_badge(k: &'static str, size: f32, surface: Hsla, t: &Theme) -> Option<Div> {
    let logo = crate::logos::logo(k, 10., t).filter(|_| size >= 18.)?;
    Some(
        gpui::InteractiveElement::debug_selector(div(), move || format!("mark-logo-{k}"))
            .absolute()
            .right(u(-2.))
            .bottom(u(-2.))
            .size(u(12.))
            .rounded_full()
            .bg(surface)
            .flex()
            .items_center()
            .justify_center()
            .child(logo.flex_none().size(u(10.))),
    )
}

/// A pilot's live state (#388, marks::State: idle, thinking, searching, reading, writing,
/// working, waiting, error, done).
pub use crate::marks::State as MarkState;

impl Mark {
    /// The marks lane's preset id ("researcher").
    pub fn preset_id(self) -> Option<&'static str> {
        match self {
            Mark::Lead => Some("researcher"),
            Mark::Scout => Some("scout"),
            Mark::Shipper => Some("atlas"),
            Mark::Reviewer => Some("iris"),
            Mark::Pilot(_) => None,
        }
    }

    pub fn of_preset(id: &str) -> Option<Mark> {
        [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer].into_iter().find(|m| m.preset_id() == Some(id))
    }
}

/// A Pilot's bot mark showing `state`'s mood live (bm3): the one function screens read a mark
/// through when the state matters (sidebar DM rows, DM headers, thinking rows). `surface` stays in
/// the signature: a bot paints its whole silhouette and needs no fill behind it.
pub fn live_mark(m: Mark, state: MarkState, size: f32, surface: Hsla, _window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.global::<Theme>();
    let inner = pilot_face_in(size);
    if let Some((k, spec, ink)) = provider_look(m, t) {
        let face = face_tile(crate::marks::paint::bot_face(&spec, inner, state, ink, surface), size, ink, surface, t).children(logo_badge(k, size, surface, t));
        return with_tip(m, size, face).into_any_element();
    }
    match look(m, t) {
        (Some(spec), ink) => with_tip(m, size, face_tile(crate::marks::paint::bot_face(&spec, inner, state, ink, surface), size, ink, surface, t)).into_any_element(),
        _ => face_tile(mark(m, inner, t).into_any_element(), size, t.text3, surface, t).into_any_element(),
    }
}

/// A Pilot's face in a list row at Default text (walk 23:21: "Make the Pilot face fill the two-line row (about 32 px at
/// Default text, scaling with text size), same size in every list that shows a Pilot").
pub const LIST_FACE: f32 = 32.0;

/// The face a Pilot wears in a list row `row_h` tall: [`LIST_FACE`] scaled with the text, held inside its row with
/// air above and below, so the row drives the face (a one-line row wears a smaller one).
pub fn list_face(row_h: f32) -> f32 {
    (LIST_FACE * crate::typeface::text_scale()).min(row_h - 8.0).round()
}

/// A Pilot's face that fills its `face` box (no inset share), moving while it works, its tip under the pointer: the
/// list rows' face ([`list_face`]), held on its square in every state ([`crate::marks::paint::bot_face_held`]).
pub fn live_face(m: Mark, state: MarkState, face: f32, surface: Hsla, _window: &mut Window, cx: &App) -> AnyElement {
    let t = cx.global::<Theme>();
    if let Some((k, spec, ink)) = provider_look(m, t) {
        let tile = face_tile(crate::marks::paint::bot_face_held(&spec, face, state, ink, surface), face, ink, surface, t).children(logo_badge(k, face, surface, t));
        return with_tip(m, face, tile).into_any_element();
    }
    match look(m, t) {
        (Some(spec), ink) => with_tip(m, face, face_tile(crate::marks::paint::bot_face_held(&spec, face, state, ink, surface), face, ink, surface, t)).into_any_element(),
        _ => face_tile(mark(m, face, t).into_any_element(), face, t.text3, surface, t).into_any_element(),
    }
}

/// The face's size inside a `size` box: the initials disc's share ([`TILE_SHARE`]), so a face in a row, a header or
/// Details sits at one size (walk-r2 lane L, owner's third walk, Nov 28: "their icons look way more consistent than
/// ours"). Walk r4 lane S (14): the disc round it went; the mark keeps this size, so it clears the name beside it.
pub fn pilot_face_in(size: f32) -> f32 {
    (size * TILE_SHARE).round().max(14.0)
}

/// A Pilot's face in its `size` box: the engine-drawn mark alone, in the Pilot's own colour (Reason's marks are one
/// shape in each bot's colour, on no disc; walk r4 lane S, 14).
pub fn face_tile(face: AnyElement, size: f32, _ink: Hsla, _surface: Hsla, _t: &Theme) -> Div {
    div().debug_selector(|| "pilot-tile".into()).flex_none().relative().size(u(size)).flex().items_center().justify_center().child(face)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walk Dec 1 (b/06): a coding thread's finished reply, read again off the UI thread, was labelled with another
    /// Pilot ("Assitant" over Devin's words): the roster was per thread, so the worker's `Mark::Pilot(0)` was Devin there
    /// and the person's first Pilot on the UI thread. A mark names the same Pilot on every thread. Control: the two
    /// threads register their Pilots in opposite orders.
    #[test]
    fn a_pilots_mark_names_the_same_pilot_on_every_thread() {
        let spec = crate::marks::MarkSpec::from_seed(7);
        let mine = pilot("walk-assistant", "Assitant", spec);
        let theirs = std::thread::spawn(move || {
            let devin = pilot("walk-devin", "Devin", spec);
            let _ = pilot("walk-assistant", "Assitant", spec);
            devin
        })
        .join()
        .unwrap();
        assert_eq!(mine.name(), "Assitant", "control");
        assert_eq!(theirs.name(), "Devin", "the worker's mark reads Devin here too");
        assert_eq!(pilot_id(theirs).as_deref(), Some("walk-devin"));
    }

    /// C5 (Nov 22): a Pilot's face says who it is under the pointer, so a body never has to explain itself: its name
    /// and, for a house Pilot, what it does. Control: a Pilot with no house role says its name alone.
    #[test]
    fn a_pilots_tip_is_its_name_and_what_it_does() {
        assert_eq!(tip(Mark::Reviewer).as_ref(), "Reviewer | Reviews the work");
        let spec = crate::marks::preset("iris").unwrap().spec;
        assert_eq!(tip(pilot("reviewer", "Devin Bo", spec.clone())).as_ref(), "Devin Bo | Reviews the work", "a hired Reviewer keeps the role");
        assert_eq!(tip(pilot("wren", "Wren", spec)).as_ref(), "Wren", "a Pilot with no house role says its name");
    }

    /// A surface that only shows a Pilot (Memory's note rows) finds the mark the sidebar drew for it, and draws none
    /// of its own: an id no surface drew is not in the roster, and the lookup leaves the roster as it was.
    #[test]
    fn a_drawn_pilot_is_found_by_id_and_an_undrawn_one_is_not() {
        let spec = crate::marks::preset("iris").unwrap().spec;
        let m = pilot("mem-lookup-scout", "Scout", spec);
        assert_eq!(known_pilot("mem-lookup-scout"), Some(m), "the sidebar's mark");
        assert_eq!(known_pilot("mem-lookup-nobody"), None, "never drawn");
        assert_eq!(known_pilot("mem-lookup-nobody"), None, "and the lookup did not add it");
    }

    /// Round 2 brief: "more colours (at least 16)". Every offered colour inks a mark as its own swatch, so no two
    /// draw alike; a colour outside the offer (blue) falls back to the seed's swatch.
    #[test]
    fn every_offered_colour_inks_as_itself() {
        let t = Theme::light();
        let spec = crate::marks::preset("iris").unwrap().spec;
        let mut inks = std::collections::BTreeSet::new();
        for c in crate::marks::OFFERED_COLOURS {
            let ink = spec_ink(&spec.colour(c), &t);
            assert_eq!(ink, gpui::rgb(crate::marks::palette::swatch(c).ink(t.mode)).into(), "colour {c} inks as itself");
            inks.insert(format!("{ink:?}"));
        }
        assert_eq!(inks.len(), crate::marks::OFFERED_COLOURS.len(), "every offered colour draws a distinct ink");
        let plain = crate::marks::MarkSpec { colour: None, ..spec };
        assert_eq!(spec_ink(&spec.colour(4), &t), spec_ink(&plain, &t), "blue is not offered: the seed's swatch inks");
    }

    struct Face;
    impl gpui::Render for Face {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let t = cx.global::<Theme>().clone();
            div().size_full().child(div().absolute().left(u(100.)).top(u(100.)).child(mark(Mark::Reviewer, 18., &t)))
        }
    }

    /// The tip shows on the 18 px face itself (where the Reviewer read as "!"), after the kit's tooltip delay.
    #[gpui::test]
    fn hovering_a_pilots_face_shows_its_tip(cx: &mut gpui::TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, vcx) = cx.add_window_view(|_, _| Face);
        vcx.run_until_parked();
        let face = vcx.debug_bounds("pilot-tip:Reviewer | Reviews the work").expect("the face carries its tip");
        assert!(vcx.debug_bounds("tooltip-Reviewer | Reviews the work").is_none(), "no tip before the pointer is there");
        vcx.simulate_mouse_move(face.center(), None, gpui::Modifiers::none());
        vcx.executor().advance_clock(std::time::Duration::from_secs(2));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.refresh());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tooltip-Reviewer | Reviews the work").is_some(), "the tip shows under the pointer");
    }

    /// A live face sits on its row with no disc behind it, so its mark is painted against the row's own surface: a
    /// shape's badge disc and, in the dark theme, its eyes are that surface, never a tint of the ink that no tile draws
    /// any more (it showed as an off-colour bite behind the thinking dots). Read without whitespace, as below.
    #[test]
    fn a_live_face_paints_against_its_rows_own_surface() {
        let src: String = include_str!("icons.rs").split_whitespace().collect();
        let body = |f: &str| src.split(&format!("pubfn{f}(")).nth(1).and_then(|s| s.split("pubfn").next()).unwrap_or_default().to_string();
        // Contract change (owner, relayed Nov 29: "Scout's z badge shouldn't move its centre"): the list rows' face is
        // the held one, on its square in every state, so live_face calls bot_face_held.
        for (f, face) in [("live_mark", "bot_face("), ("live_face", "bot_face_held(")] {
            let b = body(f);
            assert_eq!(b.matches(face).count(), 2, "{f} draws the face in both its arms");
            assert_eq!(b.matches("ink,surface)").count(), 2, "{f} paints the face on the row's surface");
        }
        let planted = "bot_face(&spec,face,state,ink,wash(ink,surface,t))";
        assert_eq!(planted.matches("ink,surface)").count(), 0, "control: a face painted on a wash is caught");
    }

    /// Owner (Nov 15 night): tools wear painted tiles, one family per kind of tool, each family its own paint; work
    /// rows and the @ list draw them, and a Pilot in the @ list is its bare mark, never a tile.
    #[test]
    fn tools_wear_painted_tiles_by_family_and_pilots_never_do() {
        let families = ["globe", "table", "terminal", "file", "cursor", "plug", "clock", "mail", "sparkle"];
        let paints: std::collections::HashSet<_> = families.iter().map(|g| tool_paint(g)).collect();
        assert_eq!(paints.len(), families.len(), "each family paints its own tile");
        assert_eq!(tool_paint("search"), tool_paint("globe"), "web search is the web family");
        assert_eq!(tool_paint("nope"), tool_paint("unknown"), "an unknown glyph takes the plain tile");
        let composer = include_str!("controls/composer.rs");
        assert!(composer.contains("tool_tile(g,") && !composer.contains("pilot_tile(*mk, MENTION_FACE"), "the @ list tiles tools, not Pilots");
        // Read without whitespace: rustfmt may break the call over lines (ae2cb4683 did), which is the same call.
        let steps: String = include_str!("../../scenes/src/chat/items.rs").split_whitespace().collect();
        // Contract change (Good Company BRAND.md 9 and 16): a step is a plain 16 px icon, never a tile or a box.
        assert!(steps.contains("icon(s.glyph,STEP_GLYPH") && !steps.contains("tool_tile(s.glyph"), "a run's step is a plain icon, no tile");
    }

    /// T61 (owner, Nov 6: "give claude code, codex, antigravity, cursor their own pilot with their logos and the lines
    /// that think and move"): each coding agent's mark is the bar mark with its real logo at 10 px, and Working moves.
    #[gpui::test]
    fn a_coding_agent_draws_its_bar_mark_with_its_logo_and_working_moves(cx: &mut gpui::TestAppContext) {
        let spec = crate::marks::MarkSpec::from_seed(7);
        let codex = pilot("agent:codex", "Codex", spec);
        assert_eq!(provider_logo(codex), Some("codex"));
        for (a, k) in [("claude", "claude"), ("antigravity", "antigravity"), ("cursor", "cursor")] {
            assert_eq!(provider_logo(pilot(&format!("agent:{a}"), a, spec)), Some(k), "{a}");
        }
        assert_eq!(provider_logo(pilot("mate:ada", "Ada", spec)), None, "a person's Pilot keeps its own look");
        let drawn = drawn_spec(codex).expect("a roster pilot has a look");
        assert_eq!((crate::marks::spec::look_of(&drawn).name, drawn.rest_deg()), ("Heavy", 7.0), "Codex draws its own bare design at +7");
        assert_eq!(provider_look(codex, &Theme::light()).map(|l| l.1), Some(drawn), "Codex draws its own look, not the Lead's");
        let step = crate::marks::spec::REST_STEPS[(crate::marks::palette::hash("mate:ada") % 5) as usize];
        assert_ne!(step, 0.0, "the control: the id's step must differ from a raw spec's");
        let ada = drawn_spec(pilot("mate:ada", "Ada", spec)).unwrap();
        assert_eq!(ada.rest_deg(), step, "a person's Pilot leans by its id");
        let restyled = drawn_spec(pilot("mate:ada", "Ada", crate::marks::MarkSpec::from_seed(8))).unwrap();
        assert_eq!((restyled.rest_deg(), restyled.phase_ms()), (step, ada.phase_ms()), "a restyled Pilot keeps its lean and phase");
        set_custom(Mark::Scout, Some(crate::marks::MarkSpec::from_seed(3)));
        let scout = drawn_spec(Mark::Scout).unwrap();
        set_custom(Mark::Scout, None);
        let preset = crate::marks::preset("scout").unwrap().spec;
        assert_eq!((scout.rest_deg(), scout.phase_ms()), (25.0, preset.phase_ms()), "a restyled Scout keeps its +25 and its phase");
        assert!(crate::assets::exists(&crate::logos::file("codex")), "the real Codex logo, not a redraw");
        let rig = crate::marks::preset("researcher").unwrap().spec.rig();
        assert!(MarkState::Working.animates());
        assert_ne!(crate::marks::pose(&rig, MarkState::Working, 0., false), crate::marks::pose(&rig, MarkState::Working, 450., false), "Working moves");
        struct Face(Mark);
        impl gpui::Render for Face {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                div().p(u(20.)).child(mark(self.0, 32., cx.global::<Theme>()))
            }
        }
        cx.update(crate::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Face(codex));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let logo = cx.debug_bounds("mark-logo-codex").expect("the Codex logo sits in the mark's corner");
        assert_eq!(f32::from(logo.size.width), 12.0, "a 10 px logo on its 1 px ring");
    }

    #[test]
    fn catalogue_resolves_to_the_lanes_icons() {
        let missing: Vec<&str> = CATALOGUE.iter().copied().filter(|n| path(n).is_none()).collect();
        assert!(missing.is_empty(), "the icon lane draws all 43: {missing:?}");
        assert_eq!(path("file"), Some("icons/file-text.svg"), "app names alias the lane's");
        assert_eq!(path("laptop"), Some("icons/laptop.svg"), "stand-ins resolve");
        assert_eq!(path("no-such-icon"), None);
        // T346 (owner, Nov 8): the default cube glyph is gone — no surface can draw it as a stand-in;
        // the 001 grid #4 box survives only as the deliberate `sandbox` glyph.
        assert_eq!(path("cube"), None);
        assert_eq!(path("sandbox"), Some("icons/sandbox.svg"));
        assert_eq!(path_at("sandbox", 14.), Some("icons/sandbox.14.svg"), "the sharp 14 px master");
        assert_eq!(path("x"), Some("icons/x.svg"), "the close glyph is not the X logo");
        assert_eq!(path("calendar"), Some("icons/calendar.svg"), "the line icon is not the Calendar logo");
        // Contract change (owner, Nov 5): vendors draw their real logos, not the monochrome redraws.
        for (alias, file) in [("claude", "logo-claude"), ("grok", "logo-grok"), ("cursor", "logo-cursor"), ("github", "logo-github"), ("brand-notion", "logo-notion"), ("provider-anthropic", "logo-claude"), ("device-iphone", "phone"), ("device-cloud", "cloud"), ("device-mac-mini", "mac-mini")] {
            assert_eq!(path(alias), Some(format!("icons/{file}.svg")).as_deref(), "{alias} draws its own mark, not a stand-in");
        }
        assert_eq!(path_at("x", 12.), Some("icons/x.12.svg"), "sharp 12 px master");
        assert_eq!(path_at("x", 16.), Some("icons/x.svg"));
        // Contract change (walk r2 F9): with no hand cut, 12 px is the master's made `.12` cut (its 1 px line), not the
        // master as drawn.
        assert_eq!(path_at("search", 12.), Some("icons/search.12.svg"), "no hand cut: the master's made 12");
        assert_eq!(path_at("search", 16.), Some("icons/search.svg"));
        assert_eq!(path_at("goal", 14.), Some("icons/goal.14.svg"));
        assert_eq!(path_at("pilots", 14.), Some("icons/pilots.14.svg"), "the Pilots icon has its sharp 14 px master");
        for p in crate::assets::all() {
            assert!(crate::assets::exists(p), "{p}");
        }
    }

    /// Owner, Nov 17 ("rework every single icon we have using huge icons"): the line set is Hugeicons' free set (MIT,
    /// `@hugeicons/core-free-icons` 4.4.0) on the kit's grids: the master on the nav's 20 grid, the sharp 14 and 12
    /// cuts on their own; the tools, wrench, bulb, clock and brain glyphs (once hand-drawn masters) are among them.
    #[test]
    fn the_line_set_is_hugeicons_on_the_kit_grids() {
        use gpui::AssetSource;
        let load = |p: &str| String::from_utf8(crate::assets::Assets.load(p).unwrap().unwrap().to_vec()).unwrap();
        let head = |s: &str| s[..s.find('>').unwrap()].to_string();
        for name in ["tools", "wrench", "lightbulb", "clock", "brain", "plug", "key", "folder", "home", "bell"] {
            let base = load(&format!("icons/{name}.svg"));
            assert!(head(&base).contains("viewBox=\"0 0 20 20\"") && head(&base).contains("stroke-width=\"1.25\""), "{name}: on the 20 grid at the family stroke");
            if let Some(p) = path_at(name, 14.).filter(|p| p.ends_with(".14.svg")) {
                assert!(head(&load(p)).contains("viewBox=\"0 0 14 14\""), "{p}: its own 14 grid");
            }
        }
        assert!(load("icons/clock.svg").contains("cx=\"10\" cy=\"10\""), "the clock's face on the grid centre");
    }

    /// T405 (owner, Nov 8) drew Mission Control as one telemetry line; owner, Nov 17: "we see how thin that is", and it
    /// became Hugeicons' dashboard. Contract change (Nov 19): the brand book's icons.json (Nov 18) names Hugeicons'
    /// kanban for it, as rule 11 says Mission Control is a board of tickets: a closed frame with its three lanes,
    /// strokes only, on the shared grid at the family stroke. Still a closed shape, never one thin line.
    #[test]
    fn mission_control_is_the_brands_board_glyph() {
        use gpui::AssetSource;
        let s = String::from_utf8(crate::assets::Assets.load("icons/mission-control.svg").unwrap().unwrap().to_vec()).unwrap();
        assert_eq!(s.matches("<path").count(), 2, "{s}: the board's frame and its lanes, not one line");
        assert!(s.contains('Z') && s.matches('V').count() >= 3, "{s}: a closed frame, and three lanes of different lengths");
        assert!(s.contains("viewBox=\"0 0 20 20\"") && s.contains("stroke-width=\"1.25\""), "{s}: on the 20 grid at the family stroke");
        assert!(!s.contains("fill=\"currentColor\""), "{s}: strokes only, no filled shapes");
        assert!(!s.contains("<circle"), "{s}: no ring, no dot");
    }

    /// T405: the glyph holds wherever it is drawn: the rail's 18, a pinned row's 16, the empty state's 24 and everything
    /// between. Rasterised by the same `SvgRenderer` GPUI uses: at 1x and at the 2x the app draws, the ink stays inside
    /// the box with room to spare (nothing clipped).
    #[test]
    fn mission_control_renders_clean_from_12_to_32() {
        use gpui::{AssetSource, DevicePixels, Size, SvgSize};
        use std::sync::Arc;
        let bytes = crate::assets::Assets.load("icons/mission-control.svg").unwrap().unwrap();
        let renderer = gpui::SvgRenderer::new(Arc::new(()));
        let svg = renderer.parse_svg(&bytes).unwrap();
        let raster = |side: usize| {
            let want = Size::new(DevicePixels(side as i32), DevicePixels(side as i32));
            let img = renderer.render_parsed(&svg, SvgSize::ExactSize(want)).unwrap();
            assert_eq!(img.size(0), want, "{side}: the render is the asked size");
            let bgra = img.as_bytes(0).unwrap();
            assert_eq!(bgra.len(), side * side * 4, "{side}: BGRA");
            bgra.to_vec()
        };
        let ink_box = |bgra: &[u8], side: usize| {
            let (mut x0, mut y0, mut x1, mut y1) = (side, side, 0usize, 0usize);
            for y in 0..side {
                for x in 0..side {
                    if bgra[(y * side + x) * 4 + 3] > 0 {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x);
                        y1 = y1.max(y);
                    }
                }
            }
            (x0, y0, x1, y1)
        };
        for px in [12usize, 16, 20, 24, 32] {
            let (x0, y0, x1, y1) = ink_box(&raster(px), px);
            assert!(x1 > x0 && y1 > y0, "{px}px 1x: something is drawn");
            // The panels keep Hugeicons' 2.5 margin on the 20 grid: at a 12 px 1x box that is a pixel and a bit, so the
            // anti-aliasing reaches the first pixel without any clipping; the edge rule holds from 16 up, and at the 2x the
            // app draws, at every size.
            if px >= 16 {
                assert!(x0 >= 1 && y0 >= 1 && x1 + 1 < px && y1 + 1 < px, "{px}px 1x: ink {x0},{y0}..{x1},{y1} must not touch the edge");
            }
            let side = px * 2;
            let (x0, y0, x1, y1) = ink_box(&raster(side), side);
            assert!(x0 >= 2 && y0 >= 2 && x1 + 2 < side && y1 + 2 < side, "{px}px 2x: ink {x0},{y0}..{x1},{y1} must not touch the edge");
        }
    }

    /// A5 (owner, Nov 16): Home and the sidebar/header set are redrawn on one 20 grid — same glyphs, Nucleo
    /// outline proportions (1.25 on 20 is the 1.5-on-24 ratio) — so the rail's 18 px glyphs and the header's
    /// 10 px chevrons all come from one master. The small .12/.14 cuts keep their own grids.
    #[test]
    fn the_sidebar_and_header_set_sits_on_the_20_grid() {
        use gpui::AssetSource;
        for p in [
            "icons/home.svg",
            "icons/plus.svg",
            "icons/bell.svg",
            "icons/mission-control.svg",
            "icons/search.svg",
            "icons/settings.svg",
            "icons/chevron-down.svg",
            "icons/chevron-up.svg",
            "icons/chevron-left.svg",
            "icons/chevron-right.svg",
            "icons/pencil.svg",
            "icons/sandbox.svg",
            "icons/pin.svg",
        ] {
            let body = crate::assets::Assets.load(p).unwrap().unwrap();
            let s = std::str::from_utf8(&body).unwrap();
            let head = &s[..s.find('>').unwrap()];
            assert!(head.contains("viewBox=\"0 0 20 20\""), "{p}: the sidebar/header set is drawn on the 20 grid");
            assert!(head.contains("stroke-width=\"1.25\""), "{p}: the hairline family weight");
            assert!(head.contains("stroke-linecap=\"round\"") && head.contains("stroke-linejoin=\"round\""), "{p}: round caps and joins");
            assert!(head.contains("fill=\"none\""), "{p}: a line icon");
        }
    }

    /// A5 sheet tooling: `cargo test -p nova-kit icons::tests::dump_sidebar_header_sheet -- --ignored`
    /// writes `/tmp/a5-icons-light.ppm` and `/tmp/a5-icons-dark.ppm` — the sidebar/header set rasterised by
    /// the app's own `SvgRenderer` at 16/20/24 css (the 2x buffers GPUI draws) in text2 ink on the sidebar
    /// ground, each icon also nearest-neighbour magnified. `sips -s format png` turns a PPM into a PNG.
    #[test]
    #[ignore = "writes /tmp/a5-icons-*.ppm: contact-sheet tooling, not a gate"]
    fn dump_sidebar_header_sheet() {
        use gpui::{AssetSource, DevicePixels, Size, SvgSize};
        use std::sync::Arc;
        let names = [
            "home", "plus", "bell", "mission-control", "search", "settings", "chevron-down", "chevron-up", "chevron-left",
            "chevron-right", "pencil", "sandbox", "pin",
        ];
        let renderer = gpui::SvgRenderer::new(Arc::new(()));
        let raster = |name: &str, css: usize| {
            let bytes = crate::assets::Assets.load(&format!("icons/{name}.svg")).unwrap().unwrap();
            let svg = renderer.parse_svg(&bytes).unwrap();
            let side = css * 2;
            let want = Size::new(DevicePixels(side as i32), DevicePixels(side as i32));
            let img = renderer.render_parsed(&svg, SvgSize::ExactSize(want)).unwrap();
            let bgra = img.as_bytes(0).unwrap();
            (0..side * side).map(|i| bgra[i * 4 + 3]).collect::<Vec<u8>>()
        };
        const LABEL_W: usize = 168;
        const ROW_H: usize = 92;
        const COLS: [(usize, usize); 5] = [(16, 56), (20, 56), (24, 64), (20, 96), (16, 80)]; // (css or mag source, col px)
        fn stamp(px: &mut [u8], w: usize, h: usize, a: &[u8], side: usize, x0: usize, y0: usize, ink: [u8; 3], bg: [u8; 3]) {
            for y in 0..side.min(h - y0) {
                for x in 0..side.min(w - x0) {
                    let al = a[y * side + x] as u32;
                    if al == 0 {
                        continue;
                    }
                    let p = ((y0 + y) * w + x0 + x) * 3;
                    for ch in 0..3 {
                        px[p + ch] = ((ink[ch] as u32 * al + bg[ch] as u32 * (255 - al)) / 255) as u8;
                    }
                }
            }
        }
        let sheet = |bg: u32, ink: u32, out: &str| {
            let w = LABEL_W + COLS.iter().map(|(_, c)| c).sum::<usize>() + 24;
            let h = 24 + ROW_H * names.len() + 24;
            let mut px = vec![0u8; w * h * 3];
            let bgc = [(bg >> 16) as u8, (bg >> 8) as u8, bg as u8];
            for c in px.chunks_exact_mut(3) {
                c.copy_from_slice(&bgc);
            }
            let inkc = [(ink >> 16) as u8, (ink >> 8) as u8, ink as u8];
            for (r, name) in names.iter().enumerate() {
                // Alternating rows shade 4% toward the ink so the grid stays readable without drawn labels.
                if r % 2 == 1 {
                    for y in (24 + r * ROW_H)..(24 + (r + 1) * ROW_H).min(h) {
                        for x in 0..w {
                            let p = (y * w + x) * 3;
                            for ch in 0..3 {
                                px[p + ch] = ((inkc[ch] as u32 * 12 + px[p + ch] as u32 * 244) / 255) as u8;
                            }
                        }
                    }
                }
                let y0 = 24 + r * ROW_H + (ROW_H - 48) / 2;
                let mut x = LABEL_W;
                for &(css, cw) in &COLS[..3] {
                    let side = css * 2;
                    stamp(&mut px, w, h, &raster(name, css), side, x + (cw - side) / 2, y0 + (48 - side) / 2, inkc, bgc);
                    x += cw;
                }
                for &(css, cw) in &COLS[3..] {
                    let (a, side) = (raster(name, css), css * 2);
                    let mag = css * 4;
                    let mut m = vec![0u8; mag * mag];
                    for y in 0..mag {
                        for x in 0..mag {
                            m[y * mag + x] = a[y / 2 * side + x / 2];
                        }
                    }
                    stamp(&mut px, w, h, &m, mag, x + (cw - mag) / 2, 24 + r * ROW_H + (ROW_H - mag) / 2, inkc, bgc);
                    x += cw;
                }
            }
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            ppm.extend_from_slice(&px);
            std::fs::write(out, ppm).unwrap();
        };
        sheet(0xfcfcfc, 0x6b6b6b, "/tmp/a5-icons-light.ppm");
        sheet(0x141414, 0x8e8e8e, "/tmp/a5-icons-dark.ppm");
    }

    #[test]
    fn line_icons_keep_one_stroke_weight_per_size() {
        use gpui::AssetSource;
        let mut checked = 0;
        for p in crate::assets::all().filter(|p| p.starts_with("icons/")) {
            let body = crate::assets::Assets.load(p).unwrap().unwrap();
            let s = std::str::from_utf8(&body).unwrap();
            assert!(!s.contains("var("), "{p}: usvg renders var() black");
            // Line icons only (a filled mark may soften its corners with a hairline stroke).
            let head = &s[..s.find('>').unwrap()];
            if !head.contains("fill=\"none\"") {
                continue;
            }
            // T360: the Grok-grade rules hold across the set — round caps and joins on every line icon.
            assert!(head.contains("stroke-linecap=\"round\"") && head.contains("stroke-linejoin=\"round\""), "{p}: round caps and joins");
            // Owner, Nov 16 (Reason's finer lines): the family draws the hairline weight Mission Control set (1.25);
            // the sidebar/header masters sit on one 20 grid, the rest keep their 16 masters; the 12 px cuts keep 1.
            // Review 12: the chat box's four `.box` cuts draw at 1.5, and no other icon has one.
            if p.ends_with(".box.svg") {
                let base = p.trim_start_matches("icons/").trim_end_matches(".box.svg");
                assert!(BOX_ICONS.contains(&base), "{p}: only the chat box's glyphs take the 1.5 cut");
            }
            let want = if p.ends_with(".12.svg") { "1" } else if p.ends_with(".box.svg") { "1.5" } else { "1.25" };
            for w in s.split("stroke-width=\"").skip(1).map(|r| &r[..r.find('"').unwrap()]) {
                assert_eq!(w, want, "{p}: stroke {w}, the family draws {want} at this size");
                checked += 1;
            }
        }
        assert!(checked > 150, "only {checked} strokes read");
    }

    #[test]
    fn pass_and_fail_marks_are_quiet() {
        let t = Theme::dark();
        assert_eq!(tick_colour(true, &t), t.text3, "a pass is muted text, not green");
        assert_eq!(tick_colour(false, &t), t.bad_text, "a fail is the soft error text, not the red fill");
        // No text glyph check marks anywhere in the app's sources (they draw heavy in the mono face).
        // Built from code points, so this file does not trip the font coverage scan itself.
        let marks: Vec<char> = [0x2713u32, 0x2714, 0x2717, 0x2718].iter().filter_map(|c| char::from_u32(*c)).collect();
        let heavy = |s: &str| marks.iter().any(|m| s.contains(*m) || s.contains(&format!("{}u{{{:x}}}", '\\', *m as u32)));
        assert!(heavy(&format!("label(\"{}\")", marks[0])) && heavy(&format!("label(\"{}u{{{:x}}}\")", '\\', 0x2717)), "the scan finds a planted glyph");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = 0;
        let mut stack: Vec<std::path::PathBuf> = ["kit/src", "shell/src", "scenes/src", "surfaces/src"].iter().map(|d| root.join(d)).collect();
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("icons.rs") {
                    files += 1;
                    assert!(!heavy(&std::fs::read_to_string(&p).unwrap()), "{}: a text check or cross glyph", p.display());
                }
            }
        }
        assert!(files > 50, "scanned only {files} files");
    }

    /// Walk r2 F9 (owner, Nov 27: 16 px and 12 px icons draw with visibly different weights). A 20 grid master at
    /// 1.25 renders a 1 px line at 16 px, and so does a hand `.12` cut; a master drawn at 12 with no cut rendered
    /// 0.75. Every icon the code draws at 12 (read from the sources, not listed here) renders the 16's 1 px line.
    #[test]
    fn every_icon_drawn_at_12_renders_the_16s_line() {
        use gpui::AssetSource;
        let line = |p: &str, size: f32| -> Option<Vec<f32>> {
            let body = crate::assets::Assets.load(p).unwrap().unwrap();
            let s = std::str::from_utf8(&body).unwrap();
            let head = &s[..s.find('>').unwrap()];
            if !head.contains("fill=\"none\"") {
                return None;
            }
            let vb: f32 = head.split("viewBox=\"").nth(1)?.split_whitespace().nth(2)?.parse().ok()?;
            Some(s.split("stroke-width=\"").skip(1).map(|r| r[..r.find('"').unwrap()].parse::<f32>().unwrap() * size / vb).collect())
        };
        // Control: the 16's own line.
        assert_eq!(line(path_at("search", 16.).unwrap(), 16.), Some(vec![1.0]), "a 20 grid master at 16 is a 1 px line");
        let drawn_at_12 = |src: &str| -> Vec<String> {
            src.split("icon(\"").skip(1).filter_map(|r| {
                let (name, rest) = r.split_once('"')?;
                let rest = rest.trim_start().strip_prefix(',')?.trim_start();
                (rest.starts_with("12.") || rest.starts_with("12,") || rest.starts_with("12)")).then(|| name.to_string())
            }).collect()
        };
        assert_eq!(drawn_at_12("x(icon(\"planted\", 12., c)); icon(\"big\", 16., c)"), ["planted"], "the scan finds a planted call");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut names = std::collections::BTreeSet::new();
        let mut stack: Vec<std::path::PathBuf> = ["kit/src", "shell/src", "scenes/src", "surfaces/src"].iter().map(|d| root.join(d)).collect();
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("icons.rs") {
                    names.extend(drawn_at_12(&std::fs::read_to_string(&p).unwrap()));
                }
            }
        }
        assert!(names.len() > 20, "read only {} icons drawn at 12", names.len());
        let mut off = Vec::new();
        for n in &names {
            let Some(p) = path_at(n, 12.) else { continue };
            for w in line(p, 12.).unwrap_or_default() {
                if (w - 1.0).abs() > 0.02 {
                    off.push(format!("{n} ({p}): {w:.2} px"));
                }
            }
        }
        assert!(off.is_empty(), "drawn at 12, these render another line than the 16's 1 px: {off:?}");
    }
}
