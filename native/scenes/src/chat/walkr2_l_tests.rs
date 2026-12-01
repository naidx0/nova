//! Round 2 after Max's Nov 27 walks, lane L: Reason's layouts in our brand. Each test fails on lane R's head 0cf34fdb2.
#![cfg(test)]
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_shell::Chrome;

use crate::pages::foundations::sidebar_menu::THREAD_MENU;
use crate::Nova;

fn scene<'a>(id: &str, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    cx.update(nova_kit::init);
    let route = (crate::registry::find(id).expect("the scene").route)();
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.run_until_parked();
    vcx
}

/// L1 (Reason 03): a coding session's title is plain words on the bar's left, not the centred pill.
#[gpui::test]
fn l1_a_session_title_is_plain_words_on_the_left(cx: &mut TestAppContext) {
    let vcx = scene("201", cx);
    let title = vcx.debug_bounds("header-session-title").expect("the session's title");
    assert!(vcx.debug_bounds("header-name-pill").is_none(), "no name pill on a session");
    let chat = vcx.debug_bounds("pane-chat").expect("the chat column");
    assert!(title.left() < chat.left() + gpui::px(40.), "the title starts at the column's left: {title:?} in {chat:?}");
}

/// L1 (Reason 03): the session's "..." opens the thread's own menu, the one its sidebar row opens.
#[gpui::test]
fn l1_the_session_more_button_opens_the_thread_menu(cx: &mut TestAppContext) {
    let vcx = scene("201", cx);
    let more = vcx.debug_bounds("hdr-thread-more").expect("the session's more button").center();
    vcx.simulate_click(more, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some(THREAD_MENU));
}

/// Contract change (walk r6 CS2; was L1, Reason 03's status line): a finished session ends on its answer. The "Done"
/// line under it said what the idle composer and the Worked for row already say (Max, Dec 1, minimal text: "People
/// aren't stupid. They can interpret things").
#[gpui::test]
fn l1_a_finished_session_ends_on_its_answer(cx: &mut TestAppContext) {
    let vcx = scene("201f", cx);
    assert!(vcx.debug_bounds("msg-row-1").is_some() || vcx.debug_bounds("bubble-mine").is_some(), "control: the session drew");
    assert!(vcx.debug_bounds("session-status").is_none(), "no Done line under the answer");
}

#[gpui::test]
fn l1_a_working_session_has_no_status_line(cx: &mut TestAppContext) {
    let vcx = scene("201", cx);
    assert!(vcx.debug_bounds("session-status").is_none(), "the working line says it already");
}

/// L2 (Reason 01): New is Reason's small box, START_W wide and two rows tall while empty, under a hero row (who answers,
/// then what starts); no Funnel headline over it. Contract change (owner's third walk, Nov 28): the place picks moved
/// under the box ("should be sitting under the chat box for sure"; were on the hero row).
#[gpui::test]
fn l2_new_is_reasons_small_box_under_a_hero_row(cx: &mut TestAppContext) {
    let vcx = scene("101", cx);
    let boxed = vcx.debug_bounds("new-composer").expect("New's chat box");
    assert!((f32::from(boxed.size.width) - super::START_W).abs() < 1.0, "Reason's 668: {boxed:?}");
    assert!(f32::from(boxed.size.height) > nova_kit::controls::composer::PILL_H + 30.0, "two rows while empty: {boxed:?}");
    let hero = vcx.debug_bounds("start-hero").expect("the hero row");
    assert!(hero.bottom() <= boxed.top(), "over the box");
    // Our place picks, in words, under the box.
    let line = vcx.debug_bounds("start-line").expect("the place picks");
    assert!(line.top() >= boxed.bottom(), "under the box: {line:?} {boxed:?}");
    assert!((line.left() - boxed.left()).abs() < gpui::px(20.0), "on the box's own edge: {line:?} {boxed:?}");
    assert!(vcx.debug_bounds("strip-folder-word").is_some_and(|f| line.contains(&f.center())), "the folder pick is on it, in words");
}

