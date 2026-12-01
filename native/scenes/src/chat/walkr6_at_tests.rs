//! Walk r6, lane AT (Max, Nov 30 18:42). 1842-04: "I hate how this attached looks. That looks horrible": a file is
//! one kit card everywhere (people DMs, Pilot DMs, channels, the watched talk), its kind and size without brackets, a
//! long name cut inside it, and the sender's face beside their last bubble, not beside the file under it. 1842-03: the
//! watched Pilot talk gets a Close chat pill at its foot, and names each sender's run once, its face at the top.
#![cfg(test)]
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_data::serde_json::json;
use nova_data::sequence_core::threadtools::{Scope, Spawned};

use super::data::{Item, Who};
use super::view::ThreadView;

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn at(vcx: &mut VisualTestContext, s: String) -> Bounds<Pixels> {
    vcx.debug_bounds(sel(s.clone())).unwrap_or_else(|| panic!("{s} is drawn"))
}

fn f(p: Pixels) -> f32 {
    f32::from(p)
}

fn kit(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// A people DM with Priya's file right after her "Alex wants it on staging before lunch." (entry 2).
fn people_dm<'a>(cx: &'a mut TestAppContext, name: &str) -> &'a mut VisualTestContext {
    use nova_data::peers::Entry;
    kit(cx);
    let mut f = super::peer::dm_fixture();
    f.entries.insert(2, Entry::Artifact { host_seq: 100, from: "priya".into(), hash: "h0".into(), name: name.into(), mime: "application/pdf".into(), size: 21_000 });
    super::peer::stage(f);
    let (_view, vcx) = cx.add_window_view(|_, cx| super::peer::PeerView::new("c2", cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx
}

fn frame(nova: &gpui::Entity<crate::Nova>, vcx: &mut VisualTestContext) {
    for _ in 0..2 {
        nova.update(vcx, |_, cx| cx.notify());
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        vcx.run_until_parked();
        nova_kit::motion::run_out();
    }
}

fn boot(cx: &mut TestAppContext, name: &str) -> std::sync::Arc<nova_data::Api> {
    kit(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp(name), cx));
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn mate(s: &nova_data::sequence_core::Store, id: &str, name: &str) -> nova_data::sequence_core::teammates::Teammate {
    let t: nova_data::sequence_core::teammates::Teammate = nova_data::serde_json::from_value(json!({"id": id, "name": name, "agent": "claude"})).unwrap();
    s.put_teammate(&t).unwrap();
    t
}

/// Planner's DM: it asks Ada twice in a row (a run), Ada answers (her two lines stream as one), and its last words
/// carry a file.
fn seed_planner(api: &nova_data::Api, long: bool) -> i64 {
    let dm = {
        let s = api.store.lock().unwrap();
        mate(&s, "planner", "Planner");
        drop(s);
        api.teammate_dm("planner".into(), None).unwrap()["thread_id"].as_i64().unwrap()
    };
    let s = api.store.lock().unwrap();
    let scope = Scope { thread_id: dm, pilot: "mate:planner".into(), read_only: false, on_its_own: false };
    s.add_message(dm, "user", "text", "build my sprint plan").unwrap();
    let t = mate(&s, "ada", "Ada");
    let sub = s.create_thread_as("Open items", "claude", Some(dm), "chat", None).unwrap();
    s.add_message_by(sub, "user", "text", "Send me everything that is still open.", Some("mate:planner")).unwrap();
    s.add_message_by(sub, "user", "text", "Dates help.", Some("mate:planner")).unwrap();
    s.add_message(sub, "agent", "teammate", &nova_data::sequence_core::teammates::marker(&t)).unwrap();
    let answer = if long { (0..40).map(|n| format!("- Item {n} waits on a reply.")).collect::<Vec<_>>().join("\n") } else { "Three things are open.".into() };
    s.add_message(sub, "agent", "text", &answer).unwrap();
    s.add_message(sub, "agent", "text", "Nothing has a hard date.").unwrap();
    s.set_status(sub, "done").unwrap();
    s.note_spawned(&scope, &Spawned { pilot: "mate:ada".into(), name: "Ada".into(), agent: "claude".into(), task: "Open items".into(), thread_id: sub, handle: "task-ada".into() }).unwrap();
    s.add_message(dm, "agent", "text", "I asked Ada what is open.").unwrap();
    s.add_artifact(dm, "plan", "Sprint plan", "", "doc", "markdown", "words").unwrap();
    s.add_message(dm, "agent", "text", "The plan is ready.").unwrap();
    dm
}

fn planner_dm<'a>(api: &nova_data::Api, dm: i64, cx: &'a mut TestAppContext) -> (gpui::Entity<crate::Nova>, gpui::Entity<ThreadView>, &'a mut VisualTestContext) {
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("planner".into()), nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    frame(&nova, vcx);
    let view = vcx
        .update(|_, cx| {
            let views: Vec<_> = super::store(cx).views.values().cloned().collect();
            views.into_iter().find(|v| v.read(cx).model.real.as_ref().and_then(|r| r.thread_id) == Some(dm))
        })
        .expect("the DM's view");
    let _ = api;
    (nova, view, vcx)
}

