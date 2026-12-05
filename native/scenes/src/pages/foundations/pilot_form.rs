//! "Make it yours": the one form a Pilot is made with. New Pilot draws it whole, its name beside its face, its look,
//! its colour, its access and its model, after shadcn/ui's form items: a small label over each control; the first run
//! asks its look and model one step at a time, centred. The caller holds the answers and the looks it offers; the form
//! draws them and hands each change back.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, ElementId, Entity, Focusable, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, choice_pill, TextField, CHOICE_GAP};
use nova_kit::icons::icon;
use nova_kit::marks::MarkSpec;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, radius, sp_2, sp_3, sp_4, sp_6, sp_8};
use nova_kit::{u, ActiveTheme};

/// The colours a Pilot may wear, in the order they are offered. The one place the form reads the palette: lane M2's
/// shared list replaces this one line.
pub fn palette() -> &'static [usize] {
    &nova_kit::marks::OFFERED_COLOURS
}

/// The most tiles or dots in a row; more make even rows (12 is six and six, never a long row and a short one).
const ROW_MAX: usize = 9;
/// A text field as tall as a choice pill.
pub const FIELD_H: f32 = nova_kit::controls::CHOICE_H;
/// The Pilot as it will look, beside its name.
const FACE: f32 = 56.;
/// A look's tile and the mark in it.
const LOOK_TILE: f32 = 48.;
const LOOK_MARK: f32 = 32.;
/// An option's mark.
const GLYPH: f32 = nova_kit::controls::CHOICE_MARK;

/// Draws look `look` in colour `colour`, `size` px on `surface`.
pub type DrawLook = Rc<dyn Fn(usize, usize, f32, Hsla, &App) -> AnyElement>;

/// What the form shows.
pub struct Shape {
    /// Its selectors' first word (`first`, `describe`).
    pub prefix: &'static str,
    pub name: Entity<TextField>,
    /// How many looks it offers, the one worn, and how to draw one.
    pub looks: usize,
    pub look: usize,
    pub draw: DrawLook,
    pub colour: usize,
    /// The access options ([`ACCESS`]: key, name, glyph, what it means), and the one on.
    pub modes: &'static [(&'static str, &'static str, &'static str, &'static str)],
    pub mode: Option<String>,
    /// The agent it runs on, as (id, the name its logo is found by), and its model (none: the agent's default).
    pub agent: Option<(String, String)>,
    pub model: Option<String>,
}

/// Picks an agent and a model.
pub type PickModel = Rc<dyn Fn(String, String, &mut App)>;

/// Picks an access by its key (a core `permission` word).
pub type PickMode = Rc<dyn Fn(&'static str, &mut App)>;
pub type AccessMode = (&'static str, &'static str, &'static str, &'static str);

/// Picks one of a list by its index.
pub type PickIndex = Rc<dyn Fn(usize, &mut App)>;

/// What the form hands back.
pub struct On {
    pub look: PickIndex,
    pub colour: PickIndex,
    pub mode: PickMode,
    /// The agent and model picked in the agent-first picker.
    pub model: PickModel,
}

/// A Pilot's one access choice (full auto): it runs on its agent's own permissions, or it only reads. (the core
/// `permission` word, its name, its glyph, what it means.)
pub const ACCESS: [AccessMode; 2] = [
    ("full_autonomy", crate::pages::settings::data::FULL_ACCESS_WORD, "zap", "Runs on its agent's own permissions."),
    ("read_only", crate::pages::settings::data::READ_ONLY_WORD, "eye", "Reads and answers; changes nothing."),
];

/// The access a new Pilot starts on, set in this one place: Read only when that was chosen for new Pilots, else Full
/// access (an old Auto or Ask first choice included: nothing asks now).
pub fn starting_access(chosen: Option<&nova_data::sequence_core::pilots::PilotDefaults>) -> &'static str {
    use nova_data::sequence_core::pilots::Permission;
    let read_only = chosen.and_then(|d| d.permission).is_some_and(|p| p == Permission::ReadOnly);
    ACCESS[usize::from(read_only)].0
}

/// `n` items in even rows of at most [`ROW_MAX`]: how many go in each row.
pub fn per_row(n: usize) -> usize {
    let rows = n.div_ceil(ROW_MAX).max(1);
    n.div_ceil(rows).max(1)
}

