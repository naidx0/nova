//! Pages beside any chat (pages-share-plan slice 3): a Page chip in a Pilot's DM opens the Page in the DM's own side
//! pane, the DM kept on the left and its route unchanged; never the coding layout.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_shell::{Chrome, Route};

use crate::Nova;

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn frame(nova: &Entity<Nova>, vcx: &mut VisualTestContext) {
    nova.update(vcx, |_, cx| cx.notify());
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
    // A pane slides in and a menu grows (round 2, lane M): the frame above starts the motion; wait it out and read
    // the frame where it lands.
    nova_kit::motion::run_out();
    nova.update(vcx, |_, cx| cx.notify());
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn page() -> nova_data::serde_json::Value {
    nova_data::serde_json::json!({"title": "Your week", "blocks": [
        {"kind": "stats", "data": {"items": [{"k": "Tasks", "v": "41"}]}},
        {"kind": "quote", "data": {"text": "Ship the small thing.", "by": "Launch plan"}}
    ]})
}

#[gpui::test]
fn a_page_chip_in_a_pilot_dm_opens_beside_the_dm(cx: &mut TestAppContext) {
    let api = boot("page-panel-dm", cx);
    let mate = api
        .teammate_save(
            Draft {
                name: "Scout".into(),
                agent: "claude".into(),
                ..Draft::default()
            },
            None,
            None,
        )
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .add_message(dm, "user", "text", "how did my week go")
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .add_artifact(
            dm,
            "week",
            "Your week",
            "",
            "page",
            "page",
            &page().to_string(),
        )
        .unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views
                .into_iter()
                .find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    assert!(view.read_with(vcx, |v, _| v.model.kind.direct()));
    vcx.update(|window, cx| {
        super::items::open_link(
            super::items::Link::Chip("artifact/week"),
            &view.downgrade(),
            window,
            cx,
        )
    });
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert_eq!(
        nova.read_with(vcx, |n, _| n.route.clone()),
        start,
        "the DM stays: no coding layout"
    );
    assert!(
        vcx.debug_bounds("page-panel").is_some(),
        "the Page's pane is beside the DM"
    );
    assert!(
        vcx.debug_bounds("page-view").is_some(),
        "the Page is drawn natively in it"
    );
    assert!(vcx.debug_bounds("page-block-1").is_some(), "every block");
    let p = view
        .read_with(vcx, |v, _| v.page_panel.clone())
        .expect("the pane holds the Page");
    assert_eq!(
        (p.thread_id, p.key.as_str(), p.title.as_ref()),
        (dm, "week", "Your week")
    );
    // Close puts the DM back alone.
    let close = vcx.debug_bounds("page-panel-close").unwrap().center();
    vcx.simulate_click(close, gpui::Modifiers::none());
    frame(&nova, vcx);
    assert!(view.read_with(vcx, |v, _| v.page_panel.is_none()));
    assert!(vcx.debug_bounds("page-panel").is_none());
}

/// A chip that is not a page (a markdown note) keeps its usual way in a DM.
#[gpui::test]
fn a_dm_chip_that_is_not_a_page_is_left_alone(cx: &mut TestAppContext) {
    let api = boot("page-panel-md", cx);
    let mate = api
        .teammate_save(
            Draft {
                name: "Iris".into(),
                agent: "claude".into(),
                ..Draft::default()
            },
            None,
            None,
        )
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    api.store
        .lock()
        .unwrap()
        .add_artifact(dm, "note", "Note", "", "doc", "markdown", "# Note")
        .unwrap();
    assert!(cx
        .update(|cx| super::page_panel::beside(dm, "note", cx))
        .is_none());
    assert!(cx.update(|cx| super::page_panel::beside(dm, "missing", cx)).is_none());
}

/// Panes-plan slices 1 and 2: Details and a Page stand open together beside a DM, newest on the right; each head sits
/// in the top bar's row beside the Pilot's pill, which centres over the chat; an X closes only its pane and Escape
/// closes the newest.
#[gpui::test]
fn details_and_a_page_stand_open_together_with_their_heads_in_the_top_bar(cx: &mut TestAppContext) {
    let api = boot("panes-two", cx);
    let mate = api
        .teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None)
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_artifact(dm, "week", "Your week", "", "page", "page", &page().to_string()).unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    vcx.update(|_, cx| view.update(cx, |v, cx| v.toggle_details(cx)));
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip("artifact/week"), &view.downgrade(), window, cx));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    use super::side::Side;
    assert_eq!(view.read_with(vcx, |v, _| v.sides()), vec![Side::Details, Side::Page], "both open, the Page newest");
    let (d, p) = (vcx.debug_bounds("side-details").expect("Details"), vcx.debug_bounds("side-page").expect("the Page"));
    assert!(d.right() <= p.left() + gpui::px(1.), "the newest on the right: {d:?} {p:?}");
    // The heads sit in the top bar's row, above where the panes' bodies start.
    let bar = nova_kit::units::HEADER_H;
    for sel in ["page-panel-close", "details-close", "page-panel-send"] {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        assert!(f32::from(b.bottom()) <= bar + 1.0, "{sel} in the top bar: {b:?}");
    }
    // The Pilot's pill centres over the chat column, clear of the panes' heads.
    let pill = vcx.debug_bounds("dm-title").or_else(|| vcx.debug_bounds("top-bar")).expect("the pill");
    assert!(pill.right() < d.left(), "the pill is over the chat: {pill:?} {d:?}");
    // X closes only its pane.
    let x = vcx.debug_bounds("details-close").unwrap().center();
    vcx.simulate_click(x, gpui::Modifiers::none());
    frame(&nova, vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.sides()), vec![Side::Page]);
    // Escape closes the newest.
    vcx.update(|_, cx| view.update(cx, |v, cx| v.toggle_details(cx)));
    frame(&nova, vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.sides()), vec![Side::Page, Side::Details], "reopened, Details is newest");
    vcx.update(|window, cx| {
        let f = view.read(cx).composer.read(cx).area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx);
    });
    frame(&nova, vcx);
    vcx.simulate_keystrokes("escape");
    frame(&nova, vcx);
    assert_eq!(view.read_with(vcx, |v, _| v.sides()), vec![Side::Page], "Escape closed the newest");
}

