//! UI pass batch 1 (decisions 2026-11-13, items 3, 4, 5, 6, 8 and the grok.com OVERRIDE): the status atoms draw state
//! without fills, the dark off switch and empty track read on the card, the column and control widths, and tabular figures.

use gpui::{
    div, Context, Fill, Hsla, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window,
};
use nova_kit::controls::{
    avatar, mix, track_colour, ButtonKind, ButtonRole, NoticeRow, PillSize, StatusMark,
    StatusState, NOTICE_GLYPH, STATUS_DOT, STATUS_GLYPH,
};
use nova_kit::theme::{avatar as fills, Theme};
use nova_kit::typeface::label;
use nova_kit::typeface::{figures, tabular_features, ui_features, Role, INTER_TTF};
use nova_kit::units::{self, radius, u};

const STATES: [StatusState; 4] = [
    StatusState::Ok,
    StatusState::Warn,
    StatusState::Bad,
    StatusState::Neutral,
];

fn no_border(d: &mut gpui::Div) -> bool {
    let b = &d.style().border_widths;
    b.top.is_none() && b.right.is_none() && b.bottom.is_none() && b.left.is_none()
}

/// StatusMark: the row has no ground and no border; the 6 px dot is the state colour (ok_dot, warn, bad, text-3).
#[test]
fn status_mark_draws_no_fill_and_its_dot_takes_the_state_colour() {
    for t in [Theme::light(), Theme::dark()] {
        for s in STATES {
            let m = StatusMark::new("m", s, "Running");
            let mut dot = m.mark(&t);
            assert_eq!(
                dot.style().background,
                Some(Fill::from(s.dot(&t))),
                "{:?} {s:?}: the dot is the state colour",
                t.mode
            );
            let mut row = m.build(&t);
            assert!(
                row.style().background.is_none(),
                "{:?} {s:?}: a status mark has no fill",
                t.mode
            );
            assert!(
                no_border(&mut row),
                "{:?} {s:?}: a status mark has no border",
                t.mode
            );
        }
        assert_eq!(StatusState::Ok.dot(&t), t.ok_dot);
        assert_eq!(StatusState::Neutral.dot(&t), t.text3);
        let mut glyph = StatusMark::warn("g", "Slow").glyph().mark(&t);
        assert!(
            glyph.style().background.is_none(),
            "the glyph form has no disc behind it"
        );
    }
    let c = [
        StatusMark::ok("a", "x"),
        StatusMark::warn("a", "x"),
        StatusMark::bad("a", "x"),
        StatusMark::neutral("a", "x"),
    ];
    assert_eq!(c.map(|m| m.state()), STATES, "one constructor per state");
}

/// NoticeRow: a hairline row with no fill of its own, and never more than one action.
#[test]
fn notice_row_has_no_fill_and_at_most_one_action() {
    for t in [Theme::light(), Theme::dark()] {
        let mut row = NoticeRow::new("n", StatusState::Bad, "Codex couldn't finish.")
            .action("Retry", |_, _, _| {})
            .build(&t);
        assert!(
            row.style().background.is_none(),
            "{:?}: no tinted background for state",
            t.mode
        );
        assert_eq!(
            row.style().border_color,
            Some(t.border_card),
            "{:?}: the row is a border_card hairline",
            t.mode
        );
        assert!(!no_border(&mut row), "{:?}: the hairline is drawn", t.mode);
    }
    let twice = NoticeRow::new("n", StatusState::Warn, "x")
        .action("One", |_, _, _| {})
        .action("Two", |_, _, _| {});
    assert_eq!(
        twice.action_count(),
        1,
        "a second action replaces the first"
    );
    assert_eq!(
        NoticeRow::new("n", StatusState::Warn, "x").action_count(),
        0
    );
}

struct Host;
impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(u(600.))
            .flex()
            .flex_col()
            .child(StatusMark::ok("live", "Connected"))
            .child(
                NoticeRow::new("act", StatusState::Warn, "Your plan renews tomorrow.")
                    .action("Review", |_, _, _| {}),
            )
            .child(NoticeRow::new("bare", StatusState::Ok, "Saved."))
            .child(StatusMark::bad("gl", "Failed").glyph())
            .child(div().w(u(450.)).child(
                NoticeRow::new("long", StatusState::Bad, LONG).action("Retry", |_, _, _| {}),
            ))
    }
}

const LONG: &str = "Codex couldn't finish because the sandbox lost its connection to the workspace before the run \
                    wrote its last file, so nothing was saved and the branch is unchanged.";

