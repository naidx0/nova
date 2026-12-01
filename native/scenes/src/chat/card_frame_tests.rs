//! Every card in a thread shares one frame (docs/genui-plan.md slice 2).

/// A container drawn with the card hairline rounds by the kit card's radius; only an inner tile rounds 8.
#[test]
fn every_card_hairline_in_a_thread_rounds_by_the_kit_card() {
    let lines: Vec<&str> = include_str!("items.rs").lines().collect();
    let mut cards = 0;
    for (i, _) in lines.iter().enumerate().filter(|(_, l)| l.contains("border_color(t.border_card)")) {
        let round = lines[i.saturating_sub(4)..i].iter().rev().find(|l| l.contains(".rounded(")).map(|l| l.trim());
        let ok = round.is_some_and(|r| r.contains("CARD_RADIUS") || r.contains("radius::CARD") || r == ".rounded(u(8.))");
        assert!(ok, "items.rs:{}: {round:?}", i + 1);
        cards += usize::from(round.is_some_and(|r| r.contains("CARD")));
    }
    // Contract change (owner, Nov 29 12:50 walk, 03: "you see everything under it systematically"): the session line is
    // a compact row on its Pilot's tree now, no longer a card, so the thread has one card fewer.
    assert!(cards >= 8, "the scan found {cards} cards");
}

/// In a direct message a card starts under the bubbles; beside a face it keeps the text indent.
#[test]
fn a_card_starts_under_the_bubbles_in_a_direct_message() {
    assert_eq!(super::items::card_x(true), 0.);
    assert!(super::items::card_x(false) > 40.);
    let src = include_str!("items.rs");
    for card in ["status_card", "denied_card", "shown_card", "setting_card", "connect_card"] {
        let body = src.split(&format!("\nfn {card}(")).nth(1).unwrap_or_default();
        let body = &body[..body.find("\nfn ").unwrap_or(body.len())];
        assert!(body.contains(".ml(u(card_x(dm)))") && !body.contains(".ml(u(TEXT_X))"), "{card}");
        let width = if card == "connect_card" { ".max_w(u(POPUP_CARD_W))" } else { ".max_w(u(SHOWN_W))" };
        assert!(body.contains(width) && !body.contains(".w(u(440.))"), "{card}: one width");
    }
}

/// Contract change (Max, Nov 26 2026; was the compact pop-up card centred over the chat box, with a lead-in line that
/// said why the Pilot asks): the Ask tray is flush on the chat box, 24 in from each side, its foot tucked under the
/// box's top line so the two hairlines are one. It rises over the box by `dock_height`, and says nothing but its
/// question and choices.
#[gpui::test]
fn the_ask_tray_is_flush_on_the_chat_box_and_inset_from_its_sides(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _};
    use super::items::{dock_height, TRAY_INSET};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    for (items, choices) in [(data::items_106(), 3), (data::items_form(), 3)] {
        let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        view.update(cx, |v, cx| {
            v.set_items(items);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("dock-lead").is_none() && cx.debug_bounds("q-foot-1").is_none(), "no lead-in line and no foot");
        let mut at = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (tray, dock, boxed) = (at("q-card-1"), at("question-dock"), at("composer-dm:Lead-box"));
        assert_eq!(tray, dock, "the tray is the dock");
        assert_eq!((f32::from(tray.left() - boxed.left()), f32::from(boxed.right() - tray.right())), (TRAY_INSET, TRAY_INSET), "24 in from each side of the box: {tray:?} on {boxed:?}");
        let line = f32::from(nova_kit::units::hair(1.));
        assert_eq!(f32::from(tray.bottom() - boxed.top()), line, "its foot tucks under the box's top line: {tray:?} on {boxed:?}");
        assert_eq!(f32::from(boxed.top() - tray.top()), dock_height(choices), "it rises over the box by its head, rows and pads");
        assert_eq!(f32::from(tray.size.height), dock_height(choices) + line, "its own top line is one more");
        let (title, first) = (at("q-title-1"), at("q-opt-1-0"));
        assert_eq!(f32::from(title.left() - tray.left()), line + nova_kit::controls::card::PAD, "the question starts 16 in");
        assert_eq!(f32::from(first.size.height), nova_kit::controls::card::ROW_H, "a choice is the kit's option row");
        let above = at("bubble-0");
        assert!(cx.debug_bounds("q-key-1-0").is_some_and(|k| first.contains(&k.center()) && k.right() <= first.right()), "its number key ends the row");
        assert!(f32::from(tray.top() - above.bottom()) >= super::view::ThreadView::stack_gap() - 0.5, "the talk ends the stack's gap above the tray: {above:?} over {tray:?}");
    }
}