/// An HTML artifact in a DM opens in the DM's own pane (a web view with the app's tokens; in a
/// build with no web view, a line and Open in browser), never the coding layout.
#[gpui::test]
fn an_html_page_in_a_dm_opens_in_its_pane(cx: &mut TestAppContext) {
    let api = boot("page-panel-html", cx);
    let mate = api
        .teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None)
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "show my usage").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "usage", "Your usage", "", "html", "html", "<h1>Usage</h1>").unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip("artifact/usage"), &view.downgrade(), window, cx));
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), start, "the DM stays");
    let p = view.read_with(vcx, |v, _| v.page_panel.clone()).expect("the pane holds the page");
    assert_eq!((p.key.as_str(), p.html.as_deref()), ("usage", Some("<h1>Usage</h1>")));
    assert!(vcx.debug_bounds("page-panel-web").is_some(), "the page's place in the pane");
    assert!(vcx.debug_bounds("page-panel-close").is_some(), "with its head");
}

/// Dropped PDFs, images and videos go at the Page's end, each copied into the chat's folder under
/// its own name (a number added when that name holds another file; the same file twice is one copy); anything else is
/// left out.
#[test]
fn dropped_files_become_blocks_copied_into_the_folder() {
    let root = std::env::temp_dir().join(format!("page-drop-{}-{}", std::process::id(), line!()));
    let _ = std::fs::remove_dir_all(&root);
    let (outside, folder) = (root.join("Downloads"), root.join("chat"));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(outside.join("hero.png"), b"new hero").unwrap();
    std::fs::write(folder.join("hero.png"), b"older hero").unwrap();
    std::fs::write(outside.join("brief.PDF"), b"%PDF").unwrap();
    std::fs::write(outside.join("notes.txt"), b"words").unwrap();
    std::fs::write(folder.join("clip.mp4"), b"mp4").unwrap();
    let files = vec![outside.join("hero.png"), outside.join("notes.txt"), outside.join("brief.PDF"), folder.join("clip.mp4")];
    let (grown, added) = super::page_panel::with_dropped(&page(), &files, Some(&folder));
    assert_eq!(added, 3, "the text file is left out");
    let tail: Vec<(String, String)> = grown["blocks"].as_array().unwrap()[2..]
        .iter()
        .map(|b| (b["kind"].as_str().unwrap().into(), b["data"]["path"].as_str().unwrap().into()))
        .collect();
    assert_eq!(
        tail,
        vec![("image".into(), "hero 2.png".into()), ("pdf".into(), "brief.PDF".into()), ("video".into(), "clip.mp4".into())]
    );
    assert_eq!(std::fs::read(folder.join("hero 2.png")).unwrap(), b"new hero", "copied beside the older one");
    assert_eq!(std::fs::read(folder.join("hero.png")).unwrap(), b"older hero", "the older one untouched");
    assert!(nova_data::sequence_core::artifacts::check_page(&grown).is_ok());
    // The same file again is the copy already there.
    let (again, _) = super::page_panel::with_dropped(&grown, &files[..1], Some(&folder));
    assert_eq!(again["blocks"].as_array().unwrap().last().unwrap()["data"]["path"], "hero 2.png");
    assert!(!folder.join("hero 3.png").exists());
    // No folder: the block names the file where it is.
    let (loose, _) = super::page_panel::with_dropped(&page(), &files[..1], None);
    assert_eq!(loose["blocks"][2]["data"]["path"].as_str().unwrap(), outside.join("hero.png").to_string_lossy());
    let _ = std::fs::remove_dir_all(&root);
}

