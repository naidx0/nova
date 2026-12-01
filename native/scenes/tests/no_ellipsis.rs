//! Review 13 §3 (Max, Nov 24): no ellipsis soup under the chat box or in the header. At each window width a control
//! shows its whole label or its icon alone, never a cut label, on the coding thread with its pane open (shot 201).
//! Written from the done-when: wide, 1100, 900 and 720.

use gpui::{px, size, Bounds, Pixels, TestAppContext, VisualTestContext};
use nova_kit::units::{WINDOW_H, WINDOW_W};
use nova_scenes::pages::surfaces::scene_route;
use nova_scenes::Nova;
use nova_shell::Chrome;

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn get(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    let e = px(0.5);
    inner.left() + e >= outer.left() && inner.right() <= outer.right() + e
}

#[gpui::test]
fn no_label_in_the_box_tail_or_the_header_is_cut_at_any_width(cx: &mut TestAppContext) {
    cx.update(|cx| nova_kit::theme::init(cx));
    let (_, vcx) = cx.add_window_view(move |_, _| Nova::new(scene_route("changes"), Chrome::Mac));
    let mut strips = 0;
    for w in [WINDOW_W, 1100.0, 900.0, 720.0] {
        vcx.simulate_resize(size(px(w), px(WINDOW_H)));
        vcx.run_until_parked();
        frames(vcx);
        // Under the pane's cover width the pane covers the chat (BRAND "Side pane"): no strip on screen to read.
        let covered = vcx.debug_bounds("pane-chat").is_some_and(|c| f32::from(c.size.width) < 1.0);
        // Max, Nov 27 walk: the model is the box's tail; its words are whole inside the box, or give way whole.
        let key = nova_scenes::pages::surfaces::SAMPLE_THREAD;
        if let Some(boxed) = get(vcx, format!("composer-{key}-box")).filter(|_| !covered) {
            strips += 1;
            let model = get(vcx, format!("composer-{key}-model")).unwrap_or_else(|| panic!("{w}: the model is in the box"));
            assert!(inside(model, boxed), "{w}: the model is whole inside the box: {model:?} in {boxed:?}");
            for part in ["name", "level"] {
                if let Some(word) = get(vcx, format!("composer-{key}-model-{part}")) {
                    assert!(inside(word, model), "{w}: the model's {part} is whole: {word:?} in {model:?}");
                    let text = vcx.update(|_, cx| match part {
                        "name" => nova_scenes::chat::thread(key, cx).read(cx).composer.read(cx).shown_tail_words().0,
                        _ => nova_scenes::chat::thread(key, cx).read(cx).composer.read(cx).shown_tail_words().1,
                    });
                    let whole = vcx.update(|win, _| nova_kit::typeface::text_width(&text, nova_kit::controls::composer::TAIL_WORD, win));
                    assert!(f32::from(word.size.width) >= whole - 0.5, "{w}: the model's {part} is cut: {} of {whole}", f32::from(word.size.width));
                }
            }
        }
        // The header: the tabs end clear of "Open in", which shows its words or its icon, never a cut word.
        if let (Some(tabs), Some(open_in)) = (vcx.debug_bounds("pane-tabs"), vcx.debug_bounds("pane-open-in")) {
            assert!(tabs.right() <= open_in.left() + px(0.5), "{w}: the tabs end before Open in: {tabs:?} {open_in:?}");
        }
    }
    assert!(strips >= 2, "control: the box was drawn at most widths ({strips})");
}