/// Drawn: the parts are where the tests can find them, at their sizes; a notice with no action draws none.
#[gpui::test]
fn the_atoms_draw_their_parts(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(|_, _| Host);
    cx.run_until_parked();
    let dot = cx.debug_bounds("status-live-mark").expect("the dot draws");
    assert_eq!(
        (dot.size.width, dot.size.height),
        (u(STATUS_DOT), u(STATUS_DOT))
    );
    assert!(
        cx.debug_bounds("status-live-label").is_some(),
        "the label draws"
    );
    let g = cx
        .debug_bounds("notice-act-glyph")
        .expect("the glyph draws");
    assert_eq!(g.size.width, u(NOTICE_GLYPH));
    assert!(cx.debug_bounds("notice-act-text").is_some());
    assert!(
        cx.debug_bounds("notice-act-action").is_some(),
        "the one action draws"
    );
    assert!(cx.debug_bounds("notice-bare").is_some());
    assert!(
        cx.debug_bounds("notice-bare-action").is_none(),
        "no action, none drawn"
    );
    let gl = cx
        .debug_bounds("status-gl-mark")
        .expect("the glyph mark draws");
    assert_eq!(
        (gl.size.width, gl.size.height),
        (u(STATUS_GLYPH), u(STATUS_GLYPH)),
        "the glyph form is 12 px"
    );
    // PR 1277 review: a long sentence at 450 px wraps inside its room and never runs under the action.
    let text = cx
        .debug_bounds("notice-long-text")
        .expect("the sentence draws");
    let act = cx
        .debug_bounds("notice-long-action")
        .expect("the action draws");
    let row = cx.debug_bounds("notice-long").expect("the row draws");
    assert!(
        text.right() <= act.left(),
        "the sentence ends at {:?}, past the action at {:?}",
        text.right(),
        act.left()
    );
    assert!(act.right() <= row.right(), "the action stays in the row");
    assert!(
        text.size.height > u(18.),
        "the long sentence wraps to more lines: {:?}",
        text.size.height
    );
}

/// PR 1277 review LOW 6: the mark's label is Role::META in text-2; a notice's sentence is text-1 and its action the
/// quiet small pill.
#[test]
fn the_atoms_take_their_type_and_kinds() {
    for t in [Theme::light(), Theme::dark()] {
        let mut lab = StatusMark::ok("m", "Live").label_part(&t);
        let mut want = label("Live", Role::META, t.text2);
        assert_eq!(
            lab.style().text.color,
            Some(t.text2),
            "{:?}: label ink",
            t.mode
        );
        assert_eq!(
            lab.style().text.font_size,
            want.style().text.font_size,
            "12 px"
        );
        assert_eq!(
            lab.style().text.font_weight,
            want.style().text.font_weight,
            "400"
        );
        let mut s = NoticeRow::new("n", StatusState::Warn, "x").sentence(&t);
        assert_eq!(
            s.style().text.color,
            Some(t.text1),
            "{:?}: the sentence is text-1",
            t.mode
        );
    }
    assert_eq!(NoticeRow::ACTION_KIND, ButtonKind::Quiet);
    let b = NoticeRow::action_button("n", "Retry");
    assert_eq!(b.role(), ButtonRole::Frequent, "a frequent action");
    assert_eq!(b.pill_size(), Some(PillSize::Small), "the small pill");
}

/// PR 1277 review HIGH 1: the switch fades its alpha with its colour. At half way the track is between the faded ink
/// and the full ink in alpha, in the ink's own colour; the old blend kept the faint alpha to the end.
#[test]
fn the_switch_track_fades_alpha_in_the_ink() {
    for t in [Theme::light(), Theme::dark()] {
        let (off, on) = (t.toggle_off, t.text1);
        let mid = gpui::Rgba::from(track_colour(off, on, 0.5));
        assert!(
            mid.a > off.a && mid.a < 1.0,
            "{:?}: half way alpha {} sits between {} and 1",
            t.mode,
            mid.a,
            off.a
        );
        let ink = gpui::Rgba::from(on);
        for (got, want) in [(mid.r, ink.r), (mid.g, ink.g), (mid.b, ink.b)] {
            assert!(
                (got - want).abs() < 2e-3,
                "{:?}: the track keeps the ink {mid:?} vs {ink:?}",
                t.mode
            );
        }
        assert!(
            (track_colour(off, on, 0.0).a - off.a).abs() < 1e-4,
            "starts off"
        );
        assert!((track_colour(off, on, 1.0).a - 1.0).abs() < 1e-4, "ends on");
        // Negative control: the old blend held the base alpha half way.
        assert_eq!(mix(off, on, 0.5).a, off.a, "the bug this locks");
    }
}

