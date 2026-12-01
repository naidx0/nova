//! A Pilot's DM and its Details. The person's bubble wears the Pilot's colour; the face is the head
//! of Details and of a fresh DM, with no explaining line under the hero; the card from the Pilot's live face says what
//! it is doing and sets nothing (its settings live in Details); Details draws no empty section and its name is plain
//! title text; a rate limit is the shelf on the chat box; a Pilot's own words draw their mentions as names and keep the
//! comma after one; the staged "+" menu stands on its button at any zoom.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::ActiveTheme;
use nova_shell::{Chrome, Route};

use super::data::{self, Item, Span};

fn open(cx: &mut TestAppContext, route: Route, w: f32, h: f32) -> &mut VisualTestContext {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(w), px(h)));
    settle(vcx);
    vcx
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    open(cx, route, s.width, s.height)
}

fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
}

fn click(vcx: &mut VisualTestContext, sel: &str) {
    let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(b.center(), Modifiers::none());
    settle(vcx);
}

fn hex(c: gpui::Hsla) -> u32 {
    let r = c.to_rgb();
    [r.r, r.g, r.b].iter().fold(0u32, |a, v| (a << 8) | (v * 255.0).round() as u32)
}

/// DECISIONS, Pilot chat ("the user's bubble tinted in the Pilot's colour"; BRAND.md 3: 10%): in Lead's DM the
/// person's bubble is the page with a tenth of Lead's ink, not the grey.
#[gpui::test]
fn a_pilots_dm_tints_the_persons_bubble_with_its_colour(cx: &mut TestAppContext) {
    let vcx = scene(cx, "105");
    let t = vcx.update(|_, cx| cx.theme().clone());
    let tint = nova_kit::controls::mix(t.bg, Mark::Lead.color(&t), 0.10);
    assert_ne!(hex(tint), hex(t.fill), "the tint is not the grey");
    let sel = format!("dm-mine-fill-{:06x}", hex(tint));
    assert!(at(vcx, &sel).is_some(), "the person's bubble wears Lead's tint #{:06x}", hex(tint));
    assert!(at(vcx, &format!("dm-mine-fill-{:06x}", hex(t.fill))).is_none(), "and no bubble of theirs is the grey");
}

/// BRAND, Details pane ("The face is 56"; Grok Bot's bot hero): the face itself fills a 56 box at the head of
/// Details and of a fresh DM (it was the row's inset mark, about 36, under a heavier name), and the hero has no
/// explaining line (DECISIONS, Minimal text: "People aren't stupid. They can interpret things").
#[gpui::test]
fn the_details_head_and_the_dm_hero_are_the_pilots_face_itself(cx: &mut TestAppContext) {
    let vcx = scene(cx, "107d");
    let face = at(vcx, "details-face-drawn-56").expect("Details draws the face itself at 56");
    assert_eq!(f32::from(face.size.width).round(), 56.0, "{face:?}");
}

#[gpui::test]
fn a_fresh_dms_hero_is_the_face_and_the_name_with_no_line_under(cx: &mut TestAppContext) {
    let vcx = scene(cx, "105h");
    let face = at(vcx, "dm-hero-face-drawn-56").expect("the hero draws the face itself");
    assert!(f32::from(face.size.width) >= 48.0, "at least 48: {face:?}");
    assert!(at(vcx, "dm-hero-title").is_some(), "the hero names the Pilot");
    assert!(at(vcx, "dm-hero-sub").is_none(), "no line about earlier threads");
}

/// Max's walkthrough, Nov 21 2026 (no second panel repeating Model and Autonomy over Details): the card from
/// the Pilot's live face says what it is doing (its state, the run's newest steps, Stop) and sets nothing.
#[gpui::test]
fn the_pilots_card_says_what_it_is_doing_and_sets_nothing(cx: &mut TestAppContext) {
    let vcx = scene(cx, "107");
    assert!(at(vcx, "dm-panel").is_some(), "107 opens the card");
    for sel in ["dm-panel-head", "dm-card-now", "dm-now-step-0", "dm-stop"] {
        assert!(at(vcx, sel).is_some(), "{sel} is drawn");
    }
    for sel in ["dm-card-tools", "dm-card-autonomy", "dm-card-model", "dm-set-sandbox", "dm-set-brain", "dm-set-tools", "dm-set-autonomy", "dm-set-model", "dm-set-cap", "dm-set-memory-row"] {
        assert!(at(vcx, sel).is_none(), "{sel}: a setting lives in Details, not on the card");
    }
    // It hangs from the live face that opens it, over it, left edges together.
    let card = at(vcx, "dm-panel").unwrap();
    let face = (0..8).find_map(|ix| at(vcx, &format!("dm-thinking-face-{ix}"))).expect("the live face");
    let beside = card.bottom() <= face.top() || card.top() >= face.bottom();
    assert!(beside && (card.left() - face.left()).abs() <= px(13.0), "on the face: {card:?} {face:?}");
    click(vcx, "dm-stop");
    assert!(at(vcx, "dm-panel").is_none(), "Stop closes the card");
}

