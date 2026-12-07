//! Memory leak regression tests: image caches and GPU sprite atlas entries must evict and drop,
//! and global maps/subscriptions keyed by `ThreadView` must clean up when evicted views drop.
#![cfg(test)]
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, AppContext, ImageSource, IntoElement, ParentElement, Render, RenderImage, Styled, TestAppContext, Window};

use super::data::ChatSource as _;

fn tiny_png(seed: u8) -> Vec<u8> {
    let mut rgba = image::RgbaImage::new(32, 24);
    for (x, y, p) in rgba.enumerate_pixels_mut() {
        *p = image::Rgba([seed.wrapping_add(x as u8), seed.wrapping_mul(3).wrapping_add(y as u8), seed.wrapping_mul(7), 255]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rgba).write_to(&mut out, image::ImageFormat::Png).expect("encode png");
    out.into_inner()
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("seq-mem-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("mkdir");
    p
}

/// Contract change (a cache never evicts what the frame draws, a byte budget bounds the rest, so the count
/// cap is gone): with the files viewer's budget spent, an image no longer drawn leaves the cache and the GPU's atlas in
/// the frames after; the one drawn now stays.
#[gpui::test]
fn files_decoded_cache_evicts_and_drops_atlas_entries(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("files-cache");
    for i in 0..3u8 {
        std::fs::write(dir.join(format!("p{i:02}.png")), tiny_png(i + 1)).unwrap();
    }
    struct Host {
        ws: crate::pages::surfaces::DiskWorkspace,
        pane: gpui::Entity<crate::pages::surfaces::PaneState>,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(crate::pages::surfaces::files::view(&self.pane, &self.ws, window, cx))
        }
    }
    crate::pages::surfaces::files::set_decoded_budget(0);
    let ws = crate::pages::surfaces::DiskWorkspace::new(dir.clone());
    let (host, vcx) = cx.add_window_view(|_, cx| {
        let mut s = crate::pages::surfaces::PaneState::with(None, true);
        s.file = "p00.png".into();
        Host { ws, pane: cx.new(|_| s) }
    });
    redraw(vcx);
    let pic = |vcx: &mut gpui::VisualTestContext, name: &str| {
        let src = vcx.update(|_, cx| crate::pages::surfaces::files::picture(&host.read(cx).ws, name)).expect("decoded").0;
        let ImageSource::Render(r) = src else { panic!("expected RenderImage") };
        r
    };
    let first = pic(vcx, "p00.png");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&first)), "control: the drawn image is in the atlas");
    let made = crate::pages::surfaces::files::decodes();
    for name in ["p01.png", "p02.png"] {
        vcx.update(|_, cx| {
            let pane = host.read(cx).pane.clone();
            pane.update(cx, |s, _| s.file = name.into());
        });
        redraw(vcx);
        redraw(vcx);
    }
    let last = pic(vcx, "p02.png");
    let (first_in, last_in) = vcx.update(|window, _| (window.has_image_atlas_entry(&first), window.has_image_atlas_entry(&last)));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(crate::pages::surfaces::files::decodes() - made, 2, "control: each image decoded once, the drawn one never again");
    assert!(last_in, "the image drawn now stays in the atlas, over budget or not");
    assert!(!first_in, "an image no longer drawn stayed in the GPU sprite atlas");
}

