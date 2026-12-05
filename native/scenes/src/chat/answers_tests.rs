//! 688, review round 3: a posted card's pick is stored and reloads with it, a stale approval says so and sends
//! nothing, and a hidden answer row leaves the rows around it drawn as they read.
#![cfg(test)]
use super::*;
use crate::chat::real::items_of;
use data::{ChatSource, Item, Question, Who};
use gpui::TestAppContext;
use nova_data::sequence_core::threadtools::{Post, Scope};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn put(view: &Entity<ThreadView>, items: Vec<Item>, cx: &mut gpui::VisualTestContext) {
    view.update(cx, |v, cx| {
        v.set_items(items);
        cx.notify();
    });
    cx.run_until_parked();
}

fn scope(thread_id: i64) -> Scope {
    Scope { thread_id, pilot: "mate:ada".into(), read_only: false, on_its_own: false }
}

fn yes_no(s: &nova_data::sequence_core::Store, t: i64, title: &str) -> i64 {
    let card = Post::Card { kind: "question".into(), title: title.into(), body: "".into(), options: vec!["Yes".into(), "No".into()], fields: Default::default() };
    s.tool_thread_post(&scope(t), card).unwrap()["message_id"].as_i64().unwrap()
}

fn picks(items: &[Item]) -> Vec<(String, Option<usize>)> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::PilotLine { question: Some(q), .. } => Some((q.title.to_string(), q.picked)),
            _ => None,
        })
        .collect()
}

fn working() -> Item {
    Item::Thinking { mark: Mark::Shipper, state: MarkState::Working, label: "Working".into(), subs: vec![] }
}

#[gpui::test]
fn a_posted_cards_pick_is_stored_and_reloads_with_its_card(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-688-picks"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (t, first) = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        let first = yes_no(&s, t, "Ship the form?");
        yes_no(&s, t, "Add a phone field?");
        yes_no(&s, t, "Email the list?");
        (t, first)
    };
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
    let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::PilotLine { id: Some(k), .. } if *k == first)).expect("the first card"));
    view.read_with(cx, |v, _| assert_eq!(items::questions(&v.model.items, ix), Some(ix..ix + 3), "one turn's three cards page: {:?}", v.model.items));
    // The Pilot still works: the answer is queued, not yet a stored message.
    view.update(cx, |v, cx| {
        v.push(working(), cx);
        v.answer(ix, 0, cx);
        v.send_answer(ix, cx);
    });
    let queued: Vec<String> = api.queue_list(t).unwrap().into_iter().map(|q| q.text).collect();
    assert_eq!(queued, ["Yes"]);
    let three = vec![("Ship the form?".to_string(), Some(0)), ("Add a phone field?".into(), None), ("Email the list?".into(), None)];
    assert_eq!(picks(&items_of(&api, t, false, Mark::Shipper)), three, "the turn's reload keeps the pick");
    // The queued answer lands under the last of three Yes/No cards: it is the first card's answer, not the last's.
    api.store.lock().unwrap().add_message(t, "user", "text", "Yes").unwrap();
    assert_eq!(picks(&items_of(&api, t, false, Mark::Shipper)), three, "the last card does not take the first's answer");
    // One card answered: its answer under it is said once, by the card's line.
    let (one, card) = {
        let s = api.store.lock().unwrap();
        let one = s.create_thread("Form", "claude", None).unwrap();
        let card = yes_no(&s, one, "Ship the form?");
        s.card_answer(one, card, "No", "me").unwrap();
        s.add_message(one, "user", "text", "No").unwrap();
        (one, card)
    };
    let items = items_of(&api, one, false, Mark::Shipper);
    let at = items.iter().position(|i| matches!(i, Item::PilotLine { id: Some(k), .. } if *k == card)).unwrap();
    assert!(items::echoes_answer(&items, at + 1), "the answer sits right under its card: {items:?}");
    // A setup card has no stored pick: only a message naming one of its options answers it.
    let setup = {
        let s = api.store.lock().unwrap();
        let setup = s.create_thread("Setup", "claude", None).unwrap();
        let ask = nova_data::serde_json::json!({ "type": "question", "title": "Bring what you use?", "options": ["Claude Code", "Skip"], "tag": "setup:agents" });
        s.add_message(setup, "assistant", "question", &ask.to_string()).unwrap();
        s.add_message(setup, "user", "text", "Not sure yet").unwrap();
        setup
    };
    assert_eq!(picks(&items_of(&api, setup, false, Mark::Shipper)), [("Bring what you use?".to_string(), None)], "a message that names no option answers nothing");
}

