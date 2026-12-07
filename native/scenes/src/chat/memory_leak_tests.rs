//! Memory leak regression tests: image caches and GPU sprite atlas entries must evict and drop,
//! and global maps/subscriptions keyed by `ThreadView` must clean up when evicted views drop.
#![cfg(test)]
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, img, AppContext, ImageSource, IntoElement, ParentElement, Render, RenderImage, Styled, TestAppContext, Window};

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

/// Opening more images than the files viewer cache holds evicts old entries and drops them from the GPU sprite atlas.
#[gpui::test]
fn files_decoded_cache_evicts_and_drops_atlas_entries(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let dir = temp_dir("files-cache");
    for i in 0..12u8 {
        std::fs::write(dir.join(format!("p{i:02}.png")), tiny_png(i + 1)).unwrap();
    }
    struct Host {
        ws: crate::pages::surfaces::DiskWorkspace,
        file: String,
        pane: gpui::Entity<crate::pages::surfaces::PaneState>,
    }
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let f = self.file.clone();
            self.pane.update(cx, |s, _| {
                s.sample = false;
                s.file = f.into();
            });
            div().size_full().child(crate::pages::surfaces::files::view(&self.pane, &self.ws, window, cx))
        }
    }
    let ws = crate::pages::surfaces::DiskWorkspace::new(dir.clone());
    let (host, vcx) = cx.add_window_view(|_, cx| {
        let mut s = crate::pages::surfaces::PaneState::with(None, false);
        s.sample = true;
        s.file = "p00.png".into();
        let pane = cx.new(|_| s);
        Host { ws, file: "p00.png".into(), pane }
    });
    let first = vcx.update(|window, cx| {
        let pane = host.read(cx).pane.clone();
        pane.update(cx, |s, _| s.sample = true);
        host.update(cx, |h, _| h.file = "p00.png".into());
        // Use picture() through files::view so p00.png enters the cache and GPU sprite atlas.
        let src = crate::pages::surfaces::files::picture(&host.read(cx).ws, "p00.png").expect("p00 decoded");
        let ImageSource::Render(r) = src.0 else { panic!("expected RenderImage") };
        window.draw(cx).clear(cx);
        r
    });
    // Render p00 directly once so we are sure it uploaded to the sprite atlas.
    struct Show(Option<Arc<RenderImage>>);
    impl Render for Show {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            match &self.0 {
                Some(r) => div().size_full().child(img(ImageSource::Render(r.clone())).size_full()),
                None => div().size_full(),
            }
        }
    }
    let (show, vcx2) = cx.add_window_view(|_, _| Show(Some(first.clone())));
    vcx2.update(|window, cx| window.draw(cx).clear(cx));
    assert!(vcx2.update(|window, _| window.has_image_atlas_entry(&first)), "control: first image is in the atlas");

    // Now open 11 more distinct images in the same window via files::view.
    let ws2 = crate::pages::surfaces::DiskWorkspace::new(dir.clone());
    for i in 1..12u8 {
        let name = format!("p{i:02}.png");
        vcx2.update(|window, cx| {
            let mut s = crate::pages::surfaces::PaneState::with(None, true);
            s.file = name.clone().into();
            let pane = cx.new(|_| s);
            let _ = crate::pages::surfaces::files::view(&pane, &ws2, window, cx);
            let img_r = crate::pages::surfaces::files::picture(&ws2, &name).map(|(src, _, _)| match src {
                ImageSource::Render(r) => r,
                _ => panic!("expected RenderImage"),
            });
            show.update(cx, |v, _| v.0 = img_r);
            window.draw(cx).clear(cx);
        });
    }
    let len = crate::pages::surfaces::files::decoded_cache_len();
    let still_in_atlas = vcx2.update(|window, _| window.has_image_atlas_entry(&first));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(len <= 8, "files::decoded cache grew unboundedly to {len} entries");
    assert!(!still_in_atlas, "evicted files::decoded image stayed in the GPU sprite atlas");
}