/// L2, owner Nov 28 ("our threads ... are just code ... our chat is just a channel"; "we don't say Claude Code"): no
/// runner or provider names the screen. With no Pilot picked the hero is empty; a Pilot picked is named by its own mark
/// and name. Contract change (owner's third walk, Nov 28): the hero's right is Reason's two-way selector in our words,
/// Coding thread or Chat channel, each with its kind's icon (was no switch at all; still not the old Chat | Code mode).
#[gpui::test]
fn l2_new_names_the_pilot_and_picks_a_coding_thread_or_a_channel(cx: &mut TestAppContext) {
    let vcx = scene("101", cx);
    assert!(vcx.debug_bounds("start-switch").is_none(), "not the old mode switch");
    let kinds = vcx.debug_bounds("start-kind").expect("the selector");
    let hero = vcx.debug_bounds("start-hero").expect("the hero row");
    assert!(hero.contains(&kinds.center()) && kinds.right() >= hero.right() - gpui::px(1.0), "on the hero's right: {kinds:?} {hero:?}");
    assert_eq!(super::START_KINDS, ["Coding thread", "Chat channel"]);
    let empty = vcx.debug_bounds("start-question").expect("the hero's left");
    assert!(f32::from(empty.size.width) < 1.0, "no Pilot picked: nothing names the screen: {empty:?}");
    let c = vcx.update(|_, cx| {
        super::add::candidates(&[], cx).into_iter().flat_map(|(_, cs)| cs).find(|c| !c.member.name.is_empty()).expect("a Pilot to pick")
    });
    let name = c.member.name.to_string();
    vcx.update(|_, cx| crate::chat::thread("new", cx).update(cx, |v, cx| v.add_member(c, cx)));
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let named = vcx.debug_bounds("start-question").expect("the hero's left");
    assert!(f32::from(named.size.width) > 20.0, "the Pilot {name} names it: {named:?}");
}

/// L2, LAYOUT.md call 4 (Reason 01): New's top bar is empty, no "New thread" pill.
#[gpui::test]
fn l2_new_has_an_empty_top_bar(cx: &mut TestAppContext) {
    let vcx = scene("101", cx);
    assert!(vcx.debug_bounds("new-top-bar").is_some(), "control: New's header is drawn");
    assert!(vcx.debug_bounds("header-name-pill").is_none(), "no name pill on New");
}

/// L3, Reason 06, rewritten for walk r4 lane S (07: "Settings opens up really large now", "a little thinner and
/// smaller"; then 23:21, a desktop settings window): the gear opens a card capped at `MAX_W` x `MAX_H`, centred over the app under the scrim (the app shows
/// round it, no plain ground), at least EDGE in from each side; its rail on the page's own ground, open on Overview.
#[gpui::test]
fn l3_settings_is_a_capped_card_that_opens_on_overview(cx: &mut TestAppContext) {
    use crate::pages::settings::sheet::{EDGE, MAX_H, MAX_W, SHARE};
    let vcx = scene("101", cx);
    vcx.simulate_keystrokes("secondary-,");
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let sheet = vcx.debug_bounds("settings-sheet").expect("the Settings card");
    let (w, h) = (f32::from(sheet.size.width), f32::from(sheet.size.height));
    // Contract change (owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger"; the coordinator's
    // call: about 88% of the window, capped around 1600): the card is a share of the window, still EDGE in from it.
    let (ww, wh) = (nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H);
    assert!((w - (ww * SHARE).min(MAX_W)).abs() < 1.0 && (h - (wh * SHARE).min(MAX_H)).abs() < 1.0, "{SHARE} of the window, capped at {MAX_W} x {MAX_H}: {sheet:?}");
    assert!(w <= ww - 2.0 * EDGE && h <= wh - 2.0 * EDGE, "at least EDGE in from each side");
    let mid = |a: f32, b: f32| (a + b) / 2.0;
    assert!((mid(f32::from(sheet.left()), f32::from(sheet.right())) - nova_kit::units::WINDOW_W / 2.0).abs() < 1.0, "centred: {sheet:?}");
    assert!(vcx.debug_bounds("card-ground").is_none(), "no plain ground: the app shows round it under the scrim");
    assert!(vcx.debug_bounds("settings-nav-selected").unwrap().contains(&vcx.debug_bounds("settings-nav-overview-label").expect("Overview's row").center()), "on Overview");
    let rail = vcx.debug_bounds("settings-sheet-rail").expect("the rail");
    let overview = vcx.debug_bounds("settings-nav-overview-label").unwrap();
    assert!(overview.top() > rail.top(), "Overview is in the rail");
    assert!(vcx.debug_bounds("settings-group-0").is_none(), "its group has no label, as Reason's top group");
}