/// Contract change (as above): with the thumbnails' budget spent, an attachment thumbnail no longer drawn
/// leaves the GPU's atlas in the frames after.
#[gpui::test]
fn file_thumb_eviction_drops_atlas_entries(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let dir = temp_dir("file-thumbs");
    let paths: Vec<std::path::PathBuf> = (0..3u8)
        .map(|i| {
            let p = dir.join(format!("th{i:02}.png"));
            std::fs::write(&p, tiny_png(i.wrapping_add(40))).unwrap();
            p
        })
        .collect();
    let chip_item = |p: &std::path::Path| {
        let mut msg = super::data::Item::message(super::data::Who::Pilot(nova_kit::icons::Mark::Lead), "9:00", vec![super::data::t("shot")]);
        if let super::data::Item::Message { products, .. } = &mut msg {
            products.push(super::data::DocChip {
                glyph: "image",
                name: p.file_name().unwrap().to_string_lossy().into_owned().into(),
                kind: "Image".into(),
                card: None,
                open: format!("file/{}", p.to_string_lossy()).into(),
                sections: vec![],
            });
        }
        msg
    };
    super::shots::set_thumb_budget(0);
    let (view, vcx) = cx.add_window_view(|_, cx| {
        let mut m = super::data::Fixtures.thread("site-launch");
        m.items = vec![chip_item(&paths[0])];
        super::view::ThreadView::new(m, cx)
    });
    redraw(vcx);
    let first = super::shots::file_thumb(&paths[0]).expect("first thumb cached");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&first)), "control: first thumb is in atlas");
    for p in &paths[1..] {
        vcx.update(|_, cx| {
            view.update(cx, |v, cx| {
                v.set_items(vec![chip_item(p)]);
                cx.notify();
            });
        });
        redraw(vcx);
        redraw(vcx);
    }
    let still_in_atlas = vcx.update(|window, _| window.has_image_atlas_entry(&first));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!still_in_atlas, "evicted file_thumb image stayed in the GPU sprite atlas");
}

/// Closing `shots::open_full` with close animations enabled must drop the full-size image from the sprite atlas
/// after the fade-out ghost finishes (not re-upload it during the fade-out and leave it leaked).
#[gpui::test]
fn open_full_drops_atlas_entry_after_close_animation(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        cx.set_reduce_motion(false);
    });
    struct Root;
    impl Render for Root {
        fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(nova_kit::overlays::layer(cx))
        }
    }
    let (_, vcx) = cx.add_window_view(|_, _| Root);
    let t0 = Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    let shot = super::data::Shot::Image(tiny_png(99).into());
    vcx.update(|window, cx| {
        super::shots::open_full(&shot, "Screenshot".into(), window, cx);
        window.draw(cx).clear(cx);
    });
    let full = super::shots::take_last_full_image().expect("open_full rendered an image");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&full)), "control: full shot is in atlas while open");
    // Close the sheet and step through its fade-out animation (100 ms), then past completion.
    vcx.update(nova_kit::overlays::close);
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(40)));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(400)));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    nova_kit::motion::set_virtual_now(None);
    let still_in_atlas = vcx.update(|window, _| window.has_image_atlas_entry(&full));
    assert!(!still_in_atlas, "open_full image remained in the GPU sprite atlas after close fade-out finished");
}

/// `bot_cards::frame_card` must not accumulate every past PNG frame in GPUI's asset cache / sprite atlas, holds one
/// decoded frame, and decodes a new frame off the UI thread: the card keeps the previous frame until the new one is
/// ready, then the previous one leaves the atlas.
#[gpui::test]
fn bot_card_frame_drops_old_frames_from_asset_cache_and_atlas(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    struct Host {
        frame: super::bot_cards::Frame,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let cards = super::bot_cards::Cards { frame: Some(self.frame.clone()), ..Default::default() };
            let redraw: super::bot_cards::Redraw = Rc::new(|_, _| {});
            div().size_full().children(super::bot_cards::grid("scout", "Scout", &cards, redraw, window, cx))
        }
    }
    let png0 = tiny_png(10);
    let make_frame = |png: Vec<u8>| super::bot_cards::Frame {
        working: true,
        png: Some(png),
        at: "9:41".into(),
        caption: "Working".into(),
    };
    let draw = |vcx: &mut gpui::VisualTestContext| vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    let in_atlas = |vcx: &mut gpui::VisualTestContext, r: &Arc<RenderImage>| vcx.update(|window, _| window.has_image_atlas_entry(r));
    let (host, vcx) = cx.add_window_view(|_, _| Host { frame: make_frame(png0.clone()) });
    draw(vcx);
    vcx.run_until_parked();
    draw(vcx);
    let mut prev = super::bot_cards::shown_frame("scout").expect("control: the first frame is drawn");
    assert!(in_atlas(vcx, &prev), "control: the first frame is in the atlas");
    // Feed 6 newer distinct PNG frames.
    for k in 1..7u8 {
        let png_k = tiny_png(10 + k);
        vcx.update(|_, cx| host.update(cx, |h, _| h.frame = make_frame(png_k)));
        draw(vcx);
        let now = super::bot_cards::shown_frame("scout");
        assert!(now.as_ref().is_some_and(|n| Arc::ptr_eq(n, &prev)), "frame {k}: the card keeps the previous frame while the new one decodes off the UI thread");
        vcx.run_until_parked();
        draw(vcx);
        let now = super::bot_cards::shown_frame("scout").expect("the new frame is drawn");
        assert!(!Arc::ptr_eq(&now, &prev), "frame {k}: the decoded frame replaces the previous one");
        assert!(in_atlas(vcx, &now), "frame {k}: control: the new frame is in the atlas");
        assert!(!in_atlas(vcx, &prev), "frame {k}: the previous frame left the atlas");
        assert!(super::bot_cards::frames_held() <= 1, "frame {k}: one decoded frame held, not {}", super::bot_cards::frames_held());
        prev = now;
    }
    // Old PNG must not remain cached in GPUI's App asset cache (which Image::from_bytes leaks into forever).
    let gpui_img0 = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png0));
    let leaked_asset = vcx.update(|window, cx| gpui_img0.clone().get_render_image(window, cx));
    assert!(leaked_asset.is_none(), "bot_cards::frame_card leaked old PNG into GPUI Image asset cache");
}