#[gpui::test]
fn an_approval_whose_run_ended_says_so_and_sends_nothing(cx: &mut TestAppContext) {
    init(cx);
    cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-688-stale"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
    let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
    let q = Question { title: "Run the tests".into(), options, other: "approval-of-an-ended-run".into(), detail: "".into(), picked: None };
    let card = Item::PilotLine { mark: Mark::Shipper, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] };
    put(&view, vec![card, working()], cx);
    view.update(cx, |v, cx| {
        v.answer(0, 0, cx);
        v.send_answer(0, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(!v.model.items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(_), .. })), "the card goes: {:?}", v.model.items));
    assert!(api.queue_list(t).unwrap().is_empty(), "Allow is not sent as a message");
    let toasts = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
    assert!(toasts.iter().any(|t| t.as_ref() == "That question is no longer open: its run ended."), "{toasts:?}");
}

#[gpui::test]
fn a_hidden_answer_leaves_the_next_rows_header(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    let mut items = data::items_questions(false);
    items.push(Item::message(Who::me(), "10:51", vec![data::t("Add a phone field too.")]));
    put(&view, items.clone(), cx);
    view.read_with(cx, |v, _| {
        assert!(v.hidden(4), "the card's line says the answer");
        let ui = v.item_ui(5);
        assert_eq!((ui.continued, ui.head, ui.gap), (false, true, 24.0), "the follow-up keeps its name, avatar and time under the card");
    });
    if let Item::PilotLine { question: Some(q), .. } = &mut items[3] {
        q.picked = None;
    }
    put(&view, items, cx);
    view.read_with(cx, |v, _| assert!(!v.hidden(4) && v.item_ui(5).continued && !v.item_ui(5).head, "a drawn answer: the follow-up continues it"));
}

#[gpui::test]
fn an_opened_answer_checks_the_picked_option(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    put(&view, data::items_questions(false), cx);
    view.update(cx, |v, cx| v.open_answer(3, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("q-fold-3").is_some(), "opened");
    assert!(cx.debug_bounds("q-on-3-1").is_some() && cx.debug_bounds("q-on-3-0").is_none(), "the picked option is checked, no other");
}

#[test]
fn only_the_bare_answer_is_said_by_the_cards_line() {
    let mut q = data::question_106();
    q.picked = Some(1);
    let card = Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] };
    let echoes = |row: Item| items::echoes_answer(&[card.clone(), row], 1);
    assert!(echoes(Item::bubble("Email and name")) && echoes(Item::message(Who::me(), "10:50", vec![data::t("Email and name")])));
    assert!(!echoes(Item::bubble("Email and name, and a phone")), "a message that is not the answer is drawn");
    let mut file = Item::bubble("Email and name");
    if let Item::Bubble { attachment, .. } = &mut file {
        *attachment = Some("form.png".into());
    }
    assert!(!echoes(file), "with a file");
    let mut quoted = Item::bubble("Email and name");
    if let Item::Bubble { quote, .. } = &mut quoted {
        *quote = Some(data::Quote { name: "Lead".into(), text: "Which fields?".into(), id: None });
    }
    assert!(!echoes(quoted), "with a quote");
    let mut reacted = Item::message(Who::me(), "10:50", vec![data::t("Email and name")]);
    if let Item::Message { reactions, .. } = &mut reacted {
        reactions.push(data::Reaction { emoji: "+1".into(), count: 1, mine: false, agents: vec![] });
    }
    assert!(!echoes(reacted), "with a reaction");
}

/// #1045: clicking the picked choice again clears it (audit r0/r1): the suggested option stands as
/// the pick — clearing an explicit pick falls back to the suggestion and Send stays armed, never dead.
#[gpui::test]
fn clicking_the_picked_choice_again_clears_it(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    put(&view, data::items_106(), cx);
    // The suggested option (1, "Email and name") reads picked before any click.
    assert!(cx.debug_bounds("q-on-1-1").is_some() && cx.debug_bounds("q-on-1-0").is_none(), "the suggestion stands as the pick");
    let row = cx.debug_bounds("q-opt-1-2").expect("the third choice");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("q-on-1-2").is_some() && cx.debug_bounds("q-on-1-1").is_none(), "an explicit pick overrides the suggestion");
    view.read_with(cx, |v, _| assert_eq!(v.answers.get(&1), Some(&2)));
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("q-on-1-2").is_none() && cx.debug_bounds("q-on-1-1").is_some(), "cleared: the suggestion stands again");
    view.read_with(cx, |v, _| assert!(!v.answers.contains_key(&1), "the pick is cleared"));
    // Contract change (the Ask tray has no Send of its own): the chat box's blank send is armed by
    // the suggestion and answers it.
    assert!(cx.debug_bounds("q-go-1").is_none(), "the tray has no Send");
    view.read_with(cx, |v, cx| assert!(v.composer.read(cx).blank_sends, "the suggestion arms the chat box's blank send"));
    view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.send(cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("q-answer-1").is_some(), "the blank send answers with the suggestion");
}