/// Owner, walk Nov 29 17:13: "Settings, I can't really tell if it got bigger." The sheet held a 960 card, so its column
/// was 671 whatever the rows' cap. Visibly bigger, as Reason's and shadcn's settings: a card 88% of the window (capped
/// at 1600) whose column reaches the 800 rows, a wider rail (264, 34 rows, 15 labels), taller rows with 15 labels, and
/// a 20 page title.
#[gpui::test]
fn settings_is_visibly_bigger_in_its_card(cx: &mut TestAppContext) {
    use crate::pages::settings::ui;
    let vcx = scene("101", cx);
    vcx.simulate_keystrokes("secondary-,");
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let sheet = vcx.debug_bounds("settings-sheet").expect("the Settings card");
    let want = (nova_kit::units::WINDOW_W * 0.88).min(1600.);
    assert!((f32::from(sheet.size.width) - want).abs() < 1., "88% of the window: {want} {sheet:?}");
    let rail = vcx.debug_bounds("settings-sheet-rail").expect("the rail");
    assert!(f32::from(rail.size.width) >= 264. - 1., "a wider rail: {rail:?}");
    assert!(vcx.debug_bounds("settings-nav-general-label").is_some(), "General in the rail");
    assert_eq!(crate::pages::settings::NAV_ROW, 34., "rail rows 34");
    assert_eq!(crate::pages::settings::NAV_LABEL.size, 15., "rail labels 15");
    let general = vcx.debug_bounds("settings-nav-general-label").unwrap();
    vcx.simulate_click(general.center(), Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let card = vcx.debug_bounds("table-Confirmations-top").expect("General's Confirmations card");
    assert!((f32::from(card.size.width) - ui::ROWS_MAX).abs() < 1., "the column reaches the {} rows: {card:?}", ui::ROWS_MAX);
    assert!(ui::ONE_LINE_H >= 52. && ui::GROUP_TWO_LINE_H >= 68., "more room per row");
    assert_eq!((ui::ROW_LABEL.size, ui::ROW_DETAIL.size), (15., 14.), "larger row type");
    assert_eq!(ui::PAGE_TITLE.size, 20., "a larger page title");
}

/// L4 (Reason 04, 05; owner review 2 item 8): the chat box's model chooser is one menu (no rail of large marks, no
/// third column), Settings at its foot. When it closes, typing goes back to the chat box. Contract change (Max: "there's
/// a cool system inside of t3 code where provider favorites models reasoning levels and then to the bottom you can see
/// you know Permission access modes and I just want to bring that to life"): still one menu, now in layers: a rail of
/// the agents' logos with Settings at its foot, the list, the reasoning column, all inside it.
#[gpui::test]
fn l4_the_model_chooser_is_reasons_narrow_menu_and_the_box_types_after(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    let route = crate::pages::surfaces::scene_route("changes");
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.run_until_parked();
    let at = |vcx: &mut VisualTestContext, s: String| vcx.debug_bounds(Box::leak(s.into_boxed_str()));
    let tail = at(vcx, format!("composer-{key}-model")).expect("the box's model words");
    vcx.simulate_click(tail.center(), Modifiers::none());
    vcx.run_until_parked();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    let menu = at(vcx, "model-menu".into()).expect("the chooser");
    // Contract change (owner, Nov 28 23:21, the picker redo): one menu; nothing stands beside it.
    for s in ["model-menu-rail", "model-menu-group-Claude Code", "model-menu-manage", "model-menu-list", "model-menu-reasoning", "model-menu-bar"] {
        let b = at(vcx, s.into()).unwrap_or_else(|| panic!("{s}"));
        assert!(menu.contains(&b.center()), "{s} is in the menu");
    }
    let (rail, list, col) = (at(vcx, "model-menu-rail".into()).unwrap(), at(vcx, "model-menu-list".into()).unwrap(), at(vcx, "model-menu-reasoning".into()).unwrap());
    assert!(rail.right() <= list.left() + gpui::px(0.5) && list.right() <= col.left() + gpui::px(0.5), "rail, list, reasoning, left to right");
    let manage = at(vcx, "model-menu-manage".into()).unwrap();
    assert!(rail.contains(&manage.center()), "Settings at the rail's foot");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_none(), "Escape closes it");
    vcx.simulate_input("hi");
    vcx.run_until_parked();
    let view = vcx.update(|_, cx| crate::chat::thread(key, cx));
    let text = vcx.update(|_, cx| view.read(cx).composer.read(cx).text(cx));
    assert!(text.ends_with("hi"), "typing lands in the chat box after the menu: {text:?}");
}