/// A question longer than the tray wraps (DECISIONS: never "..."): the tray grows by the lines it takes and the talk
/// still ends above it. The control is the one-line question of the test above, whose tray is `dock_height` exactly.
#[gpui::test]
fn a_long_question_wraps_and_the_talk_ends_above_the_taller_tray(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _, Item};
    use super::items::dock_height;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let mut q = data::question_106();
    q.title = "When the signup form goes live on the new site, which of these fields should it ask every new person for? ".repeat(4).into();
    let choices = q.options.len();
    view.update(cx, |v, cx| {
        v.set_items(vec![Item::bubble("Draft the signup form."), Item::PilotLine { mark: nova_kit::icons::Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }]);
        cx.notify();
    });
    cx.run_until_parked();
    // The frame the tray asks for once it has measured itself.
    for _ in 0..2 {
        view.update(cx, |_, cx| cx.notify());
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let mut at = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    let (tray, title, boxed, above) = (at("q-card-1"), at("q-title-1"), at("composer-dm:Lead-box"), at("bubble-0"));
    let line = nova_kit::typeface::line_of(nova_kit::Role::NAME);
    assert!(f32::from(title.size.height) >= 2.0 * line, "the question takes the lines it needs: {title:?}");
    assert!(title.right() <= tray.right(), "inside the tray: {title:?} in {tray:?}");
    let rise = f32::from(boxed.top() - tray.top());
    assert!((rise - dock_height(choices) - (f32::from(title.size.height) - super::items::TRAY_HEAD_H)).abs() < 1.0, "the tray grows by the question's extra lines: {rise}");
    assert!(f32::from(tray.top() - above.bottom()) >= super::view::ThreadView::stack_gap() - 0.5, "the talk ends the stack's gap above the taller tray: {above:?} over {tray:?}");
}

/// Max, Nov 26 2026: only a Pilot chat and a coding thread dock the open question. A channel keeps it as a card in
/// the timeline (the control: the same question, both ways).
#[gpui::test]
fn only_a_pilot_chat_and_a_coding_thread_dock_the_question(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _, Item};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let ask = || vec![Item::PilotLine { mark: nova_kit::icons::Mark::Lead, text: "".into(), citations: vec![], question: Some(data::question_106()), id: None, reactions: vec![] }];
    for (key, coding, docks) in [("dm:Lead", false, true), ("site-launch", false, false), ("dm:Priya Shah", false, false), ("dm:group-team", false, false), ("site-launch", true, true)] {
        let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::Fixtures.thread(key), cx));
        view.update(cx, |v, cx| {
            v.coding = coding;
            v.set_items(ask());
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |v, _| v.docked_question()), docks.then_some(0), "{key} coding {coding}");
        assert_eq!(cx.debug_bounds("question-dock").is_some(), docks, "{key} coding {coding}: the tray");
        assert_eq!(cx.debug_bounds("q-foot-0").is_some(), !docks, "{key} coding {coding}: the card in the timeline, with its Send");
        let placeholder = view.read_with(cx, |v, cx| v.composer.read(cx).area.read(cx).placeholder().to_string());
        assert_eq!(placeholder == super::view::OWN_ANSWER, docks, "{key} coding {coding}: the chat box offers the own answer only under the tray: {placeholder}");
    }
}

