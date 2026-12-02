//! 001, the foundations sheet, rendered by the kit: marks, goal icon, rules, states, colour,
//! type, controls, motion and the icon catalogue. Positions are window coordinates measured on
//! the 001 PNG; `y(v)` maps them to the page body (window y 70) and `x(v)` to the body (window x 286).

use gpui::prelude::FluentBuilder;
use gpui::{div, rgb, AnyElement, App, Div, IntoElement, ParentElement, Styled, Window};
use nova_kit::controls::{chip, pill_tag, select, Button, ButtonKind, Segmented, Slider, Toggle};
use nova_kit::icons::{icon, mark, Mark, CATALOGUE};
use nova_kit::marks::states::LOOP_MS;
use nova_kit::marks::{bot_seed, preset, BotDesign, BotMark, BotState, State};
use nova_kit::motion::{Curve, ToggleGeometry, TOGGLE_KNOB, TOGGLE_TRACK};
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme, Mode, Theme};
use nova_shell::HeaderTitle;

use super::Page;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const CAPTION_H: f32 = 20.;
const MARK_CARD_H: f32 = 102.;
const CARD_HEAD_H: f32 = 52.;
const SWATCH_H: f32 = 40.;
const TYPE_CARD_H: f32 = 264.;
const TYPE_ROW_H: f32 = 30.;
const HAIRLINE_H: f32 = 1.;
const CONTROLS_ROW_H: f32 = 30.;
const MOTION_CARD_H: f32 = 228.5;
const DEMO_ROW_H: f32 = 40.;
const BOT_ROW_H: f32 = 64.;

fn x(v: f32) -> f32 {
    v - 286.0
}
fn y(v: f32) -> f32 {
    v - 70.0
}
fn at(left: f32, top: f32) -> Div {
    div().absolute().left(u(x(left))).top(u(y(top)))
}
fn section_label(top_c: f32, text: &str, t: &Theme) -> Div {
    at(404., top_c - 10.).h(u(CAPTION_H)).flex().items_center().child(label(text.to_string(), Role::SECONDARY, t.text3))
}
fn tile(w: f32, h: f32, t: &Theme) -> Div {
    div().w(u(w)).h(u(h)).rounded(u(nova_kit::units::radius::GROUP)).border(u(0.5)).border_color(t.border_card)
}
fn centred_in(w: f32, top: f32, e: impl IntoElement) -> Div {
    div().absolute().left_0().top(u(top)).w(u(w)).flex().justify_center().child(e)
}

/// The instant of its mood each specimen on the bot sheet is held at.
const BOT_SPECIMEN_MS: f64 = 600.0;

/// A state frame (bm3): the Lead's bot held at `at_ms` into the mood `state` plays, so the
/// four frames of a row show four poses.
#[allow(clippy::too_many_arguments)]
fn frame_card(state: State, at_ms: f32, caption: &str, top: f32, left: f32, w: f32, size: f32, mark_c: f32, cap_c: f32, t: &Theme) -> Div {
    let spec = preset("researcher").expect("the Lead preset").spec;
    at(left, top)
        .child(tile(w, 132.5, t))
        .child(centred_in(w, mark_c - size / 2., nova_kit::marks::paint::frozen_bot(&spec, nova_kit::marks::mood_of(state), at_ms as f64, size)))
        .child(centred_in(w, cap_c - 10., div().h(u(CAPTION_H)).flex().items_center().child(label(caption.to_string(), Role::SECONDARY, t.text3))))
}

#[allow(clippy::too_many_arguments)]
fn mark_card(m: Mark, caption: &str, top: f32, left: f32, w: f32, size: f32, mark_c: f32, cap_c: f32, t: &Theme) -> Div {
    at(left, top)
        .child(tile(w, 132.5, t))
        .child(centred_in(w, mark_c - size / 2., mark(m, size, t)))
        .child(centred_in(w, cap_c - 10., div().h(u(CAPTION_H)).flex().items_center().child(label(caption.to_string(), Role::SECONDARY, t.text3))))
}