/// PR 1277 review LOW 5: a near-black avatar carries the dark ring as a 1 px inset hairline; others and light do not.
#[test]
fn a_near_black_avatar_carries_the_dark_ring() {
    let dark = Theme::dark();
    let mut max = avatar("MN", 28., fills::MAX).build(&dark);
    assert_eq!(
        max.style().border_color,
        Some(dark.avatar_ring),
        "the ring colour"
    );
    assert!(!no_border(&mut max), "the ring is drawn");
    assert!(
        no_border(&mut avatar("PR", 28., fills::PRIYA).build(&dark)),
        "a light fill needs no ring"
    );
    assert!(
        no_border(&mut avatar("MN", 28., fills::MAX).build(&Theme::light())),
        "light: no ring"
    );
}

struct Ringed;
impl Render for Ringed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex().items_start().child(
            div()
                .flex_none()
                .debug_selector(|| "ringed".into())
                .child(avatar("MN", 28., fills::MAX)),
        )
    }
}

/// The ring is inset: the drawn avatar keeps its size in dark.
#[gpui::test]
fn the_ring_is_inset(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Theme::dark()));
    let (_, cx) = cx.add_window_view(|_, _| Ringed);
    cx.run_until_parked();
    let b = cx.debug_bounds("ringed").expect("the avatar draws");
    assert_eq!((b.size.width, b.size.height), (u(28.), u(28.)));
}

fn lum(c: Hsla) -> f32 {
    let r = gpui::Rgba::from(c);
    let f = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b)
}

/// `top` painted over the opaque `ground`.
fn over(top: Hsla, ground: Hsla) -> Hsla {
    let (a, b) = (gpui::Rgba::from(top), gpui::Rgba::from(ground));
    let k = a.a;
    gpui::Rgba {
        r: a.r * k + b.r * (1. - k),
        g: a.g * k + b.g * (1. - k),
        b: a.b * k + b.b * (1. - k),
        a: 1.,
    }
    .into()
}

fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Decision 5 and the PR 1277 review: in both themes the off switch reads at 1.5:1 or more on the page AND the card,
/// at the lowest ink alpha (in 1% steps) that clears it; the knob stays readable on it; the dark empty track reads too.
#[test]
fn the_off_switch_and_track_contrast_with_page_and_card() {
    for t in [Theme::light(), Theme::dark()] {
        let clears = |a: f32| {
            [t.bg, t.card]
                .iter()
                .all(|&g| contrast(over(Hsla { a, ..t.text1 }, g), g) >= 1.5)
        };
        let lowest = (1..100)
            .map(|k| k as f32 / 100.)
            .find(|&a| clears(a))
            .expect("some alpha clears");
        assert!(
            (t.toggle_off.a - lowest).abs() < 1e-6,
            "{:?}: off alpha {} is not the lowest that clears, {lowest}",
            t.mode,
            t.toggle_off.a
        );
        for g in [t.bg, t.card] {
            let track = over(t.toggle_off, g);
            let ratio = contrast(track, g);
            assert!(
                ratio >= 1.5,
                "{:?}: off track on {g:?} measures {ratio:.2}:1",
                t.mode
            );
            let knob = contrast(t.toggle_off_knob, track);
            assert!(
                knob >= 1.5,
                "{:?}: the knob on the off track measures {knob:.2}:1",
                t.mode
            );
        }
    }
    let t = Theme::dark();
    let rest = contrast(over(t.slider_rest, t.card), t.card);
    assert!(
        rest >= 1.5,
        "dark slider_rest on the card measures {rest:.2}:1"
    );
    // Negative controls through the same helper: the card's own grey and the reference's 8% measure under the bar
    // (the old #3d3d3f track reads once the card darkened to #1c1c1e; the old #333336 still misses).
    for (name, old) in [
        ("a track at the card's own #1c1c1e", gpui::rgb(0x1c1c1e).into()),
        // The Good Company card is #0c0c0c, so the old #333336 now clears; a #262626 track still misses.
        ("a #262626 track", gpui::rgb(0x262626).into()),
        ("ink at 8%", Hsla { a: 0.08, ..t.text1 }),
    ] {
        let r = contrast(over(old, t.card), t.card);
        assert!(r < 1.5, "{name} measured {r:.2}:1 on the dark card");
    }
    // The avatar ring shows in dark and is clear in light.
    assert!(
        contrast(over(t.avatar_ring, t.bg), t.bg) > 1.2,
        "the dark ring is visible on the ground"
    );
    assert_eq!(Theme::light().avatar_ring.a, 0.0);
}