/// Opens 16 store chats in turn, past `KEPT_VIEWS`, and reads the four maps keyed by `ThreadView`: (splits, buttons,
/// triggers, links).
fn sixteen_chats_in_turn(cx: &mut TestAppContext, tag: &str) -> [usize; 4] {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    cx.executor().allow_parking();
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let keys: Vec<String> = {
        let s = api.store.lock().unwrap();
        (0..16)
            .map(|i| {
                let t = s.create_thread(&format!("Leak chat {i}"), "claude", None).unwrap();
                s.add_message(t, "agent", "text", &format!(r#"{{"type":"text","delta":"Look at `src/file_{i}.rs`"}}"#)).unwrap();
                crate::real::thread_key(t)
            })
            .collect()
    };
    struct Host {
        key: String,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let view = super::thread(&self.key, cx);
            let id = view.entity_id();
            let _ = super::dm::trigger(id, cx);
            let body = div().size_full().child(view.clone()).child(super::more::probe(id)).into_any_element();
            crate::pages::factory::split::around(&view, body, window, cx)
        }
    }
    let (host, vcx) = cx.add_window_view(|_, _| Host { key: keys[0].clone() });
    for k in &keys {
        vcx.update(|window, cx| {
            host.update(cx, |h, _| h.key = k.clone());
            window.draw(cx).clear(cx);
        });
        vcx.run_until_parked();
    }
    // Render one final time on the last key after evictions have run.
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
    vcx.update(|_, cx| [crate::pages::factory::split::subs_len(cx), super::more::buttons_len(cx), super::dm::triggers_len(cx), super::items::link_views_len()])
}

/// Evicting `ThreadView`s past `KEPT_VIEWS` removes their entries from each global map keyed by view; one test per map,
/// so each cleanup is red on its own. Each map holds the open chat's entry (the positive control).
fn evicted_views_leave(map: usize, name: &str, cx: &mut TestAppContext) {
    let n = sixteen_chats_in_turn(cx, &format!("mem-evict-{name}"))[map];
    let cap = super::KEPT_VIEWS + 1;
    assert!(n >= 1, "control: {name} holds the open chat");
    assert!(n <= cap, "{name} leaked evicted ThreadViews: {n} > {cap}");
}

#[gpui::test]
fn evicted_thread_views_leave_splits(cx: &mut TestAppContext) {
    evicted_views_leave(0, "Splits.subs", cx);
}

#[gpui::test]
fn evicted_thread_views_leave_more_buttons(cx: &mut TestAppContext) {
    evicted_views_leave(1, "more::Buttons", cx);
}

#[gpui::test]
fn evicted_thread_views_leave_dm_triggers(cx: &mut TestAppContext) {
    evicted_views_leave(2, "dm::Triggers", cx);
}

#[gpui::test]
fn evicted_thread_views_leave_link_views(cx: &mut TestAppContext) {
    evicted_views_leave(3, "items::LINK_VIEWS", cx);
}

/// Turning a 3D model replaces its cached `RenderImage` and must drop the previous frame from the GPU sprite atlas.
#[gpui::test]
fn model_view_drops_previous_frame_from_atlas(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    struct Host {
        ws: crate::pages::surfaces::DiskWorkspace,
        pane: gpui::Entity<crate::pages::surfaces::PaneState>,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(crate::pages::surfaces::model::view(&self.pane, &self.ws, "models/rocket.glb", window, cx))
        }
    }
    let ws = crate::pages::surfaces::DiskWorkspace::fixture();
    let (host, vcx) = cx.add_window_view(|_, cx| {
        let mut s = crate::pages::surfaces::PaneState::with(None, true);
        s.model_turn = (0.0, 0.0);
        Host { ws, pane: cx.new(|_| s) }
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let first = crate::pages::surfaces::model::last_frame_image().expect("first model frame");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&first)), "control: first model frame is in atlas");

    // Rotate the model so a new RenderImage is produced.
    vcx.update(|window, cx| {
        let pane = host.read(cx).pane.clone();
        pane.update(cx, |s, _| s.model_turn = (1.2, 0.4));
        window.draw(cx).clear(cx);
    });
    let still_in_atlas = vcx.update(|window, _| window.has_image_atlas_entry(&first));
    assert!(!still_in_atlas, "previous 3D model frame stayed in the GPU sprite atlas after turning");
}

