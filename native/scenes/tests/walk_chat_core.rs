//! The chat-core walk (Max, Nov 27 2026): Pilot DM bubbles wrap instead of clipping mid-word, and the boxes he types
//! in take the first click.

use gpui::{TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_scenes::chat::data::{self, ChatSource as _, Item};
use nova_scenes::chat::items::{BUBBLE_MAX, BUBBLE_PAD_Y};
use nova_scenes::chat::ThreadView;

const LONG: &str = "Hi. I'm the Orchestrator for this project. I can split work into coding threads, hand each to the \
right Pilot, watch them run and tell you what changed, with the files, the tests and anything that still needs your eyes.";

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn dm(items: Vec<Item>, cx: &mut TestAppContext) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    view.update(vcx, |v, cx| {
        v.set_items(items);
        cx.notify();
    });
    frames(vcx);
    (view, vcx)
}

/// One line of the body's text: the bubble around a wrapped paragraph is taller than a one-line bubble.
fn one_line_h(cx: &mut TestAppContext) -> f32 {
    let (_, vcx) = dm(vec![Item::line(Mark::Lead, "Hi.")], cx);
    f32::from(vcx.debug_bounds("bubble-0").expect("bubble-0 is drawn").size.height)
}

/// 08.png and 10.png: a plain Pilot line with no page chip ran on one line inside its bubble and was cut mid-word
/// ("I can spli"); the one with a chip (14.png) wrapped. Every Pilot bubble wraps, chip or not, one paragraph or many.
#[gpui::test]
fn a_long_pilot_line_wraps_inside_its_bubble(cx: &mut TestAppContext) {
    let one = one_line_h(cx);
    for (name, text) in [
        ("one paragraph", LONG.to_string()),
        ("two paragraphs", format!("{LONG}\n\n{LONG}")),
        ("a list", format!("{LONG}\n\n- {LONG}\n- {LONG}")),
        ("with a page", format!("{LONG} See tree.html.")),
    ] {
        for (how, item) in [("a line", Item::line(Mark::Lead, &text)), ("a reply", reply(&text, false)), ("a worked reply", reply(&text, true))] {
        let name = format!("{name}, {how}");
        let (_, vcx) = dm(vec![item], cx);
        let b = vcx.debug_bounds("bubble-0").unwrap_or_else(|| panic!("{name}: bubble-0 is drawn"));
        let row = vcx.debug_bounds("msg-row-0").unwrap_or_else(|| panic!("{name}: msg-row-0 is drawn"));
        assert!(f32::from(b.size.width) <= BUBBLE_MAX + 0.5, "{name}: at most BUBBLE_MAX wide: {b:?}");
        assert!(b.right() <= row.right(), "{name}: inside its row: {b:?} in {row:?}");
        assert!(
            f32::from(b.size.height) >= (one - 2. * BUBBLE_PAD_Y) * 3. + 2. * BUBBLE_PAD_Y - 0.5,
            "{name}: the words wrap onto three lines or more, not one cut line: {b:?} (one line is {one})"
        );
        }
    }
}

/// A Pilot's reply as the store's turn draws it: its words, after a Worked line when `worked`.
fn reply(text: &str, worked: bool) -> Item {
    let mut m = Item::message(data::Who::Pilot(Mark::Lead), "", vec![data::Span::Text(text.to_string().into())]);
    if let Item::Message { work, .. } = &mut m {
        *work = worked.then(|| data::Work { duration: "4s".into(), steps: vec![], collapsed: true });
    }
    m
}