/// A live DM stores its run as one working line (`Item::Activity`), not a message's work: the card lists that run, in
/// flight while the Pilot's live row follows it, and the last run once it is done.
#[test]
fn the_card_reads_a_live_dms_run() {
    let items = super::items_107_live();
    assert!(items.iter().any(|i| matches!(i, Item::Activity { .. })), "107 is a live DM's shape");
    let (running, _, steps) = super::dm::current_work(&items).expect("the run");
    assert!(running && steps.len() > super::dm::NOW_STEPS, "in flight, with more steps than the card lists");
    let done: Vec<Item> = items.into_iter().filter(|i| !matches!(i, Item::Thinking { .. })).map(|mut i| {
        if let Item::Activity { steps, .. } = &mut i {
            steps.iter_mut().for_each(|s| s.running = false);
        }
        i
    }).collect();
    let (running, _, _) = super::dm::current_work(&done).expect("the last run");
    assert!(!running, "a run with no live row and no step in flight is done");
}

/// The door: in a DM where the Pilot works, its live face opens the card, and again closes it.
#[gpui::test]
fn the_live_face_opens_the_pilots_card(cx: &mut TestAppContext) {
    let vcx = scene(cx, "105");
    let face = (0..8).map(|ix| format!("dm-thinking-face-{ix}")).find(|s| at(vcx, s).is_some()).expect("the live face");
    assert!(at(vcx, "dm-panel").is_none(), "closed at first");
    click(vcx, &face);
    assert!(at(vcx, "dm-panel").is_some() && at(vcx, "dm-panel-head").is_some(), "the face opens the card");
    click(vcx, &face);
    assert!(at(vcx, "dm-panel").is_none(), "and closes it");
}

/// "More settings" under Details' Autonomy opens the Pilot's own page in Settings, never a second card over Details.
#[gpui::test]
fn more_settings_opens_the_pilots_page(cx: &mut TestAppContext) {
    let vcx = scene(cx, "107d");
    // Details holds the Pilot's settings the card no longer carries.
    for sel in ["dm-model", "dm-settings", "details-computer", "details-memory"] {
        assert!(at(vcx, sel).is_some(), "Details keeps {sel}");
    }
    click(vcx, "dm-settings");
    click(vcx, "dm-autonomy-menu-dm-autonomy-more");
    assert!(!vcx.update(|_, cx| nova_kit::overlays::is_open(super::dm::ID, cx)), "no card opens");
    let page = vcx.update(|_, cx| crate::pages::settings::sheet::shown(cx));
    assert_eq!(page.as_deref(), Some("pilots/lead"), "the Pilot's page in Settings");
}

/// DECISIONS, Minimal text (no empty-state filler), and the Details review: with no sub-threads the section is not
/// drawn, an empty Routines block is its New routine row alone, and the name is plain title text (no grey pill, no
/// pencil) that edits on a press.
#[gpui::test]
fn details_draws_no_empty_section_and_its_name_is_plain_text(cx: &mut TestAppContext) {
    let vcx = scene(cx, "107d");
    assert!(at(vcx, "details-sessions-empty").is_none(), "no \"No sub-threads yet\" box");
    assert!(at(vcx, "details-session-0").is_none(), "107d's Pilot has no sub-threads, so no section");
    assert!(at(vcx, "details-loops-empty").is_none(), "no \"No loops yet\" row");
    assert!(at(vcx, "details-create-loop").is_some(), "New routine stays");
    let (name, text) = (at(vcx, "details-name").expect("the name"), at(vcx, "details-name-text").expect("its words"));
    let pad = f32::from(name.size.width) - f32::from(text.size.width);
    assert!(pad <= 2.0 * nova_kit::units::sp_4 + 0.5, "the name is its words and a hover inset, no pencil: {name:?} {text:?}");
    click(vcx, "details-name");
    assert!(at(vcx, "details-name-field").is_some(), "a press edits it in place");
}

/// BRAND.md 20 (never a bordered white card for a notice): 114's rate limit is the shelf the chat box sits on,
/// not a card between the thread's rows; the message it came with still reads.
#[gpui::test]
fn the_rate_limit_is_the_shelf_on_the_chat_box(cx: &mut TestAppContext) {
    let vcx = scene(cx, "114");
    let shelf = at(vcx, "rate-limit").expect("the notice");
    let boxed = at(vcx, "composer-site-launch-box").expect("the chat box");
    assert!(shelf.top() < boxed.top() && shelf.bottom() >= boxed.top() - px(1.0), "it sits on the box: {shelf:?} over {boxed:?}");
    assert!(shelf.left() >= boxed.left() - px(1.0) && shelf.right() <= boxed.right() + px(1.0), "within the box's width: {shelf:?} {boxed:?}");
}