/// Clicking the sidebar profile name to edit it and pressing Escape must drop the `TextArea` entity and listener.
#[gpui::test]
fn editing_profile_name_drops_the_field_when_finished(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let at = vcx.debug_bounds("profile-name").expect("profile-name drawn").center();
    vcx.simulate_click(at, gpui::Modifiers::none());
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(nova_shell::sidebar::name_field_alive(), "control: profile name TextArea is alive while editing");
    vcx.simulate_keystrokes("escape");
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
    assert!(!nova_shell::sidebar::name_field_alive(), "profile name TextArea leaked after Escape closed editing");
}

/// Redraws every view. No platform frame follows (a window the OS does not draw gets none): a cache's sweep must run
/// on the draw alone.
fn redraw(vcx: &mut gpui::VisualTestContext) {
    vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// A Doc page with 12 images draws each from one decode; drawing it again decodes none (an image cache
/// never evicts what the frame draws).
#[gpui::test]
fn a_doc_page_with_twelve_images_decodes_each_once(cx: &mut TestAppContext) {
    use nova_data::serde_json::{json, Value};
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("doc-twelve");
    let blocks: Vec<Value> = (0..12u8)
        .map(|i| {
            let name = format!("d{i:02}.png");
            std::fs::write(dir.join(&name), tiny_png(i + 60)).unwrap();
            json!({"kind": "image", "data": {"path": name, "caption": ""}})
        })
        .collect();
    struct Host(Value, crate::pages::surfaces::doc::Ctx);
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let page = crate::pages::surfaces::doc::view("twelve", &self.0, &self.1, cx);
            crate::pages::surfaces::files::after_frame(window, cx);
            div().size_full().child(page)
        }
    }
    // Over budget from the first image: what the frame draws is the floor.
    crate::pages::surfaces::files::set_decoded_budget(0);
    let ctx = crate::pages::surfaces::doc::Ctx { folder: Some(dir.clone()), ..Default::default() };
    let (_, vcx) = cx.add_window_view(|_, _| Host(json!({"title": "Shots", "blocks": blocks}), ctx));
    let first = crate::pages::surfaces::files::decodes();
    assert_eq!(first, 12, "control: each image decodes on the first draw");
    redraw(vcx);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(crate::pages::surfaces::files::decodes() - first, 0, "the second draw of the same page decoded images again");
}