/// #1045: one 4 px grid step more between the title and the first choice (12, was 8), and Send is the small pill.
/// Contract change: a Pilot chat docks its question in the Ask tray, so the card is a channel's.
#[gpui::test]
fn the_title_clears_the_choices_and_send_fits_the_card(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    put(&view, data::items_question_channel(), cx);
    let title = cx.debug_bounds("q-title-3").expect("the title");
    let first = cx.debug_bounds("q-opt-3-0").expect("the first choice");
    let gap = f32::from(first.top() - title.bottom());
    assert!((gap - nova_kit::units::sp_6).abs() <= 0.5, "title to first choice is 12 px: {gap}");
    let send = cx.debug_bounds("q-go-3").expect("Send drawn");
    assert_eq!(send.size.height, gpui::px(nova_kit::controls::PillSize::Medium.height()), "Send is the card's 40 pill (BRAND.md 16)");
}

/// Approvals are pills, after xai-ref/01-bot-thread-approval.jpg: no radio rows
/// and no Send; one click answers. Contract change (Good Company BRAND.md 12 and 16, Nov 19 2026; was the amber "Needs
/// your OK" eyebrow and shield tile, 28 px pills and a "..." menu): the needs-you glyph heads the ask (the
/// hand did not fit, so it is alert-circle now); Approve (filled ink) and
/// Decline (outline) are full pills 40 high and 120 wide at least; Always allow is a grey pill at the far right; the
/// card is ink at 3.5% in a hairline at corners 20. Contract change (full auto, Dec 4; was Approve, Always allow,
/// Decline with Always allow a grey pill between the pair): no card offers Always allow, even when the hub's options
/// name it, so the row is Approve and Decline, and Decline ends it at the far right.
#[gpui::test]
fn an_approval_answers_with_one_pill_click(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
    let q = Question { title: "Run psql against the production database?".into(), options, other: "ap1".into(), detail: "psql -f migrate.sql".into(), picked: None };
    let items = vec![Item::bubble("Migrate the users table."), Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }];
    put(&view, items, cx);
    assert!(cx.debug_bounds("q-opt-1-0").is_none() && cx.debug_bounds("q-go-1").is_none(), "no radio rows, no Send");
    assert!(cx.debug_bounds("q-eyebrow-1").is_none() && cx.debug_bounds("q-shield-1").is_none(), "no amber eyebrow, no shield");
    let (glyph, title) = (cx.debug_bounds("q-glyph-1").expect("the glyph"), cx.debug_bounds("q-title-1").expect("the ask"));
    assert_eq!(f32::from(glyph.size.height), crate::chat::items::APPROVAL_ICON);
    assert!(glyph.right() <= title.left() && glyph.center().y >= title.top() && glyph.center().y <= title.bottom(), "the glyph before the ask, on its line: {glyph:?} {title:?}");
    let (allow, deny) = (cx.debug_bounds("q-pill-1-0").expect("Approve"), cx.debug_bounds("q-pill-1-2").expect("Decline"));
    assert!(cx.debug_bounds("q-pill-1-1").is_none() && cx.debug_bounds("q-more-1").is_none(), "no third decision pill and no \"...\"");
    assert!(allow.top() == deny.top() && allow.right() < deny.left(), "one row: Approve first, Decline after it");
    // Contract change (thinner and longer; was 40 high, 120 wide at least): each is 32 high.
    for (p, name) in [(allow, "Approve"), (deny, "Decline")] {
        assert_eq!(f32::from(p.size.height), nova_kit::controls::card::PILL_H, "{name}: 32 high");
    }
    assert!(cx.debug_bounds("q-third-1").is_none(), "no Always allow: full auto keeps no rule");
    let card = cx.debug_bounds("q-card-1").expect("the card");
    let pad = f32::from(card.right() - deny.right());
    assert!(pad <= f32::from(allow.left() - card.left()) + 1.0, "Decline ends the row at the far right: {deny:?} {card:?}");
    cx.simulate_click(deny.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("q-answer-1").is_some() || cx.debug_bounds("q-mark-1-x").is_some(), "Deny answered it in one click");
}