/// A file dropped on the Page's pane is saved as the Page's next version and drawn at once.
#[gpui::test]
fn a_file_dropped_on_the_page_pane_saves_the_next_version(cx: &mut TestAppContext) {
    let api = boot("page-panel-drop", cx);
    let mate = api
        .teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None)
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_artifact(dm, "week", "Your week", "", "page", "page", &page().to_string()).unwrap();
    let dir = std::env::temp_dir().join(format!("page-drop-pane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brief.pdf"), b"%PDF").unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip("artifact/week"), &view.downgrade(), window, cx));
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    let at = vcx.debug_bounds("page-panel").expect("the pane").center();
    vcx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: gpui::ExternalPaths(vec![dir.join("brief.pdf")].into()) });
    vcx.simulate_event(gpui::FileDropEvent::Submit { position: at });
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    let versions: Vec<_> = api.store.lock().unwrap().artifacts(dm).unwrap().into_iter().filter(|a| a.key == "week").collect();
    assert_eq!(versions.len(), 2, "the next version");
    let newest: nova_data::serde_json::Value =
        crate::json_from_str(&versions.iter().max_by_key(|a| a.version).unwrap().content).unwrap();
    assert_eq!(newest["blocks"].as_array().unwrap().last().unwrap()["kind"], "pdf");
    let shown = view.read_with(vcx, |v, _| v.page_panel.clone()).unwrap();
    assert_eq!(shown.page["blocks"].as_array().unwrap().len(), 3, "the pane shows it at once");
    assert!(vcx.debug_bounds("page-block-2").is_some(), "drawn");
    let _ = std::fs::remove_dir_all(&dir);
}

fn view_of(id: i64, vcx: &mut VisualTestContext) -> Entity<super::view::ThreadView> {
    vcx.update(|_, cx| {
        let views: Vec<_> = super::store(cx).views.values().cloned().collect();
        views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(id))
    })
    .expect("the conversation's view")
}

fn chip(view: &Entity<super::view::ThreadView>, key: &str, vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip(key), &view.downgrade(), window, cx));
}