/// An expanded 20-step computer run draws 20 step shots; drawing it again decodes none.
#[gpui::test]
fn twenty_step_shots_on_screen_decode_each_once(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let steps: Vec<super::data::Step> = (0..20u8)
        .map(|i| super::data::Step {
            glyph: "cursor",
            text: format!("Step {i}").into(),
            meta: None,
            running: false,
            failed: false,
            opens: None,
            call: Some(super::data::Call { drove: Some(super::data::Drove::Computer), shot: Some(super::data::Shot::Image(tiny_png(i + 100).into())), ..Default::default() }),
        })
        .collect();
    struct Host(Vec<super::data::Step>);
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let shots: Vec<_> = self.0.iter().enumerate().filter_map(|(k, s)| super::shots::thumb_under(0, k, s, window, cx)).collect();
            div().size_full().flex().flex_col().children(shots)
        }
    }
    // Over budget from the first shot: what the frame draws is the floor.
    super::shots::set_thumb_budget(0);
    let (_, vcx) = cx.add_window_view(|_, _| Host(steps));
    let first = super::shots::thumb_decodes();
    assert_eq!(first, 20, "control: each shot decodes on the first draw");
    redraw(vcx);
    assert_eq!(super::shots::thumb_decodes() - first, 0, "the second draw of the same run decoded its shots again");
}

/// REV307B: the PNG goes A, B, then back to A while B still decodes: the card must end on A.
#[gpui::test]
fn rev307b_bot_frame_back_to_a_while_b_decodes(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    struct Host {
        frame: super::bot_cards::Frame,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let cards = super::bot_cards::Cards { frame: Some(self.frame.clone()), ..Default::default() };
            let redraw: super::bot_cards::Redraw = Rc::new(|_, _| {});
            div().size_full().children(super::bot_cards::grid("scout", "Scout", &cards, redraw, window, cx))
        }
    }
    let make_frame = |png: Vec<u8>| super::bot_cards::Frame { working: true, png: Some(png), at: "9:41".into(), caption: "Working".into() };
    let draw = |vcx: &mut gpui::VisualTestContext| vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx)
    });
    let (a, b) = (tiny_png(10), tiny_png(200));
    let (host, vcx) = cx.add_window_view(|_, _| Host { frame: make_frame(a.clone()) });
    draw(vcx);
    vcx.run_until_parked();
    draw(vcx);
    let shown_a = super::bot_cards::shown_frame("scout").expect("A shown");
    vcx.update(|_, cx| host.update(cx, |h, _| h.frame = make_frame(b.clone())));
    draw(vcx);
    vcx.update(|_, cx| host.update(cx, |h, _| h.frame = make_frame(a.clone())));
    draw(vcx);
    vcx.run_until_parked();
    draw(vcx);
    let now = super::bot_cards::shown_frame("scout").expect("a frame shown");
    assert!(Arc::ptr_eq(&now, &shown_a), "the card's data is A again, but it shows the late-decoded B");
}

/// REV307B: an idle cached view's on-screen picture is evicted and decoded again whenever a sibling view draws alone.
#[gpui::test]
fn rev307b_cached_sibling_thrashes(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("rev307b-thrash");
    std::fs::write(dir.join("a.png"), tiny_png(1)).unwrap();
    std::fs::write(dir.join("b.png"), tiny_png(2)).unwrap();
    struct Pic(std::path::PathBuf);
    impl Render for Pic {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let ws = crate::pages::surfaces::DiskWorkspace::new(self.0.parent().unwrap().to_path_buf());
            let r = crate::pages::surfaces::files::picture(&ws, self.0.file_name().unwrap().to_str().unwrap());
            crate::pages::surfaces::files::after_frame(window, cx);
            div().size_full().children(r.map(|r| gpui::img(r.0).size_full()))
        }
    }
    struct Root(gpui::Entity<Pic>, gpui::Entity<Pic>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().flex().child(div().size(gpui::px(100.)).child(self.0.clone())).child(gpui::AnyView::from(self.1.clone()).cached(gpui::StyleRefinement::default().size_full()))
        }
    }
    crate::pages::surfaces::files::set_decoded_budget(32 * 24 * 4);
    let (a_path, b_path) = (dir.join("a.png"), dir.join("b.png"));
    let (root, vcx) = cx.add_window_view(|_, cx| Root(cx.new(|_| Pic(a_path)), cx.new(|_| Pic(b_path))));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let start = crate::pages::surfaces::files::decodes();
    let busy = root.read_with(vcx, |r, _| r.0.clone());
    for _ in 0..10 {
        vcx.update(|window, cx| {
            busy.update(cx, |_, cx| cx.notify());
            window.draw(cx).clear(cx);
        });
    }
    let _ = std::fs::remove_dir_all(&dir);
    let again = crate::pages::surfaces::files::decodes() - start;
    assert_eq!(again, 0, "10 frames of the busy view decoded the idle cached view's on-screen picture {again} more times");
    assert_eq!(crate::pages::surfaces::files::decoded_len(), 2, "the idle cached view's on-screen picture left the cache");
}