/// Evicting old attachment thumbnails from `shots::file_thumb` drops them from the GPU sprite atlas.
#[gpui::test]
fn file_thumb_eviction_drops_atlas_entries(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let dir = temp_dir("file-thumbs");
    let paths: Vec<std::path::PathBuf> = (0..54u8)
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
    let (view, vcx) = cx.add_window_view(|_, cx| {
        let mut m = super::data::Fixtures.thread("site-launch");
        m.items = vec![chip_item(&paths[0])];
        super::view::ThreadView::new(m, cx)
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let first = super::shots::file_thumb(&paths[0]).expect("first thumb cached");
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&first)), "control: first thumb is in atlas");
    for p in &paths[1..] {
        vcx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.set_items(vec![chip_item(p)]);
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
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
        fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let cards = super::bot_cards::Cards { frame: Some(self.frame.clone()), ..Default::default() };
            let redraw: super::bot_cards::Redraw = Rc::new(|_, _| {});
            div().size_full().children(super::bot_cards::grid("scout", "Scout", &cards, redraw, cx))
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
    let mut prev = super::bot_cards::shown_frame().expect("control: the first frame is drawn");
    assert!(in_atlas(vcx, &prev), "control: the first frame is in the atlas");
    // Feed 6 newer distinct PNG frames.
    for k in 1..7u8 {
        let png_k = tiny_png(10 + k);
        vcx.update(|_, cx| host.update(cx, |h, _| h.frame = make_frame(png_k)));
        draw(vcx);
        let now = super::bot_cards::shown_frame();
        assert!(now.as_ref().is_some_and(|n| Arc::ptr_eq(n, &prev)), "frame {k}: the card keeps the previous frame while the new one decodes off the UI thread");
        vcx.run_until_parked();
        draw(vcx);
        let now = super::bot_cards::shown_frame().expect("the new frame is drawn");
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

/// Replacing a browser tab's screenshot drops the previous `RenderImage` from the GPU sprite atlas.
#[gpui::test]
fn browser_tabs_drops_replaced_screenshot_from_atlas(cx: &mut TestAppContext) {
    use crate::pages::surfaces::real::Frame;
    cx.update(nova_kit::theme::init);
    let make_img = |seed: u8| {
        let mut rgba = image::RgbaImage::new(32, 24);
        for p in rgba.pixels_mut() {
            *p = image::Rgba([seed, seed.wrapping_mul(3), 200, 255]);
        }
        Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
    };
    let img1 = make_img(11);
    let img2 = make_img(22);
    struct Host(gpui::Entity<crate::pages::surfaces::PaneState>);
    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(crate::pages::surfaces::remote::browser_in_pane(&self.0, window, cx))
        }
    }
    let (host, vcx) = cx.add_window_view(|_, cx| {
        let mut s = crate::pages::surfaces::PaneState::with(None, false);
        s.browser_tabs.step("run-1", || nova_kit::icons::Mark::Lead, Frame { url: "https://a.test".into(), title: "A".into(), action: "open".into(), image: Some(img1.clone()) }, 1);
        Host(cx.new(|_| s))
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(vcx.update(|window, _| window.has_image_atlas_entry(&img1)), "control: first browser shot in atlas");
    vcx.update(|window, cx| {
        let pane = host.read(cx).0.clone();
        pane.update(cx, |s, _| {
            s.browser_tabs.shot("run-1", 1, Some(img2.clone()));
        });
        window.draw(cx).clear(cx);
    });
    let still_in_atlas = vcx.update(|window, _| window.has_image_atlas_entry(&img1));
    assert!(!still_in_atlas, "replaced browser tab screenshot stayed in the GPU sprite atlas");
}

/// Redraws every view, then runs what the frame asked for after it (a cache's sweep).
fn redraw(vcx: &mut gpui::VisualTestContext) {
    vcx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window.simulate_next_frame(cx);
    });
}

/// Review 307: a Doc page with 12 images draws each from one decode; drawing it again decodes none (an image cache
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
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().size_full().child(crate::pages::surfaces::doc::view("twelve", &self.0, &self.1, cx))
        }
    }
    let ctx = crate::pages::surfaces::doc::Ctx { folder: Some(dir.clone()), ..Default::default() };
    let (_, vcx) = cx.add_window_view(|_, _| Host(json!({"title": "Shots", "blocks": blocks}), ctx));
    vcx.update(|window, cx| window.simulate_next_frame(cx));
    let first = crate::pages::surfaces::files::decodes();
    assert_eq!(first, 12, "control: each image decodes on the first draw");
    redraw(vcx);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(crate::pages::surfaces::files::decodes() - first, 0, "the second draw of the same page decoded images again");
}

/// Review 307: an expanded 20-step computer run draws 20 step shots; drawing it again decodes none.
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
    let (_, vcx) = cx.add_window_view(|_, _| Host(steps));
    vcx.update(|window, cx| window.simulate_next_frame(cx));
    let first = super::shots::thumb_decodes();
    assert_eq!(first, 20, "control: each shot decodes on the first draw");
    redraw(vcx);
    assert_eq!(super::shots::thumb_decodes() - first, 0, "the second draw of the same run decoded its shots again");
}