/// How many of `n` items, each `item` wide with `gap` between, go in a row `width` wide: all of them when they fit,
/// else even rows of as many as fit.
pub fn per_row_in(n: usize, item: f32, gap: f32, width: f32) -> usize {
    let fit = (((width + gap) / (item + gap)).floor() as usize).max(1);
    if n <= fit { n.max(1) } else { n.div_ceil(n.div_ceil(fit)) }
}

/// A labelled part, as shadcn's form item: its label over the control.
pub fn part(name: &'static str, body: impl IntoElement, t: &nova_kit::Theme) -> gpui::Div {
    div().flex().flex_col().gap(u(sp_3)).child(label(name, Role::SECONDARY, t.text2)).child(body)
}

/// A text field in the form's frame: as tall as a choice, the input's own fill and hairline; a click anywhere on it
/// focuses it.
pub fn framed(sel: impl Into<SharedString>, f: Entity<TextField>, cx: &App) -> gpui::Stateful<gpui::Div> {
    let t = cx.theme();
    let sel: SharedString = sel.into();
    let focus = f.focus_handle(cx);
    let id = sel.clone();
    div()
        .id(ElementId::Name(id))
        .debug_selector(move || sel.to_string())
        .w_full()
        .h(u(FIELD_H))
        .px(u(sp_6))
        .flex()
        .items_center()
        .rounded(u(radius::GROUP))
        .border(hair(1.))
        .border_color(t.border_input)
        .bg(t.input_bg)
        .cursor_text()
        .on_click(move |_, w, cx| w.focus(&focus, cx))
        .child(f)
}

/// The form: name and face, look, colour, access, model.
pub fn form(s: Shape, on: On, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let p = s.prefix;
    let name = div().flex().items_end().gap(u(sp_6)).child(face_tile(&s, cx)).child(div().flex_1().min_w_0().child(part("Name", name_field(&s, cx), &t)));
    let looks = look_tiles(&s, &on, None, window, cx);
    let colours = colour_dots(&s, &on, None, window, cx);
    let access = access_pills(p, s.modes, s.mode.as_deref(), on.mode.clone(), false, window, cx);
    let model = model_select(p, s.agent.clone(), s.model.clone(), None, on.model.clone(), window, cx);
    div()
        .debug_selector(move || format!("{p}-form"))
        .flex()
        .flex_col()
        .gap(u(sp_8))
        .child(name)
        .child(part("Look", looks, &t))
        .child(part("Colour", colours, &t))
        .child(part("Access", access, &t))
        .child(part("Model", model, &t))
        .into_any_element()
}

/// The Pilot as it will look, in its tile (`{p}-face-tile`).
pub fn face_tile(s: &Shape, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let p = s.prefix;
    let face = (s.draw)(s.look, s.colour, FACE, t.sidebar, cx);
    let tile = div().debug_selector(move || format!("{p}-face-tile")).size_full().rounded(u(radius::GROUP)).bg(t.sidebar).flex().items_center().justify_center().child(face);
    div().debug_selector(move || format!("{p}-face")).flex_none().size(u(FACE + sp_4)).flex().items_center().justify_center().child(tile)
}

/// The Pilot as it will look, bare on the glass it stands on: the first run's preview, in the tile's room.
pub fn bare_face(s: &Shape, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let p = s.prefix;
    let face = (s.draw)(s.look, s.colour, FACE, t.bg, cx);
    div().debug_selector(move || format!("{p}-face")).flex_none().size(u(FACE + sp_4)).flex().items_center().justify_center().child(face)
}

/// Its name, in the form's frame.
pub fn name_field(s: &Shape, cx: &App) -> gpui::Stateful<gpui::Div> {
    framed(format!("{}-pilot-name", s.prefix), s.name.clone(), cx)
}