/// Pictures that fail to decode count against the budget too: drawn once and then no more, 1,500 of them in the files
/// cache (64 MiB) and the thumbnail cache (32 MiB) come back within each budget at 64 KiB a failed decode.
#[gpui::test]
fn failed_decodes_count_against_the_real_budgets(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("failed-decodes");
    for i in 0..1500 {
        std::fs::write(dir.join(format!("bad{i}.png")), b"not a picture").unwrap();
    }
    struct Many(usize, std::path::PathBuf);
    impl Render for Many {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let ws = crate::pages::surfaces::DiskWorkspace::new(self.1.clone());
            for i in 0..self.0 {
                assert!(crate::pages::surfaces::files::picture(&ws, &format!("bad{i}.png")).is_none());
                assert!(super::shots::file_thumb(&self.1.join(format!("gone{i}.png"))).is_none());
            }
            crate::pages::surfaces::files::after_frame(window, cx);
            super::shots::after_frame(window, cx);
            div().size_full()
        }
    }
    let (view, vcx) = cx.add_window_view(|_, _| Many(1500, dir.clone()));
    redraw(vcx);
    vcx.update(|_, cx| view.update(cx, |v, _| v.0 = 0));
    for _ in 0..3 {
        redraw(vcx);
    }
    let _ = std::fs::remove_dir_all(&dir);
    let (files, thumbs) = (crate::pages::surfaces::files::decoded_len(), super::shots::file_thumbs_len());
    assert!(files <= (64 << 20) / (64 << 10), "{files} failed decodes kept in the files cache");
    assert!(thumbs <= (32 << 20) / (64 << 10), "{thumbs} failed decodes kept in the thumbnail cache");
}

/// A bot card whose frame goes away lets its decoded picture go, from memory and the atlas.
#[gpui::test]
fn bot_card_forgets_its_frame_when_it_goes(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    struct Host(Option<super::bot_cards::Frame>);
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let cards = super::bot_cards::Cards { frame: self.0.clone(), ..Default::default() };
            let redraw: super::bot_cards::Redraw = Rc::new(|_, _| {});
            div().size_full().children(super::bot_cards::grid("scout", "Scout", &cards, redraw, window, cx))
        }
    }
    let frame = super::bot_cards::Frame { working: true, png: Some(tiny_png(10)), at: "9:41".into(), caption: "Working".into() };
    let (host, vcx) = cx.add_window_view(|_, _| Host(Some(frame)));
    vcx.run_until_parked();
    redraw(vcx);
    let a = super::bot_cards::shown_frame("scout").expect("control: the frame is drawn");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&a)), "control: in the atlas");
    vcx.update(|_, cx| host.update(cx, |h, _| h.0 = None));
    redraw(vcx);
    vcx.run_until_parked();
    assert_eq!(super::bot_cards::frames_held(), 0, "the card holds a frame it no longer has");
    assert!(!vcx.update(|window, _| window.has_image_atlas_entry(&a)), "the gone frame stayed in the atlas");
}