/// A channel keeps the question as a card in the talk, so it often lands right under the Pilot's own post: that post
/// names it and the card draws no second face. The control is the same card under a person's post, which names its
/// Pilot.
#[gpui::test]
fn a_card_under_its_pilots_own_post_draws_no_second_face(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _, Item, Who};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let lead = nova_kit::icons::Mark::Lead;
    let ask = || Item::PilotLine { mark: lead, text: "".into(), citations: vec![], question: Some(data::question_106()), id: None, reactions: vec![] };
    for (by, faced) in [(Who::me(), true), (Who::Pilot(lead), false)] {
        let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        view.update(cx, |v, cx| {
            v.set_items(vec![Item::message(by, "10:50", data::spans("One call before the build starts.")), ask()]);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("q-card-1").is_some(), "the card is in the talk");
        assert_eq!(cx.debug_bounds("post-face").is_some(), faced, "a face of its own only when the post above is not its Pilot's");
    }
}

/// Nov 26 owner screenshot 04.png: a connect card is one compact row, its filled Connect pill centred in it.
#[gpui::test]
fn the_connect_card_is_one_compact_row_with_a_filled_pill(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _};
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    view.update(cx, |v, cx| {
        v.set_items(data::items_cards());
        cx.notify();
    });
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    let card = cx.debug_bounds("connect-card-slack").expect("the Slack connect card");
    let go = cx.debug_bounds(nova_kit::controls::INK_PRIMARY).expect("its filled Connect pill");
    assert!(card.contains(&go.center()), "the filled pill is the connect card's action: {go:?} in {card:?}");
    assert!(f32::from(card.size.width) <= super::items::POPUP_CARD_W + 0.5, "compact: {card:?}");
    assert_eq!(f32::from(go.size.height), nova_kit::controls::card::PILL_H, "the card's filled pill is 32 high");
    let centred = f32::from(go.center().y) - f32::from(card.center().y);
    assert!(centred.abs() <= 0.5, "one centred row, {centred} off: {go:?} in {card:?}");
    assert!(f32::from(card.size.height) <= nova_kit::controls::card::TITLE_H + 2.0 * nova_kit::controls::card::PAD + 0.5, "one row tall, not a title over an action row: {card:?}");
}

/// Chats handoff #3: a channel header's avatar stack is one outlined button (the kit's outline pill), not bare faces
/// with only a hover fill.
#[test]
fn the_member_cluster_is_one_outlined_button() {
    let body = |src: &str| -> String {
        let at = src.find("
fn member_cluster(").expect("member_cluster is in mod.rs");
        let rest = &src[at + 1..];
        rest[..rest.find("
}
").expect("it ends")].to_string()
    };
    let outlined = |b: &str| b.contains("::controls::OUTLINE_W))") && b.contains(".border_color(t.border_card)");
    let planted = "
fn member_cluster(v) {
    who.rounded(u(6.)).hover(|d| d.bg(t.hover))
}
";
    assert!(!outlined(&body(planted)), "control: bare faces with a hover fill are caught");
    assert!(outlined(&body(include_str!("mod.rs"))), "the cluster draws the outline");
}

/// A Connect card that names a catalogue token connector before install has no browser sign-in to start: its click opens
/// that connector's Settings row, where the token is pasted. Before the resolution it tried the catalogue id as a stored
/// connector id and the click went nowhere.
#[gpui::test]
fn a_token_connector_connect_card_opens_its_settings_row(cx: &mut gpui::TestAppContext) {
    use super::data::{self, ChatSource as _};
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_with_clis("connect-card-route", nova_data::testing::fake_clis());
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_data::install(booted, cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
    let view = cx.update(|_, cx| crate::chat::thread("dm:Lead", cx));
    view.update(cx, |v, cx| {
        v.set_items(vec![data::Item::Connect { connector: "github".into(), name: "GitHub".into() }]);
        cx.notify();
    });
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert!(cx.debug_bounds("connect-action-github").is_some(), "the Connect button");
    cx.update(|window, cx| super::items::connect_sign_in("github".into(), window, cx));
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), nova_shell::Route::Dm("Lead".into()), "Settings is a sheet over the thread");
    assert!(cx.debug_bounds("connector-github").is_some(), "GitHub's Connect row");
    assert!(cx.debug_bounds("tool-gone").is_none(), "not the dead end");
}