/// The looks it offers in even rows: the form's, spread across its width; or centred `within` a width, in one row when
/// they fit.
pub fn look_tiles(s: &Shape, on: &On, within: Option<f32>, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let p = s.prefix;
    let mut tiles = vec![];
    for i in 0..s.looks {
        let on_ = i == s.look;
        let id = SharedString::from(format!("{p}-look-{i}"));
        let sel = format!("{id}:{}", if on_ { "on" } else { "off" });
        let ring = nova_kit::controls::focus::KeyRing::new(&ElementId::Name(id.clone()), None, window, cx);
        let surface = if on_ { t.selected } else { t.bg };
        let f = on.look.clone();
        let tile = div()
            .id(ElementId::Name(id))
            .debug_selector(move || sel)
            .flex_none()
            .size(u(LOOK_TILE))
            .rounded(u(radius::INPUT))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(on_, |d| d.bg(t.selected))
            .when(!on_, |d| d.hover(|h| h.bg(t.hover)))
            .on_click(move |_, _, cx| f(i, cx))
            .child((s.draw)(i, s.colour, LOOK_MARK, surface, cx));
        tiles.push(ring.on(tile, radius::INPUT, hair(1.), &t).into_any_element());
    }
    let n = within.map_or_else(|| per_row(s.looks), |w| per_row_in(s.looks, LOOK_TILE, sp_2, w));
    rows(tiles, n, within.is_none(), within.is_some()).debug_selector(move || format!("{p}-looks"))
}

/// The shared palette, each the Pilot editor's own colour dot: the form's even rows packed from the left; or centred
/// `within` a width, in one row when they fit.
pub fn colour_dots(s: &Shape, on: &On, within: Option<f32>, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let p = s.prefix;
    let mut dots = vec![];
    for &c in palette() {
        let on_ = c == s.colour;
        let ink = nova_kit::icons::spec_ink(&MarkSpec::from_seed(0).colour(c), &t);
        let id = format!("{p}-colour-{c}");
        let sel = format!("{id}:{}", if on_ { "on" } else { "off" });
        let ring = nova_kit::controls::focus::KeyRing::new(&ElementId::Name(id.clone().into()), None, window, cx);
        let f = on.colour.clone();
        let dot = crate::pages::settings::marks::colour_dot(id, ink, on_, cx).flex_none().on_click(move |_, _, cx| f(c, cx));
        dots.push(div().flex_none().debug_selector(move || sel).child(ring.on(dot, card::PILL_H / 2., hair(1.), &t)).into_any_element());
    }
    let n = within.map_or_else(|| per_row(palette().len()), |w| per_row_in(palette().len(), card::PILL_H, sp_2, w));
    rows(dots, n, false, within.is_some()).debug_selector(move || format!("{p}-colours"))
}

/// The access choices `modes` offers, the one on, and the one line under them that tells them apart (`centred` under
/// them, or from the left).
pub fn access_pills(p: &'static str, modes: &[AccessMode], mode: Option<&str>, pick: PickMode, centred: bool, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let pills: Vec<_> = modes
        .iter()
        .map(|&(key, word, glyph, _)| {
            let lead = Some(icon(glyph, GLYPH, t.text2).into_any_element());
            let f = pick.clone();
            choice_pill(format!("{p}-mode-{key}"), lead, word, mode == Some(key), move |_, cx| f(key, cx), window, cx)
                .flex_1()
                .flex_basis(gpui::relative(0.))
                .justify_center()
        })
        .collect();
    // The line wraps, never cut; its box holds the longest line unseen so the card keeps one height whichever pill is on.
    let line = |s: &'static str, ink| label(s, Role::SECONDARY, ink).w_full().whitespace_normal().when(centred, |l| l.text_center());
    let what = modes.iter().find(|m| Some(m.0) == mode).map(|m| {
        let longest = modes.iter().map(|m| m.3).max_by_key(|s| s.len()).unwrap_or(m.3);
        div()
            .w_full()
            .relative()
            .child(line(longest, t.text3.opacity(0.)).debug_selector(move || format!("{p}-mode-room")))
            .child(div().absolute().top_0().left_0().w_full().child(line(m.3, t.text3).debug_selector(move || format!("{p}-mode-line"))))
    });
    div().w_full().flex().flex_col().when(centred, |d| d.items_center()).gap(u(sp_3)).child(div().w_full().flex().gap(u(CHOICE_GAP)).children(pills)).children(what)
}