/// A decoded bot frame redraws the view that shows the card, not every view in the window: a cached sibling does not
/// draw again.
#[gpui::test]
fn a_decoded_bot_frame_redraws_only_its_card(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    struct Card(Option<super::bot_cards::Frame>, Rc<std::cell::Cell<usize>>);
    impl Render for Card {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            self.1.set(self.1.get() + 1);
            let cards = super::bot_cards::Cards { frame: self.0.clone(), ..Default::default() };
            // As the chat's own Redraw does: the owner and the whole window.
            let redraw: super::bot_cards::Redraw = Rc::new(|w, _| w.refresh());
            div().size_full().children(super::bot_cards::grid("scout", "Scout", &cards, redraw, window, cx))
        }
    }
    struct Sibling(Rc<std::cell::Cell<usize>>);
    impl Render for Sibling {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            div().size_full()
        }
    }
    struct Root(gpui::Entity<Card>, gpui::Entity<Sibling>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().flex().child(gpui::AnyView::from(self.0.clone()).cached(gpui::StyleRefinement::default().size_full())).child(gpui::AnyView::from(self.1.clone()).cached(gpui::StyleRefinement::default().size_full()))
        }
    }
    let renders = Rc::new(std::cell::Cell::new(0));
    let card_renders = Rc::new(std::cell::Cell::new(0));
    let (r, cr) = (renders.clone(), card_renders.clone());
    let (root, vcx) = cx.add_window_view(|_, cx| Root(cx.new(|_| Card(None, cr)), cx.new(|_| Sibling(r))));
    let frame = super::bot_cards::Frame { working: true, png: Some(tiny_png(10)), at: "9:41".into(), caption: "Working".into() };
    let card = root.read_with(vcx, |r, _| r.0.clone());
    vcx.update(|window, cx| {
        card.update(cx, |c, cx| {
            c.0 = Some(frame);
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(super::bot_cards::shown_frame("scout").is_none(), "control: nothing decoded yet");
    let (before, card_before) = (renders.get(), card_renders.get());
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(super::bot_cards::shown_frame("scout").is_some(), "control: the frame decoded");
    assert_eq!(card_renders.get(), card_before + 1, "the decoded frame did not redraw its own card once");
    assert_eq!(renders.get(), before, "the decoded frame redrew a cached sibling view");
}

struct Rev307cPic(std::path::PathBuf);
impl Render for Rev307cPic {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let ws = crate::pages::surfaces::DiskWorkspace::new(self.0.parent().unwrap().to_path_buf());
        let r = crate::pages::surfaces::files::picture(&ws, self.0.file_name().unwrap().to_str().unwrap());
        crate::pages::surfaces::files::after_frame(window, cx);
        div().size_full().children(r.map(|r| gpui::img(r.0).size_full()))
    }
}
struct Rev307cRoot { a: gpui::Entity<Rev307cPic>, busy: gpui::Entity<Rev307cPic>, show_a: bool, cached: bool }
impl Render for Rev307cRoot {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let a: Option<gpui::AnyElement> = self.show_a.then(|| if self.cached { gpui::AnyView::from(self.a.clone()).cached(gpui::StyleRefinement::default().size_full()).into_any_element() } else { self.a.clone().into_any_element() });
        div().size_full().flex().child(div().size(gpui::px(100.)).children(a)).child(div().size(gpui::px(100.)).child(self.busy.clone()))
    }
}

fn rev307c_run(cx: &mut TestAppContext, tag: &str, cached: bool, hide: bool) -> bool {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir(tag);
    for i in 0..12u8 {
        std::fs::write(dir.join(format!("p{i}.png")), tiny_png(i + 1)).unwrap();
    }
    crate::pages::surfaces::files::set_decoded_budget(32 * 24 * 4);
    let x = dir.join("p0.png");
    let (root, vcx) = cx.add_window_view(|_, cx| Rev307cRoot { a: cx.new(|_| Rev307cPic(dir.join("p0.png"))), busy: cx.new(|_| Rev307cPic(dir.join("p1.png"))), show_a: true, cached })
    ;
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(crate::pages::surfaces::files::rev307c_held(&x), "control: X decoded");
    let a_alive = root.read_with(vcx, |r, _| r.a.clone());
    if hide {
        vcx.update(|window, cx| {
            root.update(cx, |r, cx| { r.show_a = false; cx.notify(); });
            window.draw(cx).clear(cx);
        });
    }
    let busy = root.read_with(vcx, |r, _| r.busy.clone());
    for i in 2..12u8 {
        let p = dir.join(format!("p{i}.png"));
        vcx.update(|window, cx| {
            busy.update(cx, |b, cx| { b.0 = p; cx.notify(); });
            window.draw(cx).clear(cx);
        });
    }
    let held = crate::pages::surfaces::files::rev307c_held(&x);
    drop(a_alive);
    let _ = std::fs::remove_dir_all(&dir);
    held
}

/// REV307C: a cached view still alive but out of the tree must not pin its picture.
#[gpui::test]
fn rev307c_alive_offtree_cached_view_releases(cx: &mut TestAppContext) {
    assert!(!rev307c_run(cx, "r3c-cached-off", true, true), "X stayed pinned by an alive, off-tree cached view");
}

/// REV307C: same for an uncached view.
#[gpui::test]
fn rev307c_alive_offtree_plain_view_releases(cx: &mut TestAppContext) {
    assert!(!rev307c_run(cx, "r3c-plain-off", false, true), "X stayed pinned by an alive, off-tree view");
}

/// REV307C control: a cached view still in the tree (frame reused) keeps X.
#[gpui::test]
fn rev307c_ontree_cached_view_keeps(cx: &mut TestAppContext) {
    assert!(rev307c_run(cx, "r3c-cached-on", true, false), "X evicted while its cached view is on screen");
}

/// REV307C: a chip thumbnail drawn by a view that never calls shots::after_frame (doc_chip outside product_files).
#[gpui::test]
fn rev307c_file_thumbs_without_after_frame_never_sweep(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("r3c-chips");
    for i in 0..40u8 {
        std::fs::write(dir.join(format!("c{i}.png")), tiny_png(i)).unwrap();
    }
    struct Chips(std::path::PathBuf, u8);
    impl Render for Chips {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            let r = super::shots::file_thumb(&self.0.join(format!("c{}.png", self.1)));
            div().size_full().children(r.map(|r| gpui::img(ImageSource::Render(r)).size_full()))
        }
    }
    super::shots::rev307c_file_thumb_budget(32 * 24 * 4);
    let (v, vcx) = cx.add_window_view(|_, _| Chips(dir.clone(), 0));
    let start = super::shots::file_thumbs_len();
    for i in 0..40u8 {
        vcx.update(|window, cx| {
            v.update(cx, |c, cx| { c.1 = i; cx.notify(); });
            window.draw(cx).clear(cx);
        });
    }
    let _ = std::fs::remove_dir_all(&dir);
    let held = super::shots::file_thumbs_len() - start;
    // 40 distinct 32x24 pictures, 3 KiB each: far under the 32 MiB budget, so count the sweeps instead.
    assert!(held <= 2, "held {held} thumbnails over a one-picture budget: FILE_THUMBS never swept");
}