/// Decisions 4 and 6 and OVERRIDE 1: one reading column, the settings control column, the settings card radius.
#[test]
fn the_content_column_is_the_chat_column() {
    assert_eq!(units::CONTENT_COLUMN, units::CHAT_COLUMN);
    // Contract change (Good Company BRAND 6 and 16): the reading column is 680 and a card rounds 20.
    // Contract change (Max, Nov 25): the reading column is 720.
    // Contract change (Max, Nov 25 walk, "a bunch of blank space from left to right"): it is 880, and a coding
    // thread's is 120 wider.
    assert_eq!(units::CONTENT_COLUMN, 880.0);
    // Contract change (owner, Nov 28 22:23, on ra-230s: "in the coding thread the chat box looks too long"; shot 01's
    // channel box is the length he likes): a coding thread reads the one column, its box the channel's length.
    assert_eq!(units::CODING_COLUMN, units::CONTENT_COLUMN);
    assert_eq!(units::SETTING_CONTROL_W, 240.0);
    // Contract change (walk-r2 lane R; was BRAND 16's 16): a settings section is a group of rows at Reason's 12.
    assert_eq!(radius::SETTINGS_CARD, 12.0);
}

/// The OpenType feature tags of a font's GSUB table.
fn gsub_features(ttf: &[u8]) -> Vec<String> {
    let be16 = |o: usize| u16::from_be_bytes([ttf[o], ttf[o + 1]]) as usize;
    let be32 = |o: usize| u32::from_be_bytes([ttf[o], ttf[o + 1], ttf[o + 2], ttf[o + 3]]) as usize;
    let Some(gsub) = (0..be16(4))
        .find(|i| &ttf[12 + 16 * i..16 + 16 * i] == b"GSUB")
        .map(|i| be32(20 + 16 * i))
    else {
        return vec![];
    };
    let list = gsub + be16(gsub + 6);
    (0..be16(list))
        .map(|i| String::from_utf8_lossy(&ttf[list + 2 + 6 * i..list + 6 + 6 * i]).into_owned())
        .collect()
}

/// Decision 8: tabular figures through the `tnum` feature (GPUI hands features to CoreText and DirectWrite), on the
/// UI face (never mono), and the embedded Inter carries the `tnum` lookup the feature selects.
#[test]
fn figures_turn_on_tnum_in_inter() {
    let f = tabular_features();
    assert!(
        f.tag_value_list().contains(&("tnum".into(), 1)),
        "tnum is on: {f:?}"
    );
    for kept in ui_features().tag_value_list() {
        assert!(
            f.tag_value_list().contains(kept),
            "the UI face's own choices stay: {kept:?}"
        );
    }
    let mut d = figures("12:04", Role::MONO_META, gpui::black());
    let text = &d.style().text;
    assert_eq!(
        text.font_features.as_ref(),
        Some(&f),
        "the label carries the feature"
    );
    assert_eq!(
        text.font_family.as_ref().map(|s| s.as_ref()),
        Some(nova_kit::typeface::UI),
        "figures are Inter, never mono"
    );
    let feats = gsub_features(INTER_TTF);
    assert!(
        feats.iter().any(|t| t == "tnum"),
        "the embedded Inter has a tnum lookup: {feats:?}"
    );
    assert!(
        !gsub_features(INTER_TTF).iter().any(|t| t == "zzzz"),
        "control: an absent tag is not found"
    );
}

/// Owner direction (ui-w24): dark cards (Settings, People, Plugins) carry no fill, so their `border_card` hairline is
/// the whole card. On the dark ground (Reason's #141414, R1) it must read (at least 1.4:1) and stay quiet (at most 2:1, never a frame).
#[test]
fn the_dark_card_hairline_reads_quietly_on_the_dark_ground() {
    let t = Theme::dark();
    let r = contrast(t.border_card, t.bg);
    assert!(r >= 1.4, "dark card hairline {r:.2}:1 on the ground: invisible");
    assert!(r <= 2.0, "dark card hairline {r:.2}:1 on the ground: too heavy for a hairline");
    // The instrument: the old transparent edge is the ground itself, 1:1.
    assert!(contrast(over(gpui::hsla(0., 0., 0., 0.), t.bg), t.bg) < 1.01);
}