/// Draws frames on the test clock until `done` holds, at most 30 s: a coding thread's pane and its Preview read the
/// store on real threads, which a loaded machine (the whole suite at once) finishes frames later than an idle one.
fn until(nova: &Entity<Nova>, vcx: &mut VisualTestContext, what: &str, done: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..300 {
        if done(vcx) {
            return;
        }
        vcx.executor().advance_clock(std::time::Duration::from_millis(100));
        frame(nova, vcx);
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let route = nova.read_with(vcx, |n, _| n.route.clone());
    let drawn: Vec<&str> = ["pane-chat", "pane-close", "hdr-panels", "side-page", "side-details", "preview-page", "preview-web", "preview-failed", "preview-settling", "thread-skeleton", "page-panel"]
        .into_iter()
        .filter(|s| vcx.debug_bounds(s).is_some())
        .collect();
    let size = vcx.update(|w, _| w.viewport_size());
    let pane = vcx.update(|w, cx| crate::pages::surfaces::frame::shown_pane(w).map(|st| crate::pages::surfaces::real::read_state(st.read(cx))));
    panic!("{what}: not seen in 30 s (route {route:?}, drawn {drawn:?}, window {size:?}, pane {pane:?})");
}

/// A page a Pilot wrote, in a DM or a channel, opened in the outside browser; it belongs side by side with the
/// conversation. A page file chip opens beside the conversation on both surfaces, the route
/// kept; one in the channel's folder is kept as its page, one outside (a scratch folder) is copied into the artifact store as a snapshot.
#[gpui::test]
fn a_page_file_chip_opens_beside_a_pilot_dm_and_a_channel(cx: &mut TestAppContext) {
    let api = boot("page-panel-file", cx);
    let dir = std::env::temp_dir().join(format!("page-panel-file-{}", std::process::id()));
    let (site, scratch) = (dir.join("site"), dir.join("scratch"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(site.join("brief.html"), "<h1>Brief</h1>").unwrap();
    std::fs::write(scratch.join("overview.html"), "<h1>Overview</h1>").unwrap();
    let mate = api.teammate_save(Draft { name: "Lead".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "make me a page").unwrap();
    let channel = api.create_thread("Brief".into(), "claude".into(), Some("project".into()), Some(site.to_string_lossy().into_owned()), None).unwrap();
    api.store.lock().unwrap().add_message(channel, "user", "text", "make me a page").unwrap();

    let outside = format!("file/{}", scratch.join("overview.html").display());
    for (start, id, key, kept) in [
        (Route::Dm(mate.id.clone().into()), dm, outside.clone(), true),
        (Route::Channel(crate::real::thread_key(channel).into()), channel, "file/brief.html".to_string(), true),
        (Route::Channel(crate::real::thread_key(channel).into()), channel, outside.clone(), true),
    ] {
        let (nova, vcx) = cx.add_window_view({
            let r = start.clone();
            move |_, _| Nova::new(r, Chrome::Mac)
        });
        for _ in 0..3 {
            frame(&nova, vcx);
        }
        let view = view_of(id, vcx);
        assert!(!view.read_with(vcx, |v, _| v.coding), "control: {start:?} is a conversation, not a coding thread");
        chip(&view, &key, vcx);
        for _ in 0..2 {
            frame(&nova, vcx);
        }
        assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), start, "{key}: the conversation stays");
        let p = view.read_with(vcx, |v, _| v.page_panel.clone()).unwrap_or_else(|| panic!("{key}: the page beside {start:?}"));
        assert!(p.html.is_some(), "{key}: drawn as the page");
        // The file's name: a Windows path in the key is written with back slashes, so it is not the text after the last '/'.
        let file = std::path::Path::new(key.strip_prefix("file/").unwrap()).file_name().unwrap().to_string_lossy().into_owned();
        let stored = api.store.lock().unwrap().artifacts(id).unwrap().iter().any(|a| a.kind == "html" && a.key.ends_with(&file));
        assert_eq!(stored, kept, "{key}: kept as the artifact snapshot");
        vcx.update(|w, _| w.remove_window());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The same rule on a coding thread: its folder's page opens in its Preview, one outside it is snapshotted beside the
/// chat; neither falls through to the system application.
#[gpui::test]
fn a_page_file_chip_stays_in_nova_on_a_coding_thread(cx: &mut TestAppContext) {
    use crate::pages::surfaces::{real_route, Open, PreviewOf};

    let api = boot("page-panel-coding", cx);
    // A coding surface reads its real panes off seq-shell's runtime threads.
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("page-panel-coding-{}", std::process::id()));
    let (site, scratch) = (dir.join("site"), dir.join("scratch"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(site.join("brief.html"), "<h1>Brief</h1>").unwrap();
    std::fs::write(scratch.join("overview.html"), "<h1>Overview</h1>").unwrap();
    let (channel, thread) = {
        let s = api.store.lock().unwrap();
        let channel = s.create_thread("Brief", "claude", None).unwrap();
        let thread = s.create_thread("Build the brief", "claude", Some(channel)).unwrap();
        s.set_thread_project(thread, Some(&site.to_string_lossy())).unwrap();
        (channel, thread)
    };
    let start = Route::Thread(
        crate::real::thread_key(channel).into(),
        crate::real::thread_key(thread).into(),
    );
    let outside = format!("file/{}", scratch.join("overview.html").display());
    for (key, preview) in [
        ("file/brief.html".to_string(), true),
        (outside, false),
    ] {
        let (nova, vcx) = cx.add_window_view({
            let r = start.clone();
            move |_, _| Nova::new(r, Chrome::Mac)
        });
        for _ in 0..3 {
            frame(&nova, vcx);
        }
        let view = view_of(thread, vcx);
        assert!(view.read_with(vcx, |v, _| v.coding), "control: the thread route is a coding thread");
        chip(&view, &key, vcx);
        for _ in 0..2 {
            frame(&nova, vcx);
        }
        if preview {
            assert_eq!(
                nova.read_with(vcx, |n, _| n.route.clone()),
                real_route(thread, &Open::Preview(PreviewOf::Desktop)),
                "{key}: the folder page opens in the thread's Preview"
            );
        } else {
            assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), start, "{key}: the conversation stays");
            let p = view.read_with(vcx, |v, _| v.page_panel.clone()).unwrap_or_else(|| panic!("{key}: the page beside the coding thread"));
            assert!(p.html.is_some(), "{key}: drawn as the page");
        }
        vcx.update(|w, _| w.remove_window());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The link's extension is never trusted: a symlink is followed far enough to prove its target is itself a page;
/// a symlink to a non-page is refused before its bytes are read.
#[cfg(unix)]
#[test]
fn a_page_symlink_opens_only_when_its_target_is_a_page() {
    let dir = std::env::temp_dir().join(format!("page-panel-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.html"), "<h1>Secret</h1>").unwrap();
    std::fs::write(dir.join("token"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.join("secret.html"), dir.join("page-link.html")).unwrap();
    std::os::unix::fs::symlink(dir.join("token"), dir.join("token-link.html")).unwrap();
    assert_eq!(
        super::page_panel::canonical_page(&dir.join("page-link.html")).unwrap(),
        std::fs::canonicalize(dir.join("secret.html")).unwrap()
    );
    assert!(super::page_panel::canonical_page(&dir.join("token-link.html")).is_none());
    assert!(super::page_panel::canonical_page(&dir.join("token")).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A coding thread with its code pane shut and a page open beside it drew the bar's own
/// buttons (More, Details, the work panel's code glyph) under the page's head at the top right, the X over the code
/// glyph, code showing behind it. They stand left of the page's head, over the chat, as in a DM.
#[gpui::test]
fn a_shut_coding_threads_bar_buttons_stand_clear_of_a_page_beside_it(cx: &mut TestAppContext) {
    let api = boot("page-head-coding", cx);
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("page-head-coding-{}", std::process::id()));
    let (site, scratch) = (dir.join("site"), dir.join("scratch"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("overview.html"), "<h1>Overview</h1>").unwrap();
    let (channel, thread) = {
        let s = api.store.lock().unwrap();
        let channel = s.create_thread("Brief", "claude", None).unwrap();
        let thread = s.create_thread("Build the brief", "claude", Some(channel)).unwrap();
        s.set_thread_project(thread, Some(&site.to_string_lossy())).unwrap();
        (channel, thread)
    };
    let start = Route::Thread(crate::real::thread_key(channel).into(), crate::real::thread_key(thread).into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    if let Some(close) = vcx.debug_bounds("pane-close") {
        vcx.simulate_click(close.center(), gpui::Modifiers::none());
        for _ in 0..2 {
            frame(&nova, vcx);
        }
    }
    let view = view_of(thread, vcx);
    chip(&view, &format!("file/{}", scratch.join("overview.html").display()), vcx);
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let head = vcx.debug_bounds("side-head-page").expect("the page's head in the bar");
    // Contract change (the </> header button is dropped, Code is in the + menu): the + stands where the reopen stood.
    let reopen = vcx.debug_bounds("hdr-panels").expect("control: the code pane is shut, its + in the bar");
    for sel in ["hdr-panels", "hdr-pane", "hdr-thread-more"] {
        if let Some(b) = vcx.debug_bounds(sel) {
            assert!(b.right() <= head.left() + gpui::px(1.), "{sel} under the page's head: {b:?} {head:?} (reopen {reopen:?})");
        }
    }
    vcx.update(|w, _| w.remove_window());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Pilot's DM can make a page too. A Pilot's `artifact {open: true}` in its DM
/// (`thread://open`) moved the person to a coding layout of the DM's thread. The page opens beside the DM instead, the
/// DM kept, as a page chip does there.
#[gpui::test]
fn a_pilots_open_page_in_its_dm_opens_beside_the_dm(cx: &mut TestAppContext) {
    let api = boot("page-open-dm", cx);
    cx.executor().allow_parking();
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "make me a page to read").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "week", "Your week", "", "page", "page", &page().to_string()).unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    api.events.emit("thread://open", nova_data::serde_json::json!({ "thread_id": dm, "surface": "preview", "key": "week", "version": 1 }));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), start, "the DM stays: no coding layout");
    let p = view_of(dm, vcx).read_with(vcx, |v, _| v.page_panel.clone()).expect("the page opens beside the DM");
    assert_eq!(p.key, "week");
}

/// A page opened beside the Preview can still be closed. A page
/// beside a coding thread, then its code pane open on the Preview: the page keeps a close the person can press, and
/// nothing of the page's column lies over the Preview's own buttons (its reload, Open in browser and the pane's close).
#[gpui::test]
fn a_page_beside_a_coding_thread_keeps_its_close_and_leaves_the_previews_buttons_free(cx: &mut TestAppContext) {
    let api = boot("page-beside-preview", cx);
    cx.executor().allow_parking();
    let dir = nova_data::testing::TestDir::new("page-beside-preview");
    let (site, scratch) = (dir.path().join("site"), dir.path().join("scratch"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("overview.html"), "<h1>Overview</h1>").unwrap();
    let (channel, thread) = {
        let s = api.store.lock().unwrap();
        let channel = s.create_thread("Brief", "claude", None).unwrap();
        let thread = s.create_thread("Build the brief", "claude", Some(channel)).unwrap();
        s.set_thread_project(thread, Some(&site.to_string_lossy())).unwrap();
        s.add_artifact(thread, "tree", "Tree", "", "html", "html", "<h1>Tree</h1>").unwrap();
        (channel, thread)
    };
    let start = Route::Thread(crate::real::thread_key(channel).into(), crate::real::thread_key(thread).into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    // A stored sub-thread opens whole, its code pane shut (main's contract). Contract change (the </> header button is dropped, Code is in the + menu).
    until(&nova, vcx, "control: the thread opens with its code pane shut", |vcx| vcx.debug_bounds("hdr-panels").is_some() && vcx.debug_bounds("pane-close").is_none());
    let view = view_of(thread, vcx);
    chip(&view, &format!("file/{}", scratch.join("overview.html").display()), vcx);
    until(&nova, vcx, "control: the page opens beside the shut thread", |vcx| vcx.debug_bounds("side-page").is_some());
    vcx.update(|w, cx| crate::pages::surfaces::go(crate::pages::surfaces::real_route(thread, &crate::pages::surfaces::Open::Preview(crate::pages::surfaces::PreviewOf::Desktop)), w, cx));
    // The web view's place, not the view: a test window hosts no native web view, so a build with the webview (the
    // gate's, `-p sequence` turns it on) draws the page for one frame and then says it could not open it.
    until(&nova, vcx, "control: the code pane opens on the Preview's page", |vcx| vcx.debug_bounds("pane-close").is_some() && vcx.debug_bounds("preview-web").is_some());
    #[cfg(not(feature = "webview"))]
    assert!(vcx.debug_bounds("preview-page").is_some(), "without the webview the Preview draws the page itself");
    let ext = vcx.debug_bounds("preview-external");
    // The code pane's divider stands clear of the Preview's page (a native web view takes every press over it).
    let (divider, shown) = (vcx.debug_bounds("pane-divider").expect("the divider"), vcx.debug_bounds("preview-web").expect("the Preview's page"));
    assert!(divider.right() <= shown.left() + gpui::px(0.5), "the divider {divider:?} lies over the Preview's page {shown:?}");
    if view.read_with(vcx, |v, _| v.page_panel.is_some()) {
        let close = vcx.debug_bounds("page-panel-close").expect("the page beside the thread keeps its close");
        let page_w = vcx.update(|w, _| crate::chat::side::window_w(w));
        assert!(close.left() >= gpui::px(0.) && close.right() <= gpui::px(page_w), "its close is on screen: {close:?}");
        for sel in ["preview-external", "preview-reload", "pane-close"] {
            let Some(b) = vcx.debug_bounds(sel) else { continue };
            for over in ["side-page", "side-head-page"] {
                if let Some(o) = vcx.debug_bounds(over) {
                    assert!(!o.intersects(&b), "{over} {o:?} lies over the Preview's {sel} {b:?} (Open in browser {ext:?})");
                }
            }
        }
        vcx.simulate_click(close.center(), gpui::Modifiers::none());
        for _ in 0..2 {
            frame(&nova, vcx);
        }
        assert!(view.read_with(vcx, |v, _| v.page_panel.is_none()), "its close shuts the page");
    }
    let pane_close = vcx.debug_bounds("pane-close").expect("the code pane's close");
    vcx.simulate_click(pane_close.center(), gpui::Modifiers::none());
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(vcx.debug_bounds("pane-close").is_none(), "the Preview's own close shuts the pane");
    vcx.update(|w, _| w.remove_window());
}

/// The page beside the chat stays easy to move. The web view is a native child
/// drawn above the app and takes every press over it, so the half of the pane's grab strip that lay over the page
/// caught nothing. The whole strip stands clear of the page, on the chat's side of the hairline.
#[gpui::test]
fn a_page_panes_grab_strip_stands_clear_of_its_web_view(cx: &mut TestAppContext) {
    let api = boot("page-panel-grab", cx);
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "show my usage").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "usage", "Your usage", "", "html", "html", "<h1>Usage</h1>").unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = view_of(dm, vcx);
    chip(&view, "artifact/usage", vcx);
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let web = vcx.debug_bounds("page-panel-web").expect("the page's web view");
    let edge = vcx.debug_bounds("side-edge-page").expect("the pane's grab strip");
    assert!(edge.size.width >= gpui::px(nova_kit::controls::EDGE_HIT - 0.5), "the whole strip: {edge:?}");
    assert!(edge.right() <= web.left() + gpui::px(0.5), "the grab strip {edge:?} lies over the web view {web:?}");
}

/// A click never closes the page for good. Beside the code pane the chat has room for one
/// side pane, and a draw closed every older pane that did not fit for good: opening Details shut the page beside the
/// thread, and the page never came back. A pane with no room gives way while it has none and is back once there is.
#[gpui::test]
fn a_page_with_no_room_beside_the_code_pane_gives_way_without_closing(cx: &mut TestAppContext) {
    let api = boot("page-gives-way", cx);
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("page-gives-way-{}", std::process::id()));
    let (site, scratch) = (dir.join("site"), dir.join("scratch"));
    std::fs::create_dir_all(&site).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("overview.html"), "<h1>Overview</h1>").unwrap();
    let (channel, thread) = {
        let s = api.store.lock().unwrap();
        let channel = s.create_thread("Brief", "claude", None).unwrap();
        let thread = s.create_thread("Build the brief", "claude", Some(channel)).unwrap();
        s.set_thread_project(thread, Some(&site.to_string_lossy())).unwrap();
        (channel, thread)
    };
    let start = Route::Thread(crate::real::thread_key(channel).into(), crate::real::thread_key(thread).into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
    // A stored sub-thread opens whole, its code pane shut (main's contract): the + opens the pane. Contract change (the </> header button is dropped, Code is in the + menu).
    until(&nova, vcx, "control: the thread opens with its code pane shut", |vcx| vcx.debug_bounds("hdr-panels").is_some() && vcx.debug_bounds("pane-close").is_none());
    let plus = vcx.debug_bounds("hdr-panels").unwrap();
    vcx.simulate_click(plus.center(), gpui::Modifiers::none());
    until(&nova, vcx, "control: the + lists Changes", |vcx| vcx.debug_bounds("panels-changes").is_some());
    let pick = vcx.debug_bounds("panels-changes").unwrap();
    vcx.simulate_click(pick.center(), gpui::Modifiers::none());
    until(&nova, vcx, "control: the code pane opens", |vcx| vcx.debug_bounds("pane-close").is_some());
    let view = view_of(thread, vcx);
    chip(&view, &format!("file/{}", scratch.join("overview.html").display()), vcx);
    until(&nova, vcx, "control: the page opens beside the thread", |vcx| vcx.debug_bounds("side-page").is_some());
    view.update(vcx, |v, cx| v.toggle_details(cx));
    until(&nova, vcx, "control: Details opens", |vcx| vcx.debug_bounds("side-details").is_some());
    assert!(view.read_with(vcx, |v, _| v.page_panel.is_some()), "opening Details closed the page beside the thread");
    view.update(vcx, |v, cx| v.close_details(cx));
    until(&nova, vcx, "the page is back once Details shuts", |vcx| vcx.debug_bounds("side-page").is_some() && vcx.debug_bounds("side-details").is_none());
    vcx.update(|w, _| w.remove_window());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Pilot's DM drawn beside its code pane (the coding layout reached by a thread key) with a
/// page open beside it lifted the page's head into the bar's row, outside the chat column, which clips it: the page had
/// no close. Beside the code pane the head stays in the page's own column, on screen and pressable.
#[gpui::test]
fn a_page_beside_a_pilots_thread_by_its_code_pane_keeps_its_close(cx: &mut TestAppContext) {
    let api = boot("page-beside-pilot-pane", cx);
    cx.executor().allow_parking();
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "make me a page").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "week", "Your week", "", "html", "html", "<h1>Week</h1>").unwrap();
    let start = crate::pages::surfaces::real_route(dm, &crate::pages::surfaces::Open::Preview(crate::pages::surfaces::PreviewOf::Desktop));
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    assert!(vcx.debug_bounds("pane-close").is_some(), "control: the code pane is open beside the Pilot's thread");
    let view = vcx.update(|_, cx| super::thread(&format!("dm:{}", mate.id), cx));
    assert!(vcx.update(|_, cx| super::page_panel::open(&view, "artifact/week", cx)), "control: the page opens beside");
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let chat = vcx.debug_bounds("pane-chat").expect("the chat column");
    let close = vcx.debug_bounds("page-panel-close").expect("the page's close");
    assert!(chat.contains(&close.center()), "the page's close {close:?} is outside the chat column {chat:?}, clipped");
    vcx.simulate_click(close.center(), gpui::Modifiers::none());
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(view.read_with(vcx, |v, _| v.page_panel.is_none()), "its close shuts the page");
    assert!(vcx.debug_bounds("pane-close").is_some(), "the code pane stays");
    let home = Route::Dm(mate.id.clone().into());
    nova.update_in(vcx, |n, window, cx| n.go_to(home, window, cx));
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(!view.read_with(vcx, |v, _| v.beside), "on its own page the DM's panes lift into the bar again");
}

/// "Make sure our pages actually have multiple formats": a page beside a chat reads as its page or as its markup, one
/// press apart, as a file's page does in the Files pane (Page and Source).
#[gpui::test]
fn an_html_page_beside_a_chat_reads_as_its_page_or_its_source(cx: &mut TestAppContext) {
    let api = boot("page-panel-source", cx);
    let mate = api
        .teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None)
        .unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "show my usage").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "usage", "Your usage", "", "html", "html", "<h1>Usage</h1>\n<p>Twelve runs.</p>").unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip("artifact/usage"), &view.downgrade(), window, cx));
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(vcx.debug_bounds("page-panel-web").is_some(), "control: the page shows first");
    assert!(vcx.debug_bounds("page-panel-source").is_none());
    let source = vcx.debug_bounds("page-panel-mode-seg1").expect("Page and Source in the pane's head").center();
    vcx.simulate_click(source, gpui::Modifiers::none());
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(vcx.debug_bounds("page-panel-source").is_some(), "Source shows the page's markup");
    assert!(vcx.debug_bounds("page-panel-web").is_none(), "in place of the page");
    let page = vcx.debug_bounds("page-panel-mode-seg0").expect("Page").center();
    vcx.simulate_click(page, gpui::Modifiers::none());
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert!(vcx.debug_bounds("page-panel-web").is_some(), "and back to the page");
}