/// The 001 swatches as drawn on 001 (they differ from the rendered screen tokens, TOKENS 1).
fn swatches(t: &Theme) -> [(&'static str, u32); 11] {
    if t.mode == Mode::Dark {
        [("bg", 0x111113), ("surface", 0x161618), ("hover", 0x1e1e21), ("hairline", 0x26262a), ("text", 0xf2f2f3), ("text 2", 0xa1a1a8), ("text 3", 0x6e6e76), ("primary", 0x0a84ff), ("ok", 0x3fb86e), ("warn", 0xe5a03a), ("bad", 0xe5544c)]
    } else {
        [("bg", 0xffffff), ("surface", 0xf7f7f8), ("hover", 0xefeff1), ("hairline", 0xe6e6e9), ("text", 0x141416), ("text 2", 0x5e5e66), ("text 3", 0x9a9aa2), ("primary", 0x0a84ff), ("ok", 0x2f9e5b), ("warn", 0xd98a1c), ("bad", 0xd9473f)]
    }
}

/// A toggle frozen `ms` into its 001 transition from off to on (38 x 22 demo, black).
fn toggle_frame(ms: f32, t: &Theme) -> Div {
    let g = ToggleGeometry::DEMO;
    let k = Curve::Knob.apply(ms / TOGGLE_KNOB.as_millis() as f32);
    let c = Curve::Linear.apply(ms / TOGGLE_TRACK.as_millis() as f32);
    let track = nova_kit::controls::track_colour(t.toggle_off, t.text1, c);
    div()
        .relative()
        .w(u(g.track_w))
        .h(u(g.track_h))
        .rounded(u(g.track_radius()))
        .bg(track)
        .child(div().absolute().left(u(g.inset + g.travel() * k)).top(u(g.inset)).size(u(g.knob)).rounded(u(g.knob_radius())).bg(t.bg))
}

fn spec_lines(right: f32, top_c: f32, lines: &[&str], t: &Theme) -> Vec<AnyElement> {
    lines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            div()
                .absolute()
                .right(u(right))
                .top(u(y(top_c + 18. * i as f32) - 10.))
                .h(u(CAPTION_H))
                .flex()
                .items_center()
                // 11 px: the stand-in mono is wider than the reference's, and at 12 the right-aligned
                // spec lines ran into the sliders' labels (001-dark).
                .child(mono(s.to_string(), 11., t.text3))
                .into_any_element()
        })
        .collect()
}