fn open_watch(nova: &gpui::Entity<crate::Nova>, view: &gpui::Entity<ThreadView>, vcx: &mut VisualTestContext) {
    let line = view.read_with(vcx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Relay { out: true, .. }))).expect("the Messaged line");
    view.update(vcx, |v, cx| v.open_pair(line, 0, cx));
    frame(nova, vcx);
}

/// A test's own folder for its pictures, removed when the test drops it.
fn specimen_dir(name: &str) -> nova_data::testing::TestDir {
    nova_data::testing::TestDir::new(format!("at-{name}"))
}

/// A `w` by `h` PNG in `dir`; its path.
fn picture(dir: &std::path::Path, name: &str, w: u32, h: u32) -> String {
    let p = dir.join(name);
    image::RgbaImage::from_pixel(w, h, image::Rgba([90, 160, 230, 255])).save(&p).unwrap();
    p.to_string_lossy().into_owned()
}

/// A channel where the person asks and the Pilot answers with `files` (key, title, path, kind). `split` stamps the
/// first two files in the same millisecond as the person's message and the rest later, as a loaded machine can (train
/// 73): the store then hands the first two to a post of their own.
fn channel<'a>(api: &nova_data::Api, files: &[(&str, &str, &str, &str)], split: bool, cx: &'a mut TestAppContext) -> (gpui::Entity<crate::Nova>, &'a mut VisualTestContext) {
    let room = {
        let s = api.store.lock().unwrap();
        let room = s.create_thread_as("Launch", "claude", None, "project", None).unwrap();
        s.add_message(room, "user", "text", "Draft the launch note and its checklist.").unwrap();
        for (key, title, path, kind) in files {
            s.add_artifact(room, key, title, path, kind, "", "x").unwrap();
        }
        s.add_message(room, "agent", "text", "Both are ready.").unwrap();
        if split {
            let db = rusqlite::Connection::open(s.db_path().expect("a file store")).unwrap();
            let t: i64 = db.query_row("SELECT created_at FROM messages WHERE thread_id=?1 AND role='user'", [room], |r| r.get(0)).unwrap();
            db.execute("UPDATE artifacts SET created_at=?2 WHERE thread_id=?1 AND id IN (SELECT id FROM artifacts WHERE thread_id=?1 ORDER BY id LIMIT 2)", [room, t]).unwrap();
            db.execute("UPDATE artifacts SET created_at=?2 WHERE thread_id=?1 AND created_at<>?3", [room, t + 5, t]).unwrap();
            db.execute("UPDATE messages SET created_at=?2 WHERE thread_id=?1 AND role='agent'", [room, t + 10]).unwrap();
        }
        room
    };
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel(crate::real::thread_key(room).into()), nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    frame(&nova, vcx);
    (nova, vcx)
}