/// Owner, walking the installed picker (Nov 28): moving between the chooser's rows must not make it jump or snap.
/// Contract change (the picker redo, Nov 28 23:21): one list; the pointer moving over its model rows moves nothing, not
/// the menu, not a row. Contract change ("I don't like the effort picker under the model, I'd like to pop it to the right."): the pointer on a model brings
/// out its effort flyout beside the menu, level with that row; nothing in the menu moves for it. Contract change (Max:
/// "provider favorites models reasoning levels"): the levels are the menu's own column, which takes the model the
/// pointer is on and holds its place; nothing in the menu moves for it.
#[gpui::test]
fn l4_the_chooser_holds_still_as_the_pointer_moves_between_rows(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let key = crate::pages::surfaces::SAMPLE_THREAD;
    let route = crate::pages::surfaces::scene_route("changes");
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    vcx.run_until_parked();
    let at = |vcx: &mut VisualTestContext, s: String| vcx.debug_bounds(Box::leak(s.into_boxed_str()));
    let tail = at(vcx, format!("composer-{key}-model")).expect("the box's model words");
    vcx.simulate_click(tail.center(), Modifiers::none());
    let settle = |vcx: &mut VisualTestContext| {
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        }
    };
    settle(vcx);
    let menu = at(vcx, "model-menu".into()).expect("the chooser");
    let list = at(vcx, "model-menu-list".into()).expect("the list");
    // The subjects come from the registry: every listed provider's models whose rows are in view.
    let listed = vcx.update(|_, cx| crate::pages::foundations::data::model_providers(cx.global::<nova_kit::Theme>().text1));
    let rows: Vec<(String, gpui::Bounds<gpui::Pixels>)> = listed.iter().skip(1).flat_map(|p| p.models.iter()).filter_map(|m| {
        let sel = format!("model-menu-row-{}", m.0);
        at(vcx, sel.clone()).filter(|b| list.contains(&b.center())).map(|b| (sel, b))
    }).collect();
    assert!(rows.len() >= 3, "control: several rows to cross: {rows:?}");
    for (sel, _) in rows.iter().chain(rows.iter().take(2)) {
        let b = at(vcx, sel.clone()).expect("the row");
        vcx.simulate_mouse_move(b.center(), None, Modifiers::none());
        settle(vcx);
        assert_eq!(at(vcx, "model-menu".into()), Some(menu), "the menu holds still over {sel}");
        let name = sel.trim_start_matches("model-menu-row-");
        let has = !crate::pages::foundations::composer::levels_of(name).is_empty();
        assert_eq!(at(vcx, format!("model-menu-reasoning-model:{name}")).is_some(), has, "the column takes {name} where it has levels");
        if let Some(col) = at(vcx, "model-menu-reasoning".into()).filter(|_| has) {
            assert!(col.left() >= list.right() - gpui::px(0.5) && menu.contains(&col.center()), "in the menu right of the list for {sel}: {col:?}");
        }
        for (other, was) in &rows {
            assert_eq!(at(vcx, other.clone()), Some(*was), "{other} holds still with the pointer over {sel}");
        }
    }
}