/// 10.png: in the grown box (two lines or more) the + sat 14 in and 9 up, send 12 in. Each round button sits EDGE in
/// from the box's side and bottom, as in the pill, so it is concentric with its GROWN_R corner.
#[gpui::test]
fn the_grown_box_keeps_plus_and_send_in_its_corners(cx: &mut TestAppContext) {
    use nova_kit::controls::composer::{EDGE, GROWN_R, SEND_D};
    let (view, vcx) = dm(vec![], cx);
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    composer.update(vcx, |c, cx| c.set_text("first line\nsecond line", cx));
    frames(vcx);
    // Read once the grow has settled: since the box rests as the one row (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner"), two lines grow it from
    // 46 on the spring, where the two layers' 93 had already been taller than the check.
    nova_kit::motion::skip_ahead(nova_kit::motion::spring::GROW.settle * 2);
    frames(vcx);
    let boxed = vcx.debug_bounds("composer-dm:Lead-box").expect("the box");
    let (plus, send) = (
        vcx.debug_bounds("composer-dm:Lead-add").expect("the +"),
        vcx.debug_bounds("composer-dm:Lead-send-slot").expect("send"),
    );
    assert!(f32::from(boxed.size.height) > 44. + 10., "grown: {boxed:?}");
    let near = |a: gpui::Pixels, e: f32| (f32::from(a) - e).abs() <= 0.5;
    assert!(near(plus.left() - boxed.left(), EDGE) && near(boxed.bottom() - plus.bottom(), EDGE), "+ EDGE in from the corner: {plus:?} in {boxed:?}");
    assert!(near(boxed.right() - send.right(), EDGE) && near(boxed.bottom() - send.bottom(), EDGE), "send EDGE in from the corner: {send:?} in {boxed:?}");
    assert_eq!(GROWN_R - EDGE, SEND_D / 2., "concentric: the corner's radius less the inset is the button's");
}