/// File links in a chat opened in another app, and "Source `launch-brief.md`"
/// opened the Files pane on "Cannot read launch-brief.md": the thread's folder was Agent Work, while the run had
/// written `Studio/docs/launch-brief.html` by its whole path, the brief beside it. A file link opens inside Nova, in
/// the thread's Files pane, at the file the run meant (the system app is never asked: the test platform has none).
#[gpui::test]
fn a_file_link_opens_in_the_pane_at_the_file_the_run_meant(cx: &mut TestAppContext) {
    let api = boot("file-link-resolve", cx);
    let dir = std::env::temp_dir().join(format!("file-link-resolve-{}", std::process::id()));
    let (folder, docs) = (dir.join("Agent Work"), dir.join("Studio").join("docs"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("launch-brief.md"), "# Launch Brief\n").unwrap();
    std::fs::write(docs.join("launch-brief.html"), "<h1>Launch Brief</h1>").unwrap();
    std::fs::write(dir.join("crash.log"), "panicked at nested_pump.rs\n").unwrap();
    let id = {
        let s = api.store.lock().unwrap();
        let id = s.create_thread_as("Studio page", "claude", None, "chat", Some(&folder.to_string_lossy())).unwrap();
        s.add_message(id, "user", "text", "make the brief a page").unwrap();
        let wrote = nova_data::serde_json::json!({"type": "step", "kind": "edit", "label": "Wrote", "target": docs.join("launch-brief.html").to_string_lossy(), "status": "done"});
        s.add_message(id, "assistant", "step", &wrote.to_string()).unwrap();
        s.add_message(id, "assistant", "text", "Done. Source `launch-brief.md` untouched.").unwrap();
        id
    };
    let start = crate::pages::surfaces::real_route(id, &crate::pages::surfaces::Open::Changes);
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(id))
        })
        .expect("the thread's view");
    let whole = |p: std::path::PathBuf| p.to_string_lossy().replace('\\', "/");
    let opened = |vcx: &mut VisualTestContext| match nova.read_with(vcx, |n, _| n.route.clone()) {
        Route::Surface(_, key) => key.to_string(),
        r => format!("{r:?}"),
    };

    // A bare name the run's folder does not hold: the file beside what the run wrote.
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip("file/launch-brief.md"), &view.downgrade(), window, cx));
    frame(&nova, vcx);
    assert_eq!(opened(vcx), format!("file/{}", whole(docs.join("launch-brief.md"))), "the brief, in the pane");

    // A whole path outside the folder: in the pane too, never the system app.
    let log = format!("file/{}", whole(dir.join("crash.log")));
    vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip(&log), &view.downgrade(), window, cx));
    frame(&nova, vcx);
    assert_eq!(opened(vcx), log, "the log, in the pane");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Cannot read brief.md" in a coding thread: another thread of the same project had written the