/// Walk r4, 20 ("I don't like this square stuff. Never in our brand identity"): New's Coding thread or Chat channel pick
/// is round, never squared. Contract change (walk r6 audit gap 11: one look for switching a view): the pick is the
/// BRAND Segments track, as Reason's "Cloud | Your computer", a pill track around the chosen kind's pill, both fully
/// round; it was a 28 tint pill with no track.
#[gpui::test]
fn r4_new_picks_its_kind_on_round_pills_not_squares(cx: &mut TestAppContext) {
    let vcx = scene("101", cx);
    let glide = vcx.debug_bounds("start-kind-glide").expect("the picked kind's fill");
    let kinds = vcx.debug_bounds("start-kind").expect("the selector");
    let (track_r, thumb_r) = nova_kit::controls::segmented_corners();
    assert_eq!(f32::from(glide.size.height), 2. * thumb_r, "the chosen kind is a full pill: {glide:?}");
    assert_eq!(f32::from(kinds.size.height), 2. * track_r, "the track around it is a full pill: {kinds:?}");
    assert!(glide.size.height < kinds.size.height, "a track stands around the pill: {glide:?} {kinds:?}");
    assert!(
        glide.left() >= kinds.left() && glide.right() <= kinds.right() && glide.top() >= kinds.top() && glide.bottom() <= kinds.bottom(),
        "the pill sits inside the track: {glide:?} {kinds:?}"
    );
}

/// Walk r4 (real app, f1 shot app-02-new-channel-light): picking Chat channel showed the channel's form while the pill
/// stayed on Coding thread. The walk's window was covered: macOS stops its frames, so the shot's frame was the first to
/// draw the pick, and the pill drew the first frame of its glide, on the old kind. A frame nobody sees the glide on
/// shows the pick. The pill follows the pick both ways.
fn kind_pill_over(vcx: &mut VisualTestContext, seg: &'static str) {
    vcx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    let glide = vcx.debug_bounds("start-kind-glide").expect("the picked kind's pill");
    let at = vcx.debug_bounds(seg).expect("the segment");
    assert!((glide.center().x - at.center().x).abs() < gpui::px(1.0), "the pill sits over {seg} {at:?}: {glide:?}");
}

fn covered_new(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let vcx = scene("101", cx);
    nova_kit::motion::set_virtual_now(Some(std::time::Instant::now()));
    vcx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    vcx.run_until_parked();
    kind_pill_over(vcx, "start-kind-seg0");
    vcx
}

/// Contract change. Owner ("I never said yes to this kind of create channel... if you want to do a new
/// channel like that, maybe a pop-up will be cleaner, but don't like what I did there at all"): Chat channel no
/// longer turns New into a channel with a name row where the box stood. It asks the channel's name in a small dialog
/// centred over New, which stays as it was under it (its pill on Coding thread); Esc closes it with nothing made.
#[gpui::test]
fn r6_chat_channel_asks_its_name_in_a_dialog(cx: &mut TestAppContext) {
    let vcx = covered_new(cx);
    let at = vcx.debug_bounds("start-kind-seg1").expect("the segment").center();
    vcx.simulate_click(at, Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("new-channel"), "Chat channel opens the name dialog");
    kind_pill_over(vcx, "start-kind-seg0");
    let dialog = vcx.debug_bounds("new-channel-dialog").expect("the dialog draws");
    let width = vcx.update(|w, _| f32::from(w.viewport_size().width));
    assert!((f32::from(dialog.center().x) - width / 2.).abs() <= 1.0, "centred in the window: {dialog:?} in {width}");
    assert!(vcx.debug_bounds("new-channel-name").is_none(), "no name row in the page");
    let kind = vcx.update(|_, cx| crate::chat::thread("new", cx).read(cx).new_kind);
    assert_ne!(kind, super::add::NewKind::Channel, "New stays as it was under the dialog");
    vcx.update(|w, _| w.activate_window());
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "Esc closes it");
    assert_eq!(vcx.update(|_, cx| crate::chat::thread("new", cx).read(cx).real_thread()), None, "and nothing is made");
    nova_kit::motion::set_virtual_now(None);
}

/// The walk's own path: the sidebar's New channel asks New, already open, for a channel.
/// Contract change (as above): the sidebar's New channel opens the same name dialog over New.
#[gpui::test]
fn r6_a_channel_asked_from_the_sidebar_opens_the_name_dialog(cx: &mut TestAppContext) {
    let vcx = covered_new(cx);
    vcx.update(|_, cx| cx.set_global(nova_shell::sidebar::NewWant(Some("channel"))));
    for _ in 0..2 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        vcx.run_until_parked();
    }
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("new-channel"), "the name dialog");
    nova_kit::motion::set_virtual_now(None);
}