/// REV307C: a key asked for after the view's after_frame (doc_chip after product_files in one render) is not owned by
/// that view; once its cached frame is reused, the picture is evicted while on screen.
#[gpui::test]
fn rev307c_key_after_after_frame_is_evicted_on_screen(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("r3c-order");
    for i in 0..12u8 {
        std::fs::write(dir.join(format!("p{i}.png")), tiny_png(i + 1)).unwrap();
    }
    struct Two(std::path::PathBuf);
    impl Render for Two {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let ws = crate::pages::surfaces::DiskWorkspace::new(self.0.clone());
            let a = crate::pages::surfaces::files::picture(&ws, "p0.png");
            crate::pages::surfaces::files::after_frame(window, cx);
            let b = crate::pages::surfaces::files::picture(&ws, "p1.png");
            div().size_full().children(a.map(|r| gpui::img(r.0).size_full())).children(b.map(|r| gpui::img(r.0).size_full()))
        }
    }
    struct Root(gpui::Entity<Two>, gpui::Entity<Rev307cPic>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().flex().child(div().size(gpui::px(100.)).child(gpui::AnyView::from(self.0.clone()).cached(gpui::StyleRefinement::default().size_full()))).child(div().size(gpui::px(100.)).child(self.1.clone()))
        }
    }
    crate::pages::surfaces::files::set_decoded_budget(32 * 24 * 4);
    let (root, vcx) = cx.add_window_view(|_, cx| Root(cx.new(|_| Two(dir.clone())), cx.new(|_| Rev307cPic(dir.join("p2.png")))));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let busy = root.read_with(vcx, |r, _| r.1.clone());
    for i in 3..12u8 {
        let p = dir.join(format!("p{i}.png"));
        vcx.update(|window, cx| {
            busy.update(cx, |b, cx| { b.0 = p; cx.notify(); });
            window.draw(cx).clear(cx);
        });
    }
    let (a, b) = (crate::pages::surfaces::files::rev307c_held(&dir.join("p0.png")), crate::pages::surfaces::files::rev307c_held(&dir.join("p1.png")));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(a, "control: the picture asked before after_frame stays");
    assert!(b, "the picture asked after after_frame was evicted while its cached view is on screen");
}