/// Items, `n` to a row: spread across the row (`spread`), else packed with a small gap, from the left or `centred`.
fn rows(items: Vec<AnyElement>, n: usize, spread: bool, centred: bool) -> gpui::Div {
    let mut out = div().w_full().flex().flex_col().gap(u(sp_3));
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let row: Vec<_> = items.by_ref().take(n).collect();
        out = out.child(div().w_full().flex().when(spread, |d| d.justify_between()).when(!spread, |d| d.gap(u(sp_2))).when(centred, |d| d.justify_center()).children(row));
    }
    out
}

/// The model it runs on, as one select (a shadcn Select's trigger): the agent's logo and the model, opening the chat
/// box's agent-first picker, one row per model.
/// `offer`: agents the menu offers besides those signed in (the first run's providers).
pub fn model_select(p: &'static str, agent: Option<(String, String)>, model: Option<String>, offer: Option<Rc<std::collections::BTreeSet<String>>>, pick: PickModel, window: &mut Window, cx: &mut App) -> AnyElement {
    use crate::pages::foundations::{composer::OnPick, model_menu};
    let t = cx.theme().clone();
    let Some((agent, agent_name)) = agent else {
        return label("Sign in to a provider to pick its model.", Role::SECONDARY, t.text3).debug_selector(move || format!("{p}-models-none")).into_any_element();
    };
    let id = model.unwrap_or_else(|| super::first_run::DEFAULT_MODEL.into());
    let word = super::first_run::models(&agent).into_iter().find(|(m, _)| *m == id).map_or(id, |(_, l)| l);
    let logo = nova_kit::logos::logo(&agent_name, GLYPH, &t);
    let shown = crate::pages::settings::threads::button_word(&word);
    let sel = SharedString::from(format!("{p}-model"));
    let ring = nova_kit::controls::focus::KeyRing::new(&ElementId::Name(sel.clone()), None, window, cx);
    let current = word.clone();
    let id = sel.clone();
    let select = div()
        .id(ElementId::Name(id))
        .debug_selector(move || sel.to_string())
        .w_full()
        .h(u(FIELD_H))
        .px(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_3))
        .rounded(u(radius::GROUP))
        .border(hair(1.))
        .border_color(t.border_input)
        .bg(t.input_bg)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .children(logo)
        .child(div().flex_1().min_w_0().child(label(shown, Role::BODY, t.text1)))
        .child(icon("chevron-down", 14., t.text3))
        .on_click(move |e, w, cx| {
            let pick = pick.clone();
            // A row without ids (a custom provider's model) is found by its name, as the chat's own picker finds it.
            let on_pick: OnPick = Rc::new(move |name, _, _, ids, _, cx| {
                let custom = || crate::pages::settings::providers::custom_named(&name).map(|c| (c.kind, c.id));
                if let Some((agent, model)) = ids.or_else(|| crate::chat::turn::model_ids(&name)).or_else(custom) {
                    pick(agent, model, cx);
                }
            });
            let anchor = nova_kit::overlays::context::anchor_at(e.position(), cx);
            let hooks = model_menu::Hooks { offer: offer.clone(), ..Default::default() };
            model_menu::open_with(anchor, nova_kit::overlays::Placement::MENU, &current, on_pick, hooks, None, w, cx);
        });
    ring.on(select, radius::GROUP, hair(1.), &t).into_any_element()
}