/// Audit r1 (all three raters, after xai-ref/01-bot-thread-approval.jpg): an approval says what it will run in one grey
/// line under its title and stays a compact pop-up card. Contract change (full auto, Dec 4; was Approve, a grey Always
/// allow and Decline at 60:40:40): the row is Approve and Decline at 60:40.
#[gpui::test]
fn an_approval_shows_what_it_will_run(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let options = vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)];
    let q = Question { title: "Run psql?".into(), options, other: "ap1".into(), detail: "psql -f migrate.sql".into(), picked: None };
    let items = vec![Item::bubble("Migrate the users table."), Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }];
    put(&view, items, cx);
    // Kept clean: the command sits in a code well whose edge is the title's.
    let (title, well) = (cx.debug_bounds("q-title-1").expect("title"), cx.debug_bounds("q-detail-well-1").expect("the command's well"));
    assert!(cx.debug_bounds("q-detail-1").is_some_and(|d| well.contains(&d.center())), "the command is in its well");
    assert!(well.top() >= title.bottom() && (well.left() - title.left()).abs() < gpui::px(1.), "under the title, on its edge");
    assert!(cx.debug_bounds("q-mark-1-queued").is_none(), "no hook glyph: the Pilot's name heads the card");
    let deny = cx.debug_bounds("q-pill-1-2").expect("Decline");
    assert!(cx.debug_bounds("q-third-1").is_none(), "no third pill");
    let card = cx.debug_bounds("q-card-1").expect("card");
    // Contract change: the card is the compact pop-up width, not the chat's
    // whole column. Its primary and its quiet button split 60:40, 8 apart.
    assert!((card.size.width - gpui::px(items::POPUP_CARD_W)).abs() <= gpui::px(1.), "the compact pop-up width: {card:?}");
    let allow = cx.debug_bounds("q-pill-1-0").expect("Approve");
    let row = cx.debug_bounds("q-row-1").expect("the decision row");
    let (a, d) = (f32::from(allow.size.width), f32::from(deny.size.width));
    assert!((a / (a + d) - 0.60).abs() <= 0.02, "Allow takes 60 of 100 parts: {allow:?} {deny:?}");
    let filled = allow.size.width + deny.size.width + gpui::px(nova_kit::controls::card::PILL_GAP);
    assert_eq!(filled, row.size.width, "they fill the row: {filled:?} of {row:?}");
    assert!(deny.right() <= card.right() && (deny.left() - allow.right()).abs() <= gpui::px(9.), "Decline ends the row: {allow:?} {deny:?} {card:?}");
    // Contract change (Good Company BRAND.md 10, Nov 19 2026): a Pilot thread draws no face beside its posts; the top
    // bar's pill names the Pilot.
    assert!(cx.debug_bounds("post-face").is_none(), "no face beside the card in a Pilot thread");
}

#[test]
fn an_approval_detail_reads_the_tool_input() {
    use nova_data::serde_json::json;
    assert_eq!(data::approval_detail("Bash", Some(&json!({ "command": "psql -f a.sql\necho done" }))), "psql -f a.sql");
    assert_eq!(data::approval_detail("WebFetch", Some(&json!({ "url": "https://api.example.com" }))), "https://api.example.com");
    assert_eq!(data::approval_detail("Edit", Some(&json!({ "file_path": " src/a.rs " }))), "src/a.rs");
    assert_eq!(data::approval_detail("pay", Some(&json!({}))), "pay", "no known field: the tool's name");
    assert_eq!(data::approval_detail("pay", None), "pay");
}

