//! Walk r4 (owner, Nov 28: "this underline under links ... too squared off, too robotic", shot 02 from T3 Code): a link
//! is the link colour with no underline until the pointer is on it, then a soft one; a file link shows its kind's icon
//! and the file's name, the whole path in its tooltip, and a copy gives the path as written.

use std::rc::Rc;

use gpui::{div, px, Context, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::markdown::{self, Run, Style};

struct Host;

fn runs() -> Vec<Run> {
    let file = Style { code: true, link: Some(format!("{}1|file/docs/plans/PEER-PLAN.md", markdown::LOCAL_LINK).into()), file: Some("notepad"), ..Style::default() };
    vec![Run::plain("Read "), Run { text: "docs/plans/PEER-PLAN.md".into(), style: file }, Run::plain(" first.")]
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w(px(600.)).text_size(px(15.)).child(markdown::inline("fl-run".into(), &runs(), 15., cx))
    }
}

fn open(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        cx.set_global(markdown::LocalOpen(Rc::new(|_, _, _| {})));
    });
    let (_, vcx) = cx.add_window_view(|_, _| Host);
    vcx.run_until_parked();
    vcx
}

#[test]
fn a_file_link_shows_its_name() {
    assert_eq!(markdown::file_label("docs/plans/PEER-PLAN.md"), "PEER-PLAN.md");
    assert_eq!(markdown::file_label("C:\\dev\\a.rs"), "a.rs");
    assert_eq!(markdown::file_label("README.md"), "README.md");
}

#[gpui::test]
fn a_file_link_copies_as_its_path(cx: &mut TestAppContext) {
    let cx = open(cx);
    cx.update(|_, cx| nova_kit::selectable::stage("fl-run", 0..usize::MAX, Rc::new(|_, _, _, _, _| {}), cx));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let got = cx.update(|_, cx| nova_kit::selectable::selected_text(cx));
    assert_eq!(got.as_deref(), Some("Read docs/plans/PEER-PLAN.md first."), "the copy gives the path as written, not the shown name");
}

#[gpui::test]
fn a_link_underlines_only_under_the_pointer(cx: &mut TestAppContext) {
    let cx = open(cx);
    assert!(!cx.update(|_, cx| markdown::link_hovered("fl-run", 0, cx)), "no underline at rest");
    let run = cx.debug_bounds("sel:fl-run").expect("the run is drawn");
    // The file link starts after "Read " (about 40 px at 15) and runs about 120 px.
    let on = gpui::point(run.origin.x + px(90.), run.center().y);
    cx.simulate_mouse_move(on, None, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, cx| markdown::link_hovered("fl-run", 0, cx)), "the pointer on the file link shows its underline");
    cx.simulate_mouse_move(gpui::point(run.origin.x + px(5.), run.center().y), None, Modifiers::none());
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| markdown::link_hovered("fl-run", 0, cx)), "and leaving it takes the underline away");
}