/// What is wrong with the line under `p`'s access pills, as drawn now (`at` names the case): it must stand inside
/// `within`'s box and be as many lines tall as its words need there, never cut at an edge.
#[cfg(test)]
pub fn line_faults(vcx: &mut gpui::VisualTestContext, p: &str, within: &str, text: &str, at: &str) -> Vec<String> {
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let (Some(line), Some(outer)) = (vcx.debug_bounds(sel(format!("{p}-mode-line"))), vcx.debug_bounds(sel(within.to_string()))) else {
        return vec![format!("{at}: the line or {within} is not drawn")];
    };
    let mut bad = Vec::new();
    let slack = gpui::px(0.5);
    match vcx.debug_bounds(sel(format!("{p}-mode-room"))) {
        Some(room) if line.size.height <= room.size.height + slack => {}
        room => bad.push(format!("{at}: the line {line:?} is taller than the room kept for the longest {room:?}")),
    }
    if line.left() < outer.left() - slack || line.right() > outer.right() + slack || line.top() < outer.top() - slack || line.bottom() > outer.bottom() + slack {
        bad.push(format!("{at}: the line {line:?} runs out of {within} {outer:?}"));
    }
    let z = nova_kit::units::zoom();
    let words = vcx.update(|w, _| nova_kit::typeface::text_width(text, Role::SECONDARY, w));
    let (room, tall) = (f32::from(line.size.width) / z, f32::from(line.size.height) / z);
    let lines = (words / room).ceil().max(1.);
    if tall < lines * nova_kit::typeface::line_px(Role::SECONDARY) - 0.5 {
        bad.push(format!("{at}: {words} px of words in {room} px is {lines} lines, but the line is {tall} tall: it is cut"));
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items fall in even rows of at most nine, never one long row with a short one under it.
    #[test]
    fn items_fall_in_even_rows() {
        assert_eq!([12, 18, 9, 4, 10].map(per_row), [6, 9, 9, 4, 5]);
        for n in 1..=36 {
            let (k, rows) = (per_row(n), n.div_ceil(per_row(n)));
            let last = n - (rows - 1) * k;
            assert!(k <= ROW_MAX, "{n}: rows of {k}");
            assert_eq!(rows, n.div_ceil(ROW_MAX), "{n}: no more rows than it needs");
            assert!(last + rows > k, "{n}: the last row ({last}) is short by less than a dot a row ({k} a row)");
        }
    }

    /// The shared palette lies in two even rows of half its length (twelve are six and six), whatever its length: the
    /// rows are the one palette's, read here as the form reads it.
    #[test]
    fn the_palette_is_two_even_rows() {
        let n = palette().len();
        assert_eq!(per_row(n), n.div_ceil(2), "{n} colours: two rows of {}", n.div_ceil(2));
        assert_eq!(per_row(12), 6, "control: M2's twelve are six and six");
    }

    /// Centred rows hold as many as fit: M2's twelve colours (32 with 4 between) in one row of the first run's panel
    /// (512 inside), its twelve shapes (48 tiles) in two even rows of six; more than fit split evenly, never nine and one.
    #[test]
    fn centred_rows_hold_as_many_as_fit() {
        let inside = 512.;
        assert_eq!(per_row_in(12, card::PILL_H, sp_2, inside), 12, "the colours in one row");
        assert_eq!(per_row_in(12, LOOK_TILE, sp_2, inside), 6, "the shapes in two rows of six");
        assert_eq!(per_row_in(10, LOOK_TILE, sp_2, inside), 5, "ten that do not fit: five and five, not nine and one");
        assert_eq!(per_row_in(9, LOOK_TILE, sp_2, inside), 9, "control: nine 48 tiles fit (9 x 48 + 8 x 4 = 464)");
        assert_eq!(per_row_in(3, LOOK_TILE, sp_2, 10.), 1, "control: a row narrower than one item holds one");
    }

    /// Contract change (full auto 2e): the form offers Full access and Read only alone, and an old Auto or Ask first
    /// chosen for new Pilots starts on Full access; Read only stays Read only.
    #[test]
    fn a_new_pilot_starts_on_full_access_or_read_only() {
        use nova_data::sequence_core::pilots::{Permission, PilotDefaults};
        assert_eq!(ACCESS.map(|a| a.1), ["Full access", "Read only"]);
        let on = |p: Option<Permission>| starting_access(Some(&PilotDefaults { permission: p, ..Default::default() }));
        for p in [None, Some(Permission::FullAutonomy), Some(Permission::ActThenTell), Some(Permission::AskFirst)] {
            assert_eq!(on(p), "full_autonomy", "{p:?}");
        }
        assert_eq!(on(Some(Permission::ReadOnly)), "read_only");
        assert_eq!(starting_access(None), "full_autonomy");
    }

    /// The form reads the palette through `palette()` alone: no other colour list is spelled in it (lane M2's list
    /// replaces that one line).
    #[test]
    fn the_form_reads_one_palette() {
        let src = include_str!("pilot_form.rs");
        let body = &src[..src.find("#[cfg(test)]").unwrap()];
        assert_eq!(body.matches("OFFERED_COLOURS").count(), 1, "one read of the palette");
        assert!(!palette().is_empty(), "control: it offers colours");
    }
}