/// Audit chats-r3 #6 (shot wide/116a): under an approval that waits, the waiting line said "Needs you" and restated
/// the card above it. Derived over every card kind (an approval, a question): while one waits unanswered the line is
/// its face only, no words. Controls: with no card, or once the card is answered, it says "Needs you".
#[gpui::test]
fn the_waiting_line_does_not_restate_a_card_that_waits(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let card = |detail: &str, picked| Item::PilotLine {
        mark: Mark::Lead,
        text: "".into(),
        citations: vec![],
        question: Some(data::Question { title: "Point About and Blog at the new domain?".into(), options: vec![("Approve".into(), true), ("Decline".into(), false)], other: "".into(), detail: detail.to_string().into(), picked }),
        id: None,
        reactions: vec![],
    };
    let think = Item::Thinking { mark: Mark::Lead, state: nova_kit::MarkState::Waiting, label: "Needs you".into(), subs: vec![] };
    // An approval names what it runs; a question does not (data::Question::detail).
    for (kind, detail) in [("approval", "sed -i s/old/new/ about.html"), ("question", "")] {
        put(&view, vec![Item::bubble("Fix both links."), card(detail, None), think.clone()], cx);
        assert!(cx.debug_bounds("waiting-face").is_some() && cx.debug_bounds("waiting-label").is_none(), "{kind} waits: the face only, no words");
        assert!(cx.debug_bounds("thinking-2").is_none(), "{kind} waits: no chevron either");
        put(&view, vec![Item::bubble("Fix both links."), card(detail, Some(0)), think.clone()], cx);
        assert!(cx.debug_bounds("waiting-label").is_some() && cx.debug_bounds("waiting-face").is_none(), "{kind} answered: the line says Needs you");
    }
    put(&view, vec![Item::bubble("Fix both links."), think], cx);
    assert!(cx.debug_bounds("waiting-label").is_some(), "no card: the line says Needs you");
}

/// A Pilot waiting on the person reads as waiting, its words still, never the working shimmer; a
/// working line keeps its shimmer. Neither carries a dot or the amber clock any more (Good Company BRAND.md 2, Nov 19).
#[gpui::test]
fn a_waiting_pilot_shows_the_clock_not_the_green_pulse(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let think = |state| Item::Thinking { mark: Mark::Lead, state, label: "Needs you".into(), subs: vec![] };
    put(&view, vec![Item::bubble("Fix both links."), think(nova_kit::MarkState::Waiting)], cx);
    assert!(cx.debug_bounds("waiting-label").is_some(), "waiting: the clock line");
    assert!(cx.debug_bounds("live-label").is_none(), "no green pulse");
    put(&view, vec![Item::bubble("Fix both links."), think(nova_kit::MarkState::Working)], cx);
    assert!(cx.debug_bounds("live-label").is_some() && cx.debug_bounds("waiting-label").is_none(), "working keeps its pulse");
}

/// A question's answer fills its row. Contract change (was Send 60
/// and Reply in thread 40): no card offers Reply in thread, so a channel's question card has Send alone, the whole
/// row wide; the message's hover keeps the real Reply in thread.
#[gpui::test]
fn a_questions_send_fills_its_row(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    put(&view, data::items_question_channel(), cx);
    assert!(cx.debug_bounds("q-reply-3").is_none(), "no Reply in thread on the card");
    let mut at = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
    let (row, go) = (at("q-row-3"), at("q-go-3"));
    assert!(go.left() == row.left() && (f32::from(row.right() - go.right())).abs() < 0.5, "Send fills the row: {go:?} in {row:?}");
}

/// Every approval is Approve and Decline alone at 60:40, whatever options the hub sent, and none offers Reply in thread.
/// Full auto (Dec 4) keeps no rule, so a tool approval whose options name "Always allow" draws no third pill either.
/// Was an_ask_with_no_rule_to_keep_is_approve_and_decline_alone (a tool approval drew Always allow at 60:40:40).
#[gpui::test]
fn every_approval_is_approve_and_decline_alone(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    let ask = |options: &[&str]| {
        let options = options.iter().map(|o| ((*o).into(), false)).collect();
        let q = Question { title: "Email the launch list?".into(), options, other: "".into(), detail: "".into(), picked: None };
        vec![Item::bubble("Announce it."), Item::PilotLine { mark: Mark::Lead, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] }]
    };
    for (options, last) in [(vec!["Allow", "Always allow", "Deny"], "q-pill-1-2"), (nova_data::sequence_core::threadtools::APPROVAL_OPTIONS.to_vec(), "q-pill-1-1")] {
        put(&view, ask(&options), cx);
        let mut at = |s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (row, approve, decline) = (at("q-row-1"), at("q-pill-1-0"), at(last));
        assert!(cx.debug_bounds("q-third-1").is_none(), "no third pill: {options:?}");
        let (a, d) = (f32::from(approve.size.width), f32::from(decline.size.width));
        assert!((a / (a + d) - 0.60).abs() <= 0.02, "Approve takes 60 of 100 parts: {approve:?} {decline:?}");
        assert!(approve.left() == row.left() && (f32::from(row.right() - decline.right())).abs() < 0.5, "the pair fills the row: {row:?}");
    }
}