/// brief, and a bare name resolved only against the thread's own runs. A bare name resolves against the thread's folder,
/// its own runs, then what the threads of its project and the side threads it started wrote, the newest write when two
/// did; never a thread elsewhere.
#[gpui::test]
fn a_bare_file_name_finds_what_another_thread_of_the_project_wrote(cx: &mut TestAppContext) {
    let api = boot("file-link-shared", cx);
    let dir = std::env::temp_dir().join(format!("file-link-shared-{}", std::process::id()));
    let (folder, docs, side, old, new, away) =
        (dir.join("Studio"), dir.join("Drafts"), dir.join("Side"), dir.join("Old"), dir.join("New"), dir.join("Elsewhere"));
    for d in [&folder, &docs, &side, &old, &new, &away] {
        std::fs::create_dir_all(d).unwrap();
    }
    for (d, name) in [(&docs, "brief.md"), (&side, "notes.md"), (&old, "plan.md"), (&new, "plan.md"), (&away, "budget.md")] {
        std::fs::write(d.join(name), "# x\n").unwrap();
    }
    let wrote = |p: std::path::PathBuf| nova_data::serde_json::json!({"type": "step", "kind": "edit", "label": "Wrote", "target": p.to_string_lossy(), "status": "done"}).to_string();
    let project = folder.to_string_lossy().into_owned();
    let id = {
        let s = api.store.lock().unwrap();
        let id = s.create_thread_as("Site", "claude", None, "chat", Some(&project)).unwrap();
        s.add_message(id, "user", "text", "open the brief").unwrap();
        let other = s.create_thread_as("Brief", "claude", None, "chat", Some(&project)).unwrap();
        s.add_message(other, "assistant", "step", &wrote(docs.join("brief.md"))).unwrap();
        s.add_message(other, "assistant", "step", &wrote(old.join("plan.md"))).unwrap();
        let child = s.create_thread_as("Notes", "claude", Some(id), "chat", None).unwrap();
        s.add_message(child, "assistant", "step", &wrote(side.join("notes.md"))).unwrap();
        s.add_message(child, "assistant", "step", &wrote(new.join("plan.md"))).unwrap();
        let elsewhere = s.create_thread_as("Budget", "claude", None, "chat", Some(&away.to_string_lossy())).unwrap();
        s.add_message(elsewhere, "assistant", "step", &wrote(away.join("budget.md"))).unwrap();
        id
    };
    let start = crate::pages::surfaces::real_route(id, &crate::pages::surfaces::Open::Changes);
    let (nova, vcx) = cx.add_window_view({
        let r = start.clone();
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = view_of(id, vcx);
    let whole = |p: std::path::PathBuf| p.to_string_lossy().replace('\\', "/");
    let open =|name: &str, vcx: &mut VisualTestContext| {
        let key = format!("file/{name}");
        vcx.update(|window, cx| super::items::open_link(super::items::Link::Chip(&key), &view.downgrade(), window, cx));
        frame(&nova, vcx);
        match nova.read_with(vcx, |n, _| n.route.clone()) {
            Route::Surface(_, key) => key.to_string(),
            r => format!("{r:?}"),
        }
    };
    assert_eq!(open("brief.md", vcx), format!("file/{}", whole(docs.join("brief.md"))), "what a thread of the project wrote");
    assert_eq!(open("notes.md", vcx), format!("file/{}", whole(side.join("notes.md"))), "what a side thread it started wrote");
    assert_eq!(open("plan.md", vcx), format!("file/{}", whole(new.join("plan.md"))), "two wrote it: the newest write");
    assert_eq!(open("budget.md", vcx), "file/budget.md", "control: a thread elsewhere is never asked");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An open page kept the scheme it opened in after the app's theme changed: its tokens were put in
/// once, when its web view was made. A theme change gives the open page the new theme's tokens in the same web view
/// (a web view is never made again inside a draw).
#[cfg(feature = "webview")]
#[gpui::test]
fn an_open_page_follows_the_apps_theme_in_its_own_web_view(cx: &mut TestAppContext) {
    use nova_surfaces::webview::Source;
    let api = boot("page-panel-theme", cx);
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "show my usage").unwrap();
    api.store.lock().unwrap().add_artifact(dm, "usage", "Your usage", "", "html", "html", "<h1>Usage</h1>").unwrap();
    let start = Route::Dm(mate.id.clone().into());
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(start, Chrome::Mac));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let view = view_of(dm, vcx);
    chip(&view, "artifact/usage", vcx);
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let scheme = |s: &Source| match s {
        Source::Html(h) if h.contains("color-scheme:dark;") => "dark",
        Source::Html(h) if h.contains("color-scheme:light;") => "light",
        _ => "none",
    };
    let (slot, src) = crate::pages::surfaces::web::drawn(&format!("page-web:{dm}:")).expect("the page's web view");
    assert_eq!(scheme(&src), "light", "control: the page opens in the light app's tokens");
    vcx.update(|_, cx| nova_kit::theme::open_in(nova_kit::theme::Mode::Dark, cx));
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    let (again, src) = crate::pages::surfaces::web::drawn(&format!("page-web:{dm}:")).expect("the page's web view");
    assert_eq!(scheme(&src), "dark", "the open page takes the dark app's tokens");
    assert_eq!(again, slot, "in the web view it had");
}