fn nova(route: nova_shell::Route, cx: &mut TestAppContext) -> (gpui::Entity<nova_scenes::Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    nova_kit::motion::set_rest(true);
    let (n, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(route, nova_shell::Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.update(|w, _| w.activate_window());
    frames(vcx);
    (n, vcx)
}

/// One press on the box, then words: they land in the box.
fn click_and_type(vcx: &mut VisualTestContext, view: &gpui::Entity<ThreadView>, at: gpui::Point<gpui::Pixels>, words: &str, case: &str) {
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    composer.update(vcx, |c, cx| c.set_text("", cx));
    // Focus starts away from the box, as after a click elsewhere on the page.
    vcx.update(|w, cx| w.blur(cx));
    frames(vcx);
    vcx.simulate_click(at, gpui::Modifiers::none());
    frames(vcx);
    vcx.simulate_input(words);
    frames(vcx);
    let got = vcx.update(|_, cx| composer.read(cx).text(cx));
    assert_eq!(got, words, "{case}: one press on the box, then the words land in it");
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// 03.png and 04.png: on the New thread with the import offer over the box, a press on the box took no typing, before
/// and after a folder was picked; and picking a folder made the column jump wider.
#[gpui::test]
fn the_new_thread_box_takes_one_click_and_keeps_its_width_with_the_import_offer(cx: &mut TestAppContext) {
    nova_scenes::chat::stage(nova_scenes::chat::Moment::ImportOffer);
    let (_n, vcx) = nova(nova_shell::Route::NewThread, cx);
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("new", cx));
    let sel = leak(format!("composer-{}-box", vcx.update(|_, cx| view.read(cx).model.key.clone())));
    assert!(vcx.debug_bounds("import-offer").is_some(), "the import offer is over the box");
    let before = vcx.debug_bounds(sel).expect("the box");
    let offer = vcx.debug_bounds("import-offer").expect("the offer");
    let inset = nova_scenes::chat::items::TRAY_INSET;
    assert_eq!(
        (f32::from(offer.left() - before.left()), f32::from(before.right() - offer.right())),
        (inset, inset),
        "03.png: the offer's square foot stands in from the pill's round ends, as the Ask tray does: {offer:?} on {before:?}"
    );
    click_and_type(vcx, &view, before.center(), "hello there", "no folder, the box's middle");
    let left = gpui::point(before.left() + gpui::px(80.), before.center().y);
    click_and_type(vcx, &view, left, "near the start", "no folder, by the +");
    view.update(vcx, |v, cx| v.set_new_folder("site".into(), "/work/site".into(), cx));
    frames(vcx);
    let after = vcx.debug_bounds(sel).expect("the box");
    assert_eq!((after.left(), after.size.width), (before.left(), before.size.width), "picking a folder moves nothing sideways");
    click_and_type(vcx, &view, after.center(), "in a folder", "a folder picked");
}

/// 08.png: in a Pilot's thread one press on the box takes the typing (it took several).
#[gpui::test]
fn the_pilot_box_takes_one_click(cx: &mut TestAppContext) {
    let (_n, vcx) = nova(nova_shell::Route::Dm("Lead".into()), cx);
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("dm:Lead", cx));
    let boxed = vcx.debug_bounds("composer-dm:Lead-box").expect("the Pilot's box");
    click_and_type(vcx, &view, boxed.center(), "hello", "the box's middle");
    let left = gpui::point(boxed.left() + gpui::px(80.), boxed.center().y);
    click_and_type(vcx, &view, left, "again", "by the +");
}

/// 01.png: during the first run the line under the box said "0 working", peeking under the onboarding chat box. While
/// the run is live the box has no line under it.
#[gpui::test]
fn the_first_run_box_has_no_line_under_it(cx: &mut TestAppContext) {
    use nova_scenes::pages::foundations::first_run;
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes_signed_in("walk-chat-first-run");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    nova_kit::motion::set_rest(true);
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let offered = cx.update(|cx| first_run::providers(cx));
    let (mate, _) = first_run::open(&api, offered).unwrap();
    let (_n, vcx) = cx.add_window_view(move |_, _| nova_scenes::Nova::new(nova_shell::Route::Dm(mate.clone().into()), nova_shell::Chrome::Mac));
    vcx.update(|w, _| w.activate_window());
    frames(vcx);
    // Contract change (owner, Nov 29 walk: "step-like buttons for onboarding instead of a chat"): the run is steps with
    // Back and Next at their foot, and no chat box.
    assert!(vcx.debug_bounds("first-run-focus").is_some() && vcx.debug_bounds("first-foot").is_some(), "the run's steps and their foot");
    assert!(vcx.debug_bounds("strip-live").is_none() && vcx.debug_bounds("thread-strip").is_none(), "no line under the steps");
}

/// 11.png and 14.png: a Pilot's line under the box said "0 working" while the Pilot itself was at work (its stop button
/// up). The Pilot's own turn counts, as each live session under it does.
#[gpui::test]
fn a_working_pilot_never_reads_zero_working(cx: &mut TestAppContext) {
    let thinking = Item::Thinking { mark: Mark::Lead, state: nova_kit::MarkState::Thinking, label: "Reading".into(), subs: vec![] };
    let (view, vcx) = dm(vec![Item::bubble("make a tree"), thinking], cx);
    assert!(vcx.update(|_, cx| view.read(cx).running()), "precondition: the Pilot is at work");
    assert_eq!(vcx.update(|_, cx| view.read(cx).live_word()).as_ref(), "1 working", "the Pilot's own turn is working");
    let (idle, vcx) = dm(vec![Item::bubble("hi"), Item::line(Mark::Lead, "Hi.")], cx);
    assert_eq!(vcx.update(|_, cx| idle.read(cx).live_word()).as_ref(), "0 working", "control: nothing at work");
}

/// 13.png: a coding sub-thread a Pilot opened had no model (its box had none picked). It shows the model its turns run
/// on, the thread's own, else its agent's default, in its box (Max, Nov 27 walk: nothing under the box).
#[gpui::test]
fn a_sub_thread_always_shows_its_model(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("walk-chat-sub-model"), cx));
    let (view, vcx) = dm(vec![Item::bubble("Coding: create an HTML picture of a tree")], cx);
    view.update(vcx, |v, cx| {
        v.coding = true;
        v.model.real = Some(data::RealRef { agent: "claude".into(), ..Default::default() });
        v.composer.update(cx, |c, cx| {
            c.config.model = "".into();
            cx.notify();
        });
        cx.notify();
    });
    frames(vcx);
    let key = vcx.update(|_, cx| view.read(cx).model.key.to_string());
    assert!(vcx.debug_bounds("thread-strip").is_none(), "nothing under the box");
    assert!(vcx.debug_bounds(leak(format!("composer-{key}-model-name"))).is_some(), "the model in the box");
}