/// British spelling, as DECISIONS quotes Max ("colour").
#[test]
fn chat_copy_is_british() {
    assert!(super::DM_PROMPTS.contains(&"Summarise what changed in my channels today"), "{:?}", super::DM_PROMPTS);
    assert!(!super::DM_PROMPTS.iter().any(|p| p.contains("Summarize")));
    let obs = include_str!("obs.rs");
    assert!(obs.contains("Tooltip::text(\"Minimise\")") && !obs.contains("Tooltip::text(\"Minimize\")"), "the card's minimise tooltip");
}

/// "@word," keeps its comma in the sentence; the name is the word.
#[test]
fn a_mention_leaves_the_punctuation_after_it_in_the_sentence() {
    let mention = |n: &str| Span::Mention { name: n.to_string().into(), pilot: None };
    assert_eq!(data::spans("ask @Shipper, then go")[1..], [Span::Mention { name: "Shipper".into(), pilot: Some(Mark::Shipper) }, Span::Text(", then go".into())]);
    assert_eq!(data::spans_with("ask @wreb, then @Lead.", &[]), [Span::Text("ask ".into()), mention("wreb"), Span::Text(", then ".into()), mention("Lead"), Span::Text(".".into())]);
    // Control: a name with no punctuation after it, and a lone "@", read as before.
    assert_eq!(data::spans_with("@wreb go", &[]), [mention("wreb"), Span::Text(" go".into())]);
    assert_eq!(data::spans("a @ b"), [Span::Text("a @ b".into())]);
}

/// BRAND.md 10 ("NEVER leave a mention as plain @text"): in a Pilot's own chat its words draw a mention as
/// the name, as the person's do. 105k: Lead's "Two links broken on the signup page; @Shipper added both to the
/// checklist."
#[gpui::test]
fn a_pilots_own_words_draw_a_mention_as_its_name(cx: &mut TestAppContext) {
    let vcx = scene(cx, "105k");
    let items = super::items_own_run();
    let ix = items
        .iter()
        .position(|i| matches!(i, Item::PilotLine { mark: Mark::Lead, text, .. } if text.contains("@Shipper added both")))
        .expect("Lead's line naming Shipper");
    assert!(at(vcx, &format!("mention-chip-{ix}-Shipper")).is_some(), "the mention in Lead's words is its name");
    // Control: Shipper's own answer names no one.
    let plain = items.iter().position(|i| matches!(i, Item::PilotLine { text, .. } if text.contains("Added both links"))).expect("Shipper's answer");
    assert!(at(vcx, &format!("mention-chip-{plain}-Shipper")).is_none());
}

/// The staged "+" menu took the window's size as the layer's, so at any zoom but 1 it hung off its button.
#[test]
fn the_plus_stands_on_its_button_at_any_zoom() {
    use crate::pages::foundations::composer::plus_rect;
    for zoom in [1.0, 1.25, 0.8] {
        let (got, want) = (super::view::plus_at(1404.0 * zoom, 864.0 * zoom, zoom), plus_rect(1404.0, 864.0));
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(got.x, want.x) && near(got.y, want.y) && near(got.w, want.w) && near(got.h, want.h), "zoom {zoom}: {got:?} against {want:?}");
    }
}

/// The lines of `src` that build a segmented control through the kit's deprecated wrappers (`Segmented::new`, `.tint()`,
/// `.in_card()`), which say nothing about what the control is.
fn deprecated_segments(src: &str) -> Vec<usize> {
    let calls = [["Segmented", "::new("].concat(), [".ti", "nt()"].concat(), [".in_", "card()"].concat()];
    src.lines().enumerate().filter(|(_, l)| calls.iter().any(|c| l.contains(c.as_str()))).map(|(i, _)| i + 1).collect()
}

/// The kit's segmented control says which it is (`Segmented::view` switches a view or picks a value; `::filter`
/// narrows a list): the chat's settings rows and its start-kind pick build it that way, not through the deprecated
/// wrappers. Control: a planted wrapper call is found.
#[test]
fn the_chats_segmented_controls_say_which_they_are() {
    let planted = ["let s = Segmented", "::new(\"k\", W, 0)\n    .in_", "card();"].concat();
    assert_eq!(deprecated_segments(&planted), [1, 2], "the scan finds a planted wrapper");
    for (file, src) in [("items.rs", include_str!("items.rs")), ("mod.rs", include_str!("mod.rs"))] {
        assert!(deprecated_segments(src).is_empty(), "{file}: deprecated segmented calls on lines {:?}", deprecated_segments(src));
    }
}