/// Every product drawn with `suffix` (`-thumb`, `-meta`): its (row, place).
fn made(vcx: &mut VisualTestContext, suffix: &str) -> Vec<(usize, usize)> {
    (0..40).flat_map(|ix| (0..8).map(move |k| (ix, k))).filter(|(ix, k)| vcx.debug_bounds(sel(format!("made-{ix}-{k}{suffix}"))).is_some()).collect()
}

/// The first `{prefix}{ix}{suffix}` drawn for ix in 0..40.
fn first_ix(vcx: &mut VisualTestContext, prefix: &str, suffix: &str) -> Option<usize> {
    (0..40).find(|ix| vcx.debug_bounds(sel(format!("{prefix}{ix}{suffix}"))).is_some())
}

/// One kit card on every surface: a people DM's file, a Pilot DM's file under its bubble, a channel post's files and a
/// message's dropped files all draw the kit card's tile, name and kind line. The source holds no second file look.
#[gpui::test]
fn every_surface_draws_files_with_the_one_kit_card(cx: &mut TestAppContext) {
    {
        let vcx = people_dm(cx, "signup-copy.pdf");
        for part in ["glyph", "name", "meta"] {
            assert!(vcx.debug_bounds(sel(format!("peer-file-chip-2-{part}"))).is_some(), "people DM: the card's {part}");
        }
    }
    let api = boot(cx, "at-surfaces");
    let dm = seed_planner(&api, false);
    let (_nova, _view, vcx) = planner_dm(&api, dm, cx);
    let ix = first_ix(vcx, "made-", "-0").expect("Pilot DM: the file under its bubble");
    for part in ["glyph", "name", "meta"] {
        assert!(vcx.debug_bounds(sel(format!("made-{ix}-0-{part}"))).is_some(), "Pilot DM: the card's {part}");
    }
    // A channel post with its files (330c), one an image on disk: the cards draw the kit's card, the image its picture.
    let dir = specimen_dir("surfaces");
    let png = picture(&dir, "hero.png", 400, 300);
    let (_nova, vcx) = channel(&api, &[("launch-note", "Launch note", "", "doc"), ("checklist", "Checklist", "", "csv"), ("hero", "Hero", &png, "image")], false, cx);
    let cards = made(vcx, "-meta");
    assert_eq!(cards.len(), 2, "channel: two file cards: {cards:?}");
    for (ix, k) in &cards {
        for part in ["glyph", "name"] {
            assert!(vcx.debug_bounds(sel(format!("made-{ix}-{k}-{part}"))).is_some(), "channel: the card's {part}");
        }
    }
    assert_eq!(made(vcx, "-thumb").len(), 1, "channel: the image is its thumbnail");
    let _ = std::fs::remove_dir_all(&dir);
    // Several files dropped in one message (Review 102x's hero-final.png and launch-plan.pdf).
    super::stage(super::Moment::Review102x);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(first_ix(vcx, "file-tile-", "-0-meta").is_some(), "dropped files: the card's kind line");

    // The one look in source: every chat surface asks the kit for its card, and no second file frame is left.
    let src = |f: &str| std::fs::read_to_string(format!("{}/src/chat/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    for f in ["peer.rs", "items.rs", "refs.rs"] {
        assert!(src(f).contains("controls::attachment("), "{f} draws its files with the kit card");
    }
    assert!(!src("peer.rs").contains("chip_frame("), "the people DM's outlined pill is gone");
    assert!(!src("refs.rs").contains("fn file_tile("), "the group's own grey tile is gone");
}

/// The text a format string makes around a size never wears brackets: "PDF, 21 KB", not "signup-copy.pdf (21 KB)".
/// Planted control: the old pill's format string is caught.
#[test]
fn no_attachment_text_has_parentheses() {
    fn bracketed(src: &str) -> bool {
        // A format argument in brackets inside a string: `({kb})`, `({size})`; a Markdown link's `[name]({url})` is not
        // words on screen.
        src.match_indices("({").any(|(i, _)| !src[..i].ends_with(']') && src[i + 2..].find("})").is_some_and(|j| src[i + 2..i + 2 + j].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')))
    }
    assert!(bracketed(r#"format!("{name} ({kb})")"#), "control: the old pill's words are caught");
    assert!(!bracketed(r#"format!("- [{name}]({out})")"#), "control: a Markdown link is not caught");
    for f in ["peer.rs", "items.rs", "refs.rs"] {
        let s = std::fs::read_to_string(format!("{}/src/chat/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(!bracketed(&s), "{f} puts a value in brackets");
    }
    for (kind, size) in [("PDF", Some(21_000)), ("Image", Some(3_000_000)), ("Doc", None)] {
        let m = nova_kit::controls::attachment::meta(kind, size);
        assert!(!m.contains('(') && !m.contains(')'), "{m}");
    }
}

/// The face sits with its sender's run, beside the last bubble's foot; the file under that bubble does not pull it
/// down beside the file.
#[gpui::test]
fn the_face_sits_beside_the_last_bubble_not_the_file_under_it(cx: &mut TestAppContext) {
    let vcx = people_dm(cx, "signup-copy.pdf");
    let (bubble, face, file) = (at(vcx, "peer-bubble-1".into()), at(vcx, "peer-run-face-1".into()), at(vcx, "peer-file-chip-2".into()));
    assert!((f(face.bottom()) - f(bubble.bottom())).abs() <= 1.0, "the face's foot on the bubble's: {face:?} {bubble:?}");
    assert!(f(face.bottom()) <= f(file.top()), "above the file, not beside it: {face:?} {file:?}");
    assert!((f(file.left()) - f(bubble.left())).abs() <= 1.0, "the file from the bubble's edge: {file:?} {bubble:?}");
}

/// A long name ends in dots inside the card; the card keeps its width.
#[gpui::test]
fn a_long_file_name_truncates_inside_the_card(cx: &mut TestAppContext) {
    let long = format!("{}.pdf", "signup-copy-final-final-really-final-v12-".repeat(4));
    let vcx = people_dm(cx, &long);
    let (card, name) = (at(vcx, "peer-file-chip-2".into()), at(vcx, "peer-file-chip-2-name".into()));
    assert!(f(card.size.width) <= nova_kit::controls::attachment::ATTACH_W + 0.5, "the card keeps its width: {card:?}");
    assert!(f(name.right()) <= f(card.right()) - nova_kit::controls::attachment::ATTACH_PAD + 0.5, "the name stays inside: {name:?} {card:?}");
    assert!(f(card.size.height) <= nova_kit::controls::attachment::ATTACH_H + 0.5, "one line, cut: {card:?}");
}

/// Grok's 1524-01: a centred Close chat pill at the foot of the watched talk, there while a long talk scrolls, closes
/// the pane as the X does. The X stays.
#[gpui::test]
fn the_watched_talk_has_a_close_chat_pill_that_closes_it(cx: &mut TestAppContext) {
    let api = boot(cx, "at-close-chat");
    let dm = seed_planner(&api, true);
    let (nova, view, vcx) = planner_dm(&api, dm, cx);
    open_watch(&nova, &view, vcx);
    let pane = at(vcx, "watch-pane".into());
    assert!(vcx.debug_bounds("watch-close").is_some(), "the X stays");
    let pill = at(vcx, "watch-close-chat".into());
    assert!((f(pill.center().x) - f(pane.center().x)).abs() <= 1.0, "centred: {pill:?} {pane:?}");
    assert!(f(pill.bottom()) <= 900.0, "on screen under a long talk: {pill:?}");
    // Max, Nov 30 19:28 (1928-01: "Almost like the chat box but just with the chat box size"): the chat box's height,
    // corner, side inset and gap over the floor.
    let key = view.read_with(vcx, |v, _| v.model.key.to_string());
    let boxed = at(vcx, format!("composer-{key}-box"));
    assert!((f(pill.size.height) - f(boxed.size.height)).abs() <= 0.5, "the box's height: {pill:?} {boxed:?}");
    assert!(((f(pane.bottom()) - f(pill.bottom())) - (900.0 - f(boxed.bottom()))).abs() <= 0.5, "the box's gap over the floor: {pill:?} {boxed:?}");
    assert!((f(pill.left()) - f(pane.left()) - super::thread_panel::FOOT_INSET).abs() <= 0.5 && (f(pane.right()) - f(pill.right()) - super::thread_panel::FOOT_INSET).abs() <= 0.5, "inset: {pill:?} {pane:?}");
    assert_eq!(super::thread_panel::FOOT_INSET, super::view::BESIDE_GUTTER, "the gutter a chat box keeps beside a pane");
    assert_eq!(nova_kit::controls::composer::BAR_R, nova_kit::controls::composer::PILL_R, "the box's corner");
    vcx.simulate_click(pill.center(), Modifiers::none());
    frame(&nova, vcx);
    assert!(view.read_with(vcx, |v, _| v.reply_panel.is_none()), "Close chat returns to the chat");
    assert!(vcx.debug_bounds("watch-pane").is_none());
}

/// In the watched talk each sender's run wears its name and face once, the face at the run's top; the first message
/// starts right under the head, with no empty band.
#[gpui::test]
fn the_watched_talk_names_each_run_once_with_its_face_on_top(cx: &mut TestAppContext) {
    let api = boot(cx, "at-runs");
    let dm = seed_planner(&api, false);
    let (nova, view, vcx) = planner_dm(&api, dm, cx);
    open_watch(&nova, &view, vcx);
    let watch = view.read_with(vcx, |v, _| v.reply_panel.as_ref().and_then(|p| p.watch.clone())).expect("the talk");
    let talk = vcx.update(|_, cx| watch.talk.read(cx).items(cx));
    let said: Vec<(usize, String)> = talk.iter().enumerate().filter_map(|(k, i)| match i { Item::Message { who: Who::Pilot(m), .. } => Some((k, m.name().to_string())), _ => None }).collect();
    assert_eq!(said.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["Planner", "Planner", "Ada"], "{talk:?}");
    for (n, (k, _)) in said.iter().enumerate() {
        let head = n == 0 || said[n - 1].1 != said[n].1;
        assert_eq!(vcx.debug_bounds(sel(format!("watch-name-{k}"))).is_some(), head, "row {k}: a name only on its run's first");
        assert_eq!(vcx.debug_bounds(sel(format!("watch-face-{k}"))).is_some(), head, "row {k}: a face only on its run's first");
        if head {
            // A row starts with the gap over it: none over the first, a turn over a new run.
            let gap = if n == 0 { 0.0 } else { super::items::TURN_GAP };
            let (face, row) = (at(vcx, format!("watch-face-{k}")), at(vcx, format!("watch-row-{k}")));
            assert!((f(face.top()) - f(row.top()) - gap).abs() <= 1.0, "row {k}: the face at the run's top: {face:?} {row:?}");
            assert!(f(row.bottom()) - f(face.bottom()) >= 30.0, "row {k}: the bubble under the face, not beside it: {face:?} {row:?}");
        }
    }
    let (head, first) = (at(vcx, "watch-head".into()), at(vcx, format!("watch-row-{}", said[0].0)));
    assert!(f(first.top()) - f(head.bottom()) <= 24.0, "no empty band over the first message: {head:?} {first:?}");
}

/// A published doc (an artifact of kind "doc") reads Doc on its card's kind line, not File; a Markdown one too.
#[test]
fn a_published_doc_reads_doc() {
    assert_eq!(super::products::artifact_chip("sprint-plan", "Sprint plan", "", "doc").kind, "Doc");
    assert_eq!(super::products::artifact_chip("note", "Note", "", "markdown").kind, "Doc");
    assert_eq!(super::products::artifact_chip("blob", "Blob", "", "binary").kind, "File", "control: an unknown kind stays File");
}

/// Train 73's red: a loaded machine stamped the first files in the same millisecond as the person's message, the store
/// handed them to a post of their own, and the image was no longer the third file of the post the test read. The test
/// now finds the image wherever its post is; the split is forced here (control: the old reading misses it).
#[gpui::test]
fn a_post_split_by_the_clock_still_draws_its_image(cx: &mut TestAppContext) {
    let api = boot(cx, "at-split");
    let dir = specimen_dir("split");
    let png = picture(&dir, "hero.png", 400, 300);
    let (_nova, vcx) = channel(&api, &[("launch-note", "Launch note", "", "doc"), ("checklist", "Checklist", "", "csv"), ("hero", "Hero", &png, "image")], true, cx);
    let ix = first_ix(vcx, "made-", "-1").expect("the post with the two cards");
    assert!(vcx.debug_bounds(sel(format!("made-{ix}-2-thumb"))).is_none(), "control: the old reading (third file of the cards' post) misses the image");
    let thumbs = made(vcx, "-thumb");
    assert_eq!(thumbs.len(), 1, "the image still draws as its thumbnail, in a post of its own: {thumbs:?}");
    assert_ne!(thumbs[0].0, ix);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Max, Nov 30 19:28 (1928-02: "Watch what this little blob is here"): an image stands on its own row over the post's
/// file cards, never beside them, and keeps its shape inside 320 by 240.
#[gpui::test]
fn an_image_stands_over_the_cards_in_its_own_shape(cx: &mut TestAppContext) {
    use nova_kit::controls::attachment::{image_box, IMAGE_MAX_W};
    let api = boot(cx, "at-image-row");
    let dir = specimen_dir("image-row");
    let png = picture(&dir, "wide.png", 800, 200);
    let (_nova, vcx) = channel(&api, &[("launch-note", "Launch note", "", "doc"), ("checklist", "Checklist", "", "csv"), ("wide", "Wide", &png, "image")], false, cx);
    let (ix, k) = made(vcx, "-thumb")[0];
    let thumb = at(vcx, format!("made-{ix}-{k}"));
    for (cix, ck) in made(vcx, "-meta") {
        let card = at(vcx, format!("made-{cix}-{ck}"));
        assert!(f(card.top()) >= f(thumb.bottom()), "no card shares the image's row: {thumb:?} {card:?}");
    }
    let want = image_box(800., 200.);
    assert_eq!((f(thumb.size.width), f(thumb.size.height)), want, "its own shape inside the bound");
    assert!(want.0 <= IMAGE_MAX_W && want.1 <= nova_kit::controls::attachment::IMAGE_MAX_H);
    assert!(vcx.debug_bounds(sel(format!("made-{ix}-images"))).is_some() && vcx.debug_bounds(sel(format!("made-{ix}-cards"))).is_some(), "an image row and a card row");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two images make a grid of square tiles with an even gap, the cards under it.
#[gpui::test]
fn two_images_make_a_grid_over_the_cards(cx: &mut TestAppContext) {
    use nova_kit::controls::attachment::{GRID_TILE, IMAGE_GAP};
    let api = boot(cx, "at-grid");
    let dir = specimen_dir("grid");
    let (a, b) = (picture(&dir, "a.png", 800, 200), picture(&dir, "b.png", 200, 800));
    let (_nova, vcx) = channel(&api, &[("a", "A", &a, "image"), ("note", "Note", "", "doc"), ("b", "B", &b, "image")], false, cx);
    let thumbs = made(vcx, "-thumb");
    assert_eq!(thumbs.len(), 2, "{thumbs:?}");
    let (p, q) = (at(vcx, format!("made-{}-{}", thumbs[0].0, thumbs[0].1)), at(vcx, format!("made-{}-{}", thumbs[1].0, thumbs[1].1)));
    for t in [p, q] {
        assert_eq!((f(t.size.width), f(t.size.height)), (GRID_TILE, GRID_TILE), "a square tile: {t:?}");
    }
    assert!(p.top() == q.top() && (f(q.left()) - f(p.right()) - IMAGE_GAP).abs() <= 0.5, "one row, the even gap: {p:?} {q:?}");
    let (cix, ck) = made(vcx, "-meta")[0];
    assert!(f(at(vcx, format!("made-{cix}-{ck}")).top()) >= f(p.bottom()), "the card under the grid");
    let _ = std::fs::remove_dir_all(&dir);
}