/// 07.png: a Pilot's thread opened with no folder until its first turn named one. It shows the folder its turns work in
/// from the start, the thread's own, else the first project on this computer, in Details' Workspace (Nov 27 walk).
#[gpui::test]
fn a_pilot_thread_shows_its_folder_from_the_start(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("walk-chat-dm-folder"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mate = api
        .teammate_save(nova_data::sequence_core::teammates::Draft { name: "Orchestrator".into(), agent: "claude".into(), ..Default::default() }, None, None)
        .expect("a pilot");
    let key = format!("dm:{}", mate.id);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    view.update(vcx, |v, cx| v.toggle_details(cx));
    frames(vcx);
    assert!(vcx.debug_bounds("details-workspace-folder").is_none(), "control: no project on this computer, no folder");
    api.store.lock().unwrap().add_project("nova", "Sequence Nova", "/work/sequence-nova").unwrap();
    let (view2, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    view2.update(vcx, |v, cx| v.toggle_details(cx));
    frames(vcx);
    let _ = view;
    assert!(vcx.debug_bounds("details-workspace-folder").is_some(), "the folder its turns work in, before any turn");
}

/// 09.png: picking a model and its reasoning level in a Pilot's Details did not take: the row kept the old level and
/// the next turn ran without it. The pick (model and level) shows on the row at once, the menu checks it, the box
/// takes it, and the thread's next turns run on it.
#[gpui::test]
fn a_details_pick_applies_its_model_and_level(cx: &mut TestAppContext) {
    use nova_scenes::chat::dm;
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("walk-chat-details-pick"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let reg = nova_data::Api::list_models();
    let (p, m) = reg
        .providers
        .iter()
        .find_map(|p| p.models.iter().find(|m| m.efforts.len() > 1).map(|m| (p.clone(), m.clone())))
        .expect("a model with levels");
    let name: gpui::SharedString = m.label.clone().unwrap_or(m.name.clone()).into();
    let levels = nova_scenes::pages::foundations::composer::levels_of(&name);
    let ix = levels.iter().position(|l| !l.recommended).expect("a level that is not the recommended one");
    let mate = api
        .teammate_save(nova_data::sequence_core::teammates::Draft { name: "Orchestrator".into(), agent: "claude".into(), ..Default::default() }, None, None)
        .expect("a pilot");
    let thread = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
    let key = format!("dm:{}", mate.id);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    frames(vcx);
    let (_, on_pick, _) = vcx.update(|_, cx| dm::model_picker(&view, cx));
    vcx.update(|w, cx| on_pick(name.clone(), "", ix, Some((p.id.clone(), m.id.clone())), w, cx));
    frames(vcx);
    let want = levels[ix].clone();
    let (shown, level, boxed, effort) = vcx.update(|_, cx| {
        let v = view.read(cx);
        (dm::runs_on(&v.model).shown(), dm::thread_level(v, cx).map(|l| l.id), v.composer.read(cx).config.model.clone(), v.composer.read(cx).effort)
    });
    assert_eq!(shown, name, "the row names the pick");
    assert_eq!(level.as_ref().map(|l| l.to_string()), Some(want.id.to_string()), "the row and the menu's check are the picked level");
    assert_eq!((boxed, effort), (name.clone(), Some(ix)), "the box takes the model and the level");
    let next = api.store.lock().unwrap().turn_next_get(thread).unwrap();
    assert_eq!((next.model.as_deref(), next.effort.as_deref()), (Some(m.id.as_str()), Some(want.id.as_ref())), "the next turn runs on the pick");
    let (_, _, hooks) = vcx.update(|_, cx| dm::model_picker(&view, cx));
    assert_eq!(hooks.level.map(|l| l.to_string()), Some(want.id.to_string()), "a reopened menu checks the picked level");
}