pub fn page(_window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    // #388: nine modes in the States block, so everything below it moved five row-pitches down.
    const MODES: f32 = 5.0 * 185.0;
    // bm2: the Bot marks strip below Pilot marks, so everything under it moved BOTS down.
    const BOTS: f32 = 762.0;
    const PAGE_H: f32 = 2714. - 52. + MODES + BOTS;
    let mut s = div().relative().w(u(1404. - 268.)).h(u(PAGE_H));

    // Pilot marks: four cards 216.5 x 132.5 from x 404, 11 apart.
    s = s.child(section_label(104.5, "Pilot marks", &t));
    for (i, m) in [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer].into_iter().enumerate() {
        s = s.child(mark_card(m, m.name(), 120.5, 404. + 227.5 * i as f32, 216.5, 48., 54.5, 99.5, &t));
    }

    // Bot marks (bm2): the approved designs at 56, 28 and 16 px in every state, each held at one
    // instant of its mood (a specimen sheet draws no frames), on the
    // page ground (in the dark theme the eyes are the ground's own #1c1c1e).
    s = s.child(section_label(283., "Bot marks", &t));
    for (i, d) in BotDesign::ALL.into_iter().enumerate() {
        let top = 299. + 74. * i as f32;
        s = s.child(
            at(404., top)
                .h(u(BOT_ROW_H))
                .flex()
                .items_center()
                .child(label(d.id().to_string(), Role::SECTION, t.text1)),
        );
        for (j, st) in BotState::ALL.into_iter().enumerate() {
            for (k, size) in [56.0f32, 28.0, 16.0].into_iter().enumerate() {
                let left = 478. + 120. * j as f32 + [0., 60., 92.][k];
                s = s.child(at(left, top + (BOT_ROW_H - size) / 2.).child(BotMark::new(d, d.swatch()).size(size).state(st).seed(bot_seed(d.id())).held(BOT_SPECIMEN_MS)));
            }
        }
    }

    // Goal icon: the chosen card (1 px text-1 outline) and two greyed rejected cards.
    s = s.child(section_label(283. + BOTS, "Goal icon", &t));
    s = s.child(
        at(404., 300. + BOTS)
            .w(u(420.))
            .h(u(MARK_CARD_H))
            .rounded(u(8.))
            .border(u(1.))
            .border_color(t.border_strong)
            .child(div().absolute().left(u(152.5)).top(u(30.5)).child(icon("goal", 14., t.text1)))
            .child(div().absolute().left(u(188.)).top(u(28.)).child(icon("goal", 20., t.text1)))
            .child(div().absolute().left(u(232.)).top(u(22.)).child(icon("goal", 24., t.text1)))
            .child(centred_in(420., 67., div().h(u(CAPTION_H)).flex().items_center().child(label("Chosen, open ring with arrow out", Role::SECONDARY, t.text1)))),
    );
    for (i, glyph) in ["goal", "clock"].into_iter().enumerate() {
        s = s.child(
            at(835. + 241. * i as f32, 300. + BOTS)
                .opacity(0.35)
                .child(tile(229., 102., &t))
                .child(centred_in(229., 18., icon(glyph, 16., t.text3)))
                .child(centred_in(229., 50., div().h(u(CAPTION_H)).flex().items_center().child(label("Rejected", Role::SECONDARY, t.text3)))),
        );
    }

    // Rules box.
    s = s.child(section_label(433.5 + BOTS, "Rules", &t));
    s = s.child(
        at(404., 449. + BOTS)
            .child(tile(900., 52., &t))
            .child(
                div().absolute().left(u(16.)).top_0().h(u(CARD_HEAD_H)).flex().items_center().child(
                    label("Marks use 2 to 8 lines. A line is never shorter than twice its thickness. Smallest size 14px. Frames loop at 900ms.", Role::BODY, t.text2),
                ),
            ),
    );

    // States (#388): nine rows of four frame cards 210 wide, 20 apart; frame f is the pose at f
    // quarters of the 900 ms loop (marks::states), held still.
    s = s.child(section_label(532. + BOTS, "States", &t));
    let states = State::ALL
        .iter()
        .enumerate()
        .map(|(i, st)| (556.5 + BOTS + 185. * i as f32, *st))
        .collect::<Vec<_>>();
    for (c, state) in states {
        s = s.child(
            at(404., c - 10.)
                .h(u(CAPTION_H))
                .flex()
                .items_center()
                .child(label(state.label(), Role::SECTION, t.text1))
                .child(label(state.caption(), Role::SECONDARY, t.text3).ml(u(12.))),
        );
        for f in 0..4 {
            let at_ms = f as f32 * LOOP_MS / 4.0;
            s = s.child(frame_card(state, at_ms, &format!("Frame {}", f + 1), c + 18., 404. + 230. * f as f32, 210., 48., 54., 97., &t));
        }
    }
    s = s.child(section_label(1297.5 + MODES + BOTS, "Thinking slot", &t));
    for (i, m) in [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer].into_iter().enumerate() {
        s = s.child(mark_card(m, "Thinking slot, 44px", 1312.5 + MODES + BOTS, 404. + 227.5 * i as f32, 216.5, 24., 53.5, 94., &t));
    }

    // Colour: 11 swatches 64 x 40, 78 apart, mono labels below.
    s = s.child(section_label(1476. + MODES + BOTS, "Colour", &t));
    for (i, (name, hex)) in swatches(&t).into_iter().enumerate() {
        let left = 404. + 78. * i as f32;
        s = s
            .child(at(left, 1492. + MODES + BOTS).w(u(64.)).h(u(SWATCH_H)).rounded(u(8.)).bg(rgb(hex)).border(u(1.)).border_color(t.border_card))
            .child(at(left - 10., 1538. + MODES + BOTS).w(u(84.)).h(u(CAPTION_H)).flex().justify_center().items_center().child(mono(name, 12., t.text3)));
    }

    // Type: a card with six rows, specs right-aligned in mono.
    s = s.child(section_label(1591. + MODES + BOTS, "Type", &t));
    let rows: [(&str, Role, f32); 6] = [
        ("Page title", Role::PAGE_TITLE, 1629. + MODES + BOTS),
        ("Section", Role::SECTION, 1672. + MODES + BOTS),
        ("Body", Role::BODY, 1715.5 + MODES + BOTS),
        ("Secondary", Role::SECONDARY, 1760. + MODES + BOTS),
        ("Label", Role::LABEL, 1803. + MODES + BOTS),
        ("Mono", Role::MONO, 1848. + MODES + BOTS),
    ];
    let mut type_card = at(404., 1606. + MODES + BOTS).w(u(900.)).h(u(TYPE_CARD_H)).rounded(u(nova_kit::units::radius::GROUP)).border(u(0.5)).border_color(t.border_card);
    for (i, (name, role, c)) in rows.into_iter().enumerate() {
        let top = c - (1606. + MODES + BOTS);
        let spec = format!("{}/{}", role.size, role.weight.0);
        type_card = type_card
            .child(div().absolute().left(u(28.)).top(u(top - 15.)).h(u(TYPE_ROW_H)).flex().items_center().child(label(name, role, t.text1)))
            .child(div().absolute().right(u(28.)).top(u(top - 10.)).h(u(CAPTION_H)).flex().items_center().child(mono(spec, 12., t.text3)))
            .when(i < 5, |d| d.child(div().absolute().left(u(14.)).right(u(14.)).top(u(top + 21.)).h(u(HAIRLINE_H)).bg(t.hairline)));
    }
    s = s.child(type_card);

    // Controls row (measured: 28 tall at y 1918, 10 apart).
    s = s.child(section_label(1902. + MODES + BOTS, "Controls", &t));
    s = s.child(
        at(404., 1917. + MODES + BOTS)
            .h(u(CONTROLS_ROW_H))
            .flex()
            .items_center()
            .gap(u(10.))
            .child(Button::primary("c-primary", "Primary").icon("plus"))
            .child(Button::secondary("c-secondary", "Secondary"))
            .child(Button::new("c-icon", ButtonKind::Secondary).icon("pencil").label("Icon"))
            .child(select("Select", None, false, false, cx))
            .child(Toggle::new("c-toggle-on", true))
            .child(Toggle::new("c-toggle-off", false))
            .child(Segmented::view("c-seg", ["One", "Two"], 0))
            .child(chip("c-chip-sel", "Chip").selected(true).height(28.))
            .child(chip("c-chip", "Chip").height(28.))
            .child(pill_tag("Pill", Some("mail"), cx)),
    );

    // Motion: toggle frames at 0 / 80 / 160 ms, the slider at rest / hover / drag, reduced motion.
    s = s.child(section_label(1979. + MODES + BOTS, "Motion", &t));
    let mut motion = at(404., 1994. + MODES + BOTS).w(u(900.)).h(u(MOTION_CARD_H)).rounded(u(nova_kit::units::radius::GROUP)).border(u(0.5)).border_color(t.border_card);
    // The row y's are the card's pre-offset absolutes, so rel subtracts its pre-offset top only.
    let rel = |v: f32| v - 1994.;
    motion = motion
        .child(div().absolute().left(u(28.)).top(u(rel(2033.) - 10.)).h(u(CAPTION_H)).flex().items_center().child(label("Toggle", Role::BODY, t.text1)))
        .child(div().absolute().left(u(14.)).right(u(14.)).top(u(rel(2069.5))).h(u(HAIRLINE_H)).bg(t.hairline))
        .child(div().absolute().left(u(28.)).top(u(rel(2108.5) - 10.)).h(u(CAPTION_H)).flex().items_center().child(label("Slider", Role::BODY, t.text1)))
        .child(div().absolute().left(u(14.)).right(u(14.)).top(u(rel(2146.))).h(u(HAIRLINE_H)).bg(t.hairline))
        .child(div().absolute().left(u(28.)).top(u(rel(2177.) - 10.)).w(u(90.)).child(label("Reduced", Role::BODY, t.text1)).child(label("motion", Role::BODY, t.text1).mt(u(2.))));
    for (i, ms) in [0.0f32, 80.0, 160.0].into_iter().enumerate() {
        let cx0 = [563., 622.5, 683.][i] - 404.;
        motion = motion
            .child(div().absolute().left(u(cx0 - 19.)).top(u(rel(2007.))).child(toggle_frame(ms, &t)))
            .child(div().absolute().left(u(cx0 - 30.)).top(u(rel(2046.) - 10.)).w(u(60.)).h(u(CAPTION_H)).flex().justify_center().items_center().child(mono(format!("{}ms", ms as u32), 12., t.text3)));
    }
    for (i, (pose, cap, v)) in [((1.0, 0.0), "rest", 0.3), ((1.18, 0.0), "hover, 100ms", 0.3), ((1.18, 1.0), "drag", 0.6)].into_iter().enumerate() {
        let left = [489.5, 661.5, 833.5][i] - 404.;
        let slider = Slider::new(format!("m-slider-{i}"), v, 10, 150.).pose(pose.0, pose.1).format(|v| format!("{:.1}x", 0.5 + v * 1.5).into());
        motion = motion
            .child(div().absolute().left(u(left - 8.5)).top(u(rel(2093.5) - 10.5)).child(slider))
            .child(div().absolute().left(u(left)).top(u(rel(2113.) - 10.)).w(u(150.)).h(u(CAPTION_H)).flex().justify_center().items_center().child(mono(cap, 12., t.text3)));
    }
    motion = motion
        .child(div().absolute().left(u(544. - 404.)).top(u(rel(2159.)))
            .child(Toggle::new("m-reduced", true).geometry(ToggleGeometry::DEMO).ink()))
        .child(div().absolute().left(u(533. - 404.)).top(u(rel(2198.) - 10.)).w(u(60.)).h(u(CAPTION_H)).flex().justify_center().items_center().child(mono("0ms", 12., t.text3)))
        .children(spec_lines(0., 2013.5 - 1994. + 70., &["knob translateX 16px, 160ms cubic-bezier(.2,.8,.2,1)", "track colour crossfade 120ms linear", "press: knob widens to 22px, 90ms"], &t))
        .children(spec_lines(0., 2090. - 1994. + 70., &["thumb scale 1 to 1.18 on hover, 100ms ease-out", "drag: thumb tracks the pointer, tip fades in 80ms", "release or arrow key: snaps to step, 120ms ease-out"], &t))
        .children(spec_lines(0., 2183.5 - 1994. + 70., &["prefers-reduced-motion: no translate, colour change only"], &t));
    s = s.child(motion);

    // Icons: 43 tiles 57.5 x 40, 64.75 apart, rows 48 apart, 14 per row.
    s = s.child(section_label(2253.5 + MODES + BOTS, "Icons", &t));
    for (i, name) in CATALOGUE.iter().enumerate() {
        let (c, r) = ((i % 14) as f32, (i / 14) as f32);
        s = s.child(
            at(404. + 64.75 * c, 2269. + MODES + BOTS + 48. * r)
                .w(u(57.5))
                .h(u(DEMO_ROW_H))
                .rounded(u(8.))
                .border(u(0.5))
                .border_color(t.border_card)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, 16., t.text2)),
        );
    }
    Page { title: HeaderTitle::Plain("Design tokens".into()), right: None, body: s.into_any_element() }
}
