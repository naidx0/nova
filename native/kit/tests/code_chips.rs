//! Walk r5, lane K1 (owner, Nov 29 13:59, 02.png): "those squares where you hide commands or whatever else we're
//! embedding are super unclean... round the square edges... the code icon in signup.rs, you can see right away the
//! spacing is not there... make sure everything is consistent." Inline code is a chip with a continuous corner from
//! Apple's scale, centred on its line and padded evenly; a file link's icon sits the file spec's gap from its name,
//! centred on the capitals. Each check has a planted case it must reject.

use std::rc::Rc;

use gpui::{div, px, Context, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, Window};
use nova_kit::markdown::{self, DrawnChip, DrawnIcon, Look, Run, Style};
use nova_kit::units::u;

struct Host;

const KEY: &str = "chips-run";

fn runs() -> Vec<Run> {
    let code = Style { code: true, ..Style::default() };
    let file = Style { code: true, link: Some(format!("{}1|file/src/signup.rs", markdown::LOCAL_LINK).into()), file: Some("code"), ..Style::default() };
    vec![
        Run::plain("Run "),
        Run { text: "cargo test -p signup".into(), style: code.clone() },
        Run::plain(" on "),
        Run { text: "signup-form".into(), style: code },
        Run::plain(", then open "),
        Run { text: "src/signup.rs".into(), style: file },
        Run::plain(" now."),
    ]
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A message body: the message role's 14 on a 20 line.
        let look = Look { size: 14., line: 20., color: gpui::black() };
        div().w(px(640.)).child(markdown::paragraph(KEY.into(), &runs(), look, cx))
    }
}

fn painted(cx: &mut TestAppContext) -> markdown::Drawn {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        cx.set_global(markdown::LocalOpen(Rc::new(|_, _, _| {})));
    });
    let (_, vcx) = cx.add_window_view(|_, _| Host);
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let d = markdown::drawn(KEY);
    assert_eq!(d.chips.len(), 2, "control: both code spans paint a chip: {d:?}");
    assert_eq!(d.icons.len(), 1, "control: the file link paints its icon: {d:?}");
    d
}

fn near(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() < 0.05
}

fn rounded(c: &DrawnChip) -> bool {
    c.radius > px(0.) && near(c.radius, u(markdown::CODE_RADIUS))
}

/// The chip's middle is its row's middle, and it stays inside the row, so the line keeps its height.
fn centred(c: &DrawnChip) -> bool {
    let (top, h) = c.row;
    near(c.bounds.center().y, top + h / 2.) && c.bounds.top() >= top && c.bounds.bottom() <= top + h
}

/// The same room left, right, above and below the code's em box.
fn even(c: &DrawnChip) -> bool {
    let left = c.text.0 - c.bounds.left();
    let right = c.bounds.right() - c.text.1;
    let vertical = (c.bounds.size.height - c.size) / 2.;
    left > px(0.) && near(left, right) && near(left, vertical)
}

fn gap(i: &DrawnIcon) -> Pixels {
    i.name_x - i.bounds.right()
}

fn on_caps(i: &DrawnIcon) -> bool {
    near(i.bounds.center().y, i.cap_mid)
}

#[gpui::test]
fn inline_code_is_a_round_chip_from_apples_corner_scale(cx: &mut TestAppContext) {
    let d = painted(cx);
    // Apple's corner scale for a control about 20 high; not the old square.
    assert_eq!(markdown::CODE_RADIUS, 6.0, "the chosen step");
    for c in &d.chips {
        assert!(rounded(c), "chip corner {:?}, wants {}", c.radius, markdown::CODE_RADIUS);
    }
    let square = DrawnChip { radius: px(0.), ..d.chips[0] };
    assert!(!rounded(&square), "negative control: a square chip is caught");
}

#[gpui::test]
fn inline_code_is_centred_on_its_line(cx: &mut TestAppContext) {
    let d = painted(cx);
    for c in &d.chips {
        assert!(centred(c), "chip {:?} on row {:?}", c.bounds, c.row);
    }
    let mut low = d.chips[0];
    low.bounds.origin.y += px(1.);
    assert!(!centred(&low), "negative control: a chip 1 px low is caught");
}

#[gpui::test]
fn inline_code_is_padded_evenly(cx: &mut TestAppContext) {
    let d = painted(cx);
    for c in &d.chips {
        let (l, r, v) = (c.text.0 - c.bounds.left(), c.bounds.right() - c.text.1, (c.bounds.size.height - c.size) / 2.);
        assert!(even(c), "padding left {l:?}, right {r:?}, vertical {v:?}");
    }
    let mut lopsided = d.chips[0];
    lopsided.bounds.size.width += px(1.);
    assert!(!even(&lopsided), "negative control: a chip 1 px wider on the right is caught");
}

#[gpui::test]
fn a_file_links_icon_sits_the_file_gap_from_its_name_on_the_capitals(cx: &mut TestAppContext) {
    let d = painted(cx);
    let i = d.icons[0];
    assert!(near(i.bounds.size.width, u(markdown::FILE_GLYPH)), "the file glyph's size: {:?}", i.bounds.size);
    assert!(near(gap(&i), u(markdown::FILE_GLYPH_GAP)), "icon to name {:?}, wants {}", gap(&i), markdown::FILE_GLYPH_GAP);
    assert!(on_caps(&i), "icon middle {:?}, capitals' middle {:?}", i.bounds.center().y, i.cap_mid);
    let mut tight = i;
    tight.bounds.origin.x += px(1.);
    assert!(!near(gap(&tight), u(markdown::FILE_GLYPH_GAP)), "negative control: an icon 1 px closer is caught");
    let mut high = i;
    high.bounds.origin.y -= px(1.);
    assert!(!on_caps(&high), "negative control: an icon 1 px high is caught");
}
