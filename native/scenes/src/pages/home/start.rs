//! 1048 Home's start view (Home and Mission Control, one job each; Grok's empty home in
//! GROK-REFS): one centred question, the new thread's composer, then quiet suggestion pills (A6, Nov 16: horizontal,
//! icon + label, 28 tall, wrap). A suggestion fills the composer; the composer sends as a new thread does. Needs you,
//! the boards and running work are Mission Control's.

use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, nav::ICON_GAP, sp_12, sp_4, sp_6};
use nova_kit::{u, ActiveTheme};

/// The three suggestions: a glyph and the words they put in the composer.
pub const SUGGESTIONS: [(&str, &str); 3] = [
    ("file-text", "Draft a plan for the next release"),
    ("search", "Find what is blocking the build"),
    ("message-square", "Summarise what changed today"),
];

/// A6: a suggestion is one quiet pill — icon + label, 28 tall, a hairline outline, the row wraps.
pub const PILL_H: f32 = 28.0;

pub fn body(window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let view = crate::chat::thread("new", cx);
    let composer = view.read(cx).composer.clone();
    // BRAND 6: 8 between the pills of one group, 10 between an icon and its word.
    let mut pills = div().flex().flex_wrap().justify_center().gap(u(sp_4));
    for (i, &(glyph, text)) in SUGGESTIONS.iter().enumerate() {
        let target = composer.clone();
        pills = pills.child(
            div()
                .id(ElementId::NamedInteger("home-suggestion".into(), i as u64))
                .debug_selector(move || format!("home-suggestion-{i}"))
                .h(u(PILL_H))
                .px(u(sp_6))
                .flex()
                .items_center()
                .gap(u(ICON_GAP))
                .border(hair(0.5))
                .border_color(t.border_card)
                .rounded_full()
                .cursor_pointer()
                .hover(|d| d.bg(t.hover))
                .on_click(move |_, window, cx| {
                    target.update(cx, |c, cx| {
                        c.set_text(text, cx);
                        c.focus(window, cx);
                    });
                })
                .child(div().debug_selector(move || format!("home-suggestion-icon-{i}")).child(icon(glyph, 12., t.text2)))
                .child(label(text, Role::SECONDARY, t.text2).debug_selector(move || format!("home-suggestion-text-{i}"))),
        );
    }
    // The start block is New's own (Home and New are the same): Home adds
    // its suggestions under it.
    let block = view.clone().update(cx, |v, cx| crate::chat::start_block(v, view.clone(), ("home-start", "home-composer"), Some(pills.into_any_element()), window, cx));
    // Needs you sits under the start box while something waits (docs/sidebar-clean-plan.md slice 1: Mission Control
    // leaves the sidebar); the page scrolls when "View N more" opens the whole list.
    let width = super::ui::fit(nova_kit::units::CHAT_COLUMN);
    // "See all" opens Needs you in full: what was asked earlier, the running work and the controls (slice 4).
    let all = nova_kit::controls::Button::quiet_text("home-needs-all", "See all").on_click(|_, window, cx| crate::pages::factory::open_needs(window, cx));
    let home = super::state(cx);
    let needs = super::waiting::on_home(&home, window, cx).map(|card| {
        div()
            .debug_selector(|| "home-needs".into())
            .w(u(width))
            .mt(u(sp_12))
            .flex()
            .flex_col()
            .gap(u(sp_4))
            .child(div().debug_selector(|| "home-needs-card".into()).child(card))
            .child(div().flex().justify_end().child(div().debug_selector(|| "home-needs-all".into()).child(all)))
    });
    let quiet = super::waiting::quiet_on_home(&home, cx).map(|line| div().w(u(width)).mt(u(sp_12)).flex().justify_center().child(line));
    div()
        .id("home-start-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(div().min_h_full().flex().flex_col().items_center().justify_center().px(u(sp_12)).py(u(sp_12)).child(block).children(needs).children(quiet))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    /// Contract change (the new-thread plan, after T3 Code): Home and New still draw one start block, but nothing sits
    /// over the chat box. The Thread/Channel switch and the Add chip are gone: what it becomes is chosen from New, and a
    /// thread invites people from its header once it exists. Under the box, one line: folder, computer, worktree, branch.
    #[gpui::test]
    fn home_and_new_draw_one_start_block_with_nothing_over_the_chat_box(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, sel: &'static str| cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
        // What the block is made of, measured against its own column so the two pages can be compared.
        let shape = |cx: &mut gpui::VisualTestContext, col: &'static str, composer: &'static str| {
            let (col, composer) = (b(cx, col), b(cx, composer));
            ["start-question", "strip-folder", "start-line"].map(|sel| {
                let r = b(cx, sel);
                (f32::from(r.left() - col.left()).round(), f32::from(r.top() - composer.top()).round(), f32::from(r.size.width).round())
            })
        };
        let composer = b(cx, "home-composer");
        for gone in ["new-kind", "new-add"] {
            assert!(cx.debug_bounds(gone).is_none(), "{gone} is no longer over the chat box");
        }
        // Contract change: who answers stands over the box and the place picks under it
        // (were both on the hero row; before that, Nov 27, nothing under the box).
        let question = b(cx, "start-question");
        let line = b(cx, "start-line");
        assert!(question.bottom() <= composer.top() && line.top() >= composer.bottom(), "who answers over the box, the picks under it: {question:?} {line:?} {composer:?}");
        let folder = b(cx, "strip-folder");
        assert!(folder.top() >= line.top() && folder.bottom() <= line.bottom(), "the folder is on it");
        let on_home = shape(cx, "home-start", "home-composer");
        assert!(b(cx, "home-suggestion-0").top() >= composer.bottom(), "Home's suggestions come under the block");

        // A channel (asked for from New) has no folder line, and the chat box does not move.
        cx.update(|_, cx| crate::chat::thread("new", cx).update(cx, |v, cx| v.set_new_kind(crate::chat::add::NewKind::Channel, cx)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("strip-folder").is_none(), "a channel has no folder line");
        assert_eq!(b(cx, "home-composer").top(), composer.top(), "the chat box did not move");

        // New is the same block: every part sits where Home has it.
        cx.update(|_, cx| crate::chat::thread("new", cx).update(cx, |v, cx| v.set_new_kind(crate::chat::add::NewKind::Chat, cx)));
        cx.update(|w, cx| nova.update(cx, |v, cx| v.go_to(nova_shell::Route::NewThread, w, cx)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        assert_eq!(shape(cx, "new-start", "new-composer"), on_home, "New draws Home's start block");
    }

    /// docs/sidebar-clean-plan.md slice 1 (it moves to Home alone): Home holds Needs you.
    /// While something waits its card sits under the start box and the Home row wears the one light; with nothing
    /// waiting Home is the start page alone and the row is dark.
    #[gpui::test]
    fn needs_you_sits_under_homes_start_box_only_while_something_waits(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        fn open(p: super::super::Preset, cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
            // The preset stages its Needs you list and the sidebar's count; Home is opened whatever page it names.
            let _ = super::super::scene(p);
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
            vcx.run_until_parked();
            vcx
        }
        let cx1 = open(super::super::Preset::Overview, cx);
        let waiting = cx1.update(|_, cx| super::super::state(cx).waiting.len());
        assert!(waiting > 0, "control: the preset has something waiting");
        let (block, needs) = (cx1.debug_bounds("home-start").expect("the start block"), cx1.debug_bounds("home-needs").expect("Needs you on Home"));
        assert!(needs.top() >= block.bottom(), "under the start box: {needs:?} {block:?}");
        // Contract change (ui-r4 #15): the deck counts by its page ("1 of 2"), not a second count pill.
        assert!(cx1.debug_bounds("home-deck-page").is_some(), "its waiting card");
        assert!(cx1.debug_bounds("sb-home-light").is_some(), "the Home row wears the light");
        // Slice 4: See all opens Needs you in full, a page of its own with no tabs.
        let all = cx1.debug_bounds("home-needs-all").expect("See all under the card");
        cx1.simulate_click(all.center(), gpui::Modifiers::none());
        cx1.run_until_parked();
        assert_eq!(cx1.update(|_, cx| crate::pages::factory::state(cx).view), crate::pages::factory::View::Needs, "Needs you in full");
        assert!(cx1.debug_bounds("factory-tabs").is_none(), "no tabs");
        // One window at a time: the sidebar reads the staged count when it draws.
        cx1.update(|w, _| w.remove_window());
        cx1.run_until_parked();

        let cx2 = open(super::super::Preset::Empty, cx);
        assert_eq!(cx2.update(|_, cx| super::super::state(cx).waiting.len()), 0, "control: nothing waits");
        assert!(cx2.debug_bounds("home-start").is_some(), "the start box");
        assert!(cx2.debug_bounds("home-needs").is_none(), "no Needs you on a quiet Home");
        assert!(cx2.debug_bounds("sb-home-light").is_none(), "the Home row is dark");
    }

    /// Fable's home digest (Nov 24 2026, slice 1): Home's Needs you is a deck. One waiting ask shows at a time with
    /// "1 of N"; Later, at the card's far right, moves to the next and leaves the first one waiting; the last Later
    /// comes back round to the first.
    #[gpui::test]
    fn home_shows_one_waiting_ask_at_a_time_and_later_moves_on(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        let ids: Vec<String> = vcx.update(|_, cx| super::super::state(cx).waiting.iter().map(|w| w.id.to_string()).collect());
        assert!(ids.len() >= 2, "control: more than one ask waits");
        let at = |vcx: &mut gpui::VisualTestContext, sel: String| vcx.debug_bounds(Box::leak(sel.into_boxed_str()));
        let shown = |vcx: &mut gpui::VisualTestContext| ids.iter().filter(|id| at(vcx, format!("home-deck-ask-{id}")).is_some()).cloned().collect::<Vec<_>>();
        assert_eq!(shown(vcx), vec![ids[0].clone()], "one ask at a time, the first");
        assert!(at(vcx, "home-deck-page".into()).is_some() && at(vcx, "home-deck-face".into()).is_some(), "its page and its asker's face");
        let (deck, later) = (at(vcx, "home-deck".into()).expect("the deck"), at(vcx, "home-deck-later".into()).expect("Later"));
        let pad = nova_kit::units::u(super::super::ui::PAD);
        assert!((f32::from(deck.right() - pad - later.right())).abs() <= 1., "Later sits at the far right: {later:?} in {deck:?}");
        // The cards behind show as edges, two at most, and the card wears its status in our tokens.
        let behind = (1..=2).filter(|k| at(vcx, format!("home-deck-edge-{k}")).is_some()).count();
        assert_eq!(behind, (ids.len() - 1).min(2), "the cards behind show as edges");
        let edge = at(vcx, "home-deck-edge-1".into()).expect("the first edge");
        assert!(edge.top() >= deck.bottom() && edge.left() > deck.left(), "under the card and stepped in: {edge:?} {deck:?}");
        // Contract change (ui-r4 #15, Nov 25): the status shows only when it says more than the head ("Done", not "Needs you").
        let says_more = |vcx: &mut gpui::VisualTestContext, i: usize| vcx.update(|_, cx| matches!(super::super::state(cx).waiting[i].kind, super::super::data::WaitKind::Merge | super::super::data::WaitKind::Draft));
        assert_eq!(at(vcx, "home-deck-status".into()).is_some(), says_more(vcx, 0), "the first card's status marker");
        // ui-r4 #15: "1 of N" is the deck's one count, no "N" pill beside it.
        assert!(at(vcx, "home-waiting-count".into()).is_none(), "no second count beside the page");
        for k in 1..=ids.len() {
            let later = at(vcx, "home-deck-later".into()).expect("Later");
            vcx.simulate_click(later.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            // The decided card swipes off; the
            // next card is the deck's once it has come up, and the one leaving takes a click until then.
            nova_kit::motion::run_out();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            assert_eq!(shown(vcx), vec![ids[k % ids.len()].clone()], "Later moves on ({k})");
            assert_eq!(at(vcx, "home-deck-status".into()).is_some(), says_more(vcx, k % ids.len()), "card {k}: a status only when it says more");
            assert_eq!(vcx.update(|_, cx| super::super::state(cx).waiting.len()), ids.len(), "and leaves every ask waiting");
        }
    }

    /// GenUI's trend hook (#2226): an ask whose thread has a shown trend wears it on its deck card; one without draws none.
    #[gpui::test]
    fn the_deck_card_shows_its_threads_trend_and_none_without_one(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("home-deck-trend").is_none(), "control: no ask has a trend yet");
        let trend = serde_json::json!({"label": "Signups", "value": 120, "before": 100, "delta": 20.0, "series": [80, 95, 100, 120]});
        vcx.update(|w, cx| super::super::update(w, cx, |s| s.waiting[0].trend = Some(trend)));
        vcx.run_until_parked();
        let (card, fig) = (vcx.debug_bounds("home-deck").expect("the deck"), vcx.debug_bounds("home-deck-trend").expect("the first ask's trend is drawn"));
        assert!(fig.top() >= card.top() && fig.bottom() <= card.bottom(), "the trend sits inside its card: {fig:?} in {card:?}");
        let later = vcx.debug_bounds("home-deck-later").expect("Later");
        vcx.simulate_click(later.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("home-deck-trend").is_none(), "the next ask has no trend and draws none");
    }

    /// Deck slice 4: the focused card takes S (Later: the next ask, none answered), N (the other action) and Y (the main
    /// one), with no legend.
    #[gpui::test]
    fn the_focused_deck_card_takes_y_n_and_s(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        // Contract change: the head no longer says what today spent: cost is not
        // relevant to the person.
        assert!(vcx.debug_bounds("home-deck-spent").is_none(), "the head shows no spend");
        let waiting = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| super::super::state(cx).waiting.iter().map(|w| (w.id.to_string(), w.actions.iter().map(|a| (a.id.to_string(), a.primary)).collect::<Vec<_>>())).collect::<Vec<_>>());
        let shown = |vcx: &mut gpui::VisualTestContext, id: &str| vcx.debug_bounds(Box::leak(format!("home-deck-ask-{id}").into_boxed_str())).is_some();
        let focus = |vcx: &mut gpui::VisualTestContext| {
            let face = vcx.debug_bounds("home-deck-face").expect("the asker's face");
            vcx.simulate_click(face.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        let before = waiting(vcx);
        assert!(before.len() >= 2, "control: two asks wait");
        focus(vcx);
        vcx.simulate_keystrokes("s");
        vcx.run_until_parked();
        assert!(shown(vcx, &before[1].0) && waiting(vcx).len() == before.len(), "S is Later: the next ask, none answered");
        for _ in 1..before.len() {
            vcx.simulate_keystrokes("s");
            vcx.run_until_parked();
        }
        assert!(shown(vcx, &before[0].0), "S once per ask comes back round to the first");
        let (first, acts) = before[0].clone();
        let main = acts.iter().find(|a| a.1).map(|a| a.0.clone()).expect("the first ask has a main action");
        focus(vcx);
        vcx.simulate_keystrokes("y");
        vcx.run_until_parked();
        let after = waiting(vcx);
        assert!(!after.iter().any(|w| w.0 == first), "Y answers the focused ask with its main action ({main})");
        assert_eq!(after.len(), before.len() - 1, "and only that one");
        if let Some((next, acts)) = after.first().cloned().filter(|(_, a)| a.iter().any(|a| !a.1 && ["decline", "approve", "merge", "send"].contains(&a.0.as_str()))) {
            focus(vcx);
            vcx.simulate_keystrokes("n");
            vcx.run_until_parked();
            assert!(!waiting(vcx).iter().any(|w| w.0 == next), "N answers with the other action: {acts:?}");
        }
    }

    /// The Autonomy switch at the Needs you head's right reads on only on "Full access"; off sets
    /// "Ask first" (Read only shows as off and the switch never sets it). Changed contract (full autonomy never asks):
    /// the switch used to turn the spend and install guardrails on with every flip; it now leaves the person's
    /// guardrails as they set them.
    #[gpui::test]
    fn the_autonomy_switch_sets_every_pilots_default_and_leaves_the_guardrails(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        let read = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| {
            let s = super::super::state(cx);
            let g = |w: &str| s.guardrails[super::super::real::GUARD_WORDS.iter().position(|x| *x == w).unwrap()];
            (s.autonomy(), s.value("permissions"), g("spend"), g("install"))
        });
        let (head, switch) = (vcx.debug_bounds("home-deck-page").expect("the head"), vcx.debug_bounds("home-autonomy").expect("the switch"));
        assert!((f32::from(switch.center().y - head.center().y)).abs() <= 2., "in the Needs you head: {switch:?} {head:?}");
        let flip = |vcx: &mut gpui::VisualTestContext| {
            let b = vcx.debug_bounds("home-autonomy").expect("the switch");
            vcx.simulate_click(b.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        let (on, ..) = read(vcx);
        assert!(on, "control: the sample starts on Full access");
        vcx.update(|w, cx| super::super::update(w, cx, |s| for word in ["spend", "install"] {
            s.toggle_guardrail(super::super::real::GUARD_WORDS.iter().position(|x| *x == word).unwrap(), false);
        }));
        vcx.run_until_parked();
        assert_eq!(read(vcx), (true, "Full access", false, false), "control: both guardrails off");
        flip(vcx);
        assert_eq!(read(vcx), (false, "Ask first", false, false), "off is Ask first; the guardrails stay off");
        flip(vcx);
        assert_eq!(read(vcx), (true, "Full access", false, false), "on is Full access; nothing turned on asks");
        vcx.update(|w, cx| super::super::update(w, cx, |s| s.pick("permissions", 3)));
        vcx.run_until_parked();
        assert!(!read(vcx).0, "Read only shows as off");
        flip(vcx);
        assert_eq!(read(vcx).1, "Full access", "the switch never sets Read only");
        // The 720 window: the head keeps the switch and the page inside the card, past the title (ui-r4 #15: the page is
        // the deck's one count).
        vcx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(1100.)));
        vcx.run_until_parked();
        let (deck, count, switch) = (vcx.debug_bounds("home-deck").expect("the deck"), vcx.debug_bounds("home-deck-page").expect("the page"), vcx.debug_bounds("home-autonomy").expect("the switch"));
        assert!(count.right() <= deck.right() && switch.left() >= deck.left() + gpui::px(140.), "the head fits at 720: {switch:?} {count:?} in {deck:?}");
        assert!(vcx.debug_bounds("home-deck-spent").is_none(), "no spend at 720 either");
    }

    /// An Autonomy tag on Needs you did not say what it meant. The switch says what it does: "Pilots decide", and on hover that Pilots answer their
    /// own approvals and never stop to ask. On with nothing waiting, Home says they act on their own and keeps the switch beside
    /// it (nothing ever waits under full autonomy, so the deck's switch never shows); off, it says nothing.
    #[test]
    fn the_pilots_decide_switch_says_what_it_does() {
        use super::super::waiting::{PILOTS_DECIDE, PILOTS_DECIDE_EMPTY, PILOTS_DECIDE_OFF, PILOTS_DECIDE_TIP};
        let rec = std::sync::Arc::new(Drawn::default());
        let mut app = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        app.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = app.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        let drawn = |rec: &Drawn, s: &str| rec.0.lock().unwrap().iter().any(|l| l == s);
        assert!(drawn(&rec, PILOTS_DECIDE) && !drawn(&rec, "Autonomy"), "the head's switch reads {PILOTS_DECIDE}");
        let tip: &'static str = Box::leak(format!("tooltip-{PILOTS_DECIDE_TIP}").into_boxed_str());
        assert!(vcx.debug_bounds(tip).is_none(), "control: no hover line before the hover");
        let at = vcx.debug_bounds("home-pilots-decide").expect("the switch").center();
        vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        vcx.executor().advance_clock(std::time::Duration::from_millis(600));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds(tip).is_some(), "on hover it says what it does");
        let on = vcx.update(|_, cx| super::super::state(cx).autonomy());
        assert!(on && vcx.debug_bounds("home-pilots-decide-empty").is_none(), "control: on, with asks waiting, the deck shows");
        let redraw = |vcx: &mut gpui::VisualTestContext, f: &dyn Fn(&mut super::super::HomeState)| {
            vcx.update(|w, cx| super::super::update(w, cx, f));
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        redraw(vcx, &|s| s.waiting.clear());
        assert!(vcx.debug_bounds("home-deck").is_none() && vcx.debug_bounds("home-pilots-decide-empty").is_some(), "on with nothing waiting: Pilots act on their own");
        let on_at = vcx.debug_bounds("home-autonomy").expect("and the switch is still there to turn it off");
        assert!(drawn(&rec, PILOTS_DECIDE_EMPTY), "in its words");
        redraw(vcx, &|s| s.set_autonomy(false));
        assert!(vcx.debug_bounds("home-pilots-decide-empty").is_none(), "off: it no longer says Pilots act on their own");
        let off_at = vcx.debug_bounds("home-autonomy").expect("off with nothing waiting, the switch is still there to turn it on");
        assert_eq!(on_at, off_at, "and it stays where it was");
        assert!(drawn(&rec, PILOTS_DECIDE_OFF), "off, in its words");
    }

    /// Deck slice 4: the keys belong to the focused card only; a Y typed in Home's box types a letter and decides nothing.
    #[gpui::test]
    fn a_y_typed_in_the_box_decides_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        let n = vcx.update(|_, cx| super::super::state(cx).waiting.len());
        let face = vcx.debug_bounds("home-deck-face").expect("the asker's face");
        vcx.simulate_click(face.center(), gpui::Modifiers::none());
        let bx = vcx.debug_bounds("home-composer").expect("Home's box");
        vcx.simulate_click(bx.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.simulate_keystrokes("y n s");
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| super::super::state(cx).waiting.len()), n, "nothing is answered");
        assert!(vcx.debug_bounds("home-deck-page").is_some(), "the deck is still there");
        let first = vcx.update(|_, cx| super::super::state(cx).waiting[0].id.to_string());
        assert!(vcx.debug_bounds(Box::leak(format!("home-deck-ask-{first}").into_boxed_str())).is_some(), "and still on the first ask (no Later)");
    }

    /// The no-op text system, keeping every line the window lays out (tests/real_glue.rs).
    #[derive(Default)]
    struct Drawn(std::sync::Mutex<Vec<String>>);

    impl gpui::PlatformTextSystem for Drawn {
        fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
            gpui::NoopTextSystem.add_fonts(fonts)
        }
        fn all_font_names(&self) -> Vec<String> {
            gpui::NoopTextSystem.all_font_names()
        }
        fn font_id(&self, descriptor: &gpui::Font) -> gpui::Result<gpui::FontId> {
            gpui::NoopTextSystem.font_id(descriptor)
        }
        fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
            gpui::NoopTextSystem.font_metrics(font_id)
        }
        fn typographic_bounds(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Bounds<f32>> {
            gpui::NoopTextSystem.typographic_bounds(font_id, glyph_id)
        }
        fn advance(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
            gpui::NoopTextSystem.advance(font_id, glyph_id)
        }
        fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
            gpui::NoopTextSystem.glyph_for_char(font_id, ch)
        }
        fn glyph_raster_bounds(&self, params: &gpui::RenderGlyphParams) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
            gpui::NoopTextSystem.glyph_raster_bounds(params)
        }
        fn rasterize_glyph(&self, params: &gpui::RenderGlyphParams, raster_bounds: gpui::Bounds<gpui::DevicePixels>) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            gpui::NoopTextSystem.rasterize_glyph(params, raster_bounds)
        }
        fn layout_line(&self, text: &str, font_size: gpui::Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
            self.0.lock().unwrap().push(text.to_string());
            gpui::NoopTextSystem.layout_line(text, font_size, runs)
        }
        fn recommended_rendering_mode(&self, font_id: gpui::FontId, font_size: gpui::Pixels) -> gpui::TextRenderingMode {
            gpui::NoopTextSystem.recommended_rendering_mode(font_id, font_size)
        }
    }

    /// Cost is not relevant to the person. Home at its widest
    /// draws no cost, though the sample spent today: no spend in the deck's head, no USD or $ anywhere on the page.
    /// Control: the same recorder reads the head's switch beside the page.
    #[test]
    fn home_draws_no_cost_even_when_today_spent() {
        let rec = std::sync::Arc::new(Drawn::default());
        let mut app = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        app.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Waiting);
        let (_nova, vcx) = app.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| super::super::state(cx).overview.spend_today_usd), Some(9.40), "control: the sample spent today");
        let drawn = rec.0.lock().unwrap().clone();
        assert!(vcx.debug_bounds("home-deck-page").is_some() && drawn.iter().any(|l| l == super::super::waiting::PILOTS_DECIDE), "control: the deck's head is drawn and read: {drawn:?}");
        assert!(vcx.debug_bounds("home-deck-spent").is_none(), "no spend beside the page");
        let cost: Vec<&String> = drawn.iter().filter(|l| l.contains("USD") || l.contains('$')).collect();
        assert!(cost.is_empty(), "no cost anywhere on Home: {cost:?}");
    }

    /// A decided card swipes out of the way. Approve sends
    /// the card off to the right whole, on its own card that covers the deck under it, while the next card comes up from
    /// the stack, a little in at each side and below its place; the approved card is gone at 280 ms, the next one is at
    /// rest at 300 ms, and only then does the head's count change. Under reduced motion the swap and the count are
    /// instant, and where the next ask stands then is its rest.
    #[test]
    fn approving_a_deck_card_swipes_it_off_to_the_right() {
        let rec = std::sync::Arc::new(Drawn::default());
        let mut app = TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        app.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let t0 = std::time::Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(ms)));
        let frame = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        let get = |vcx: &mut gpui::VisualTestContext, sel: String| vcx.debug_bounds(Box::leak(sel.into_boxed_str()));
        let counted = |rec: &Drawn, n: &str| rec.0.lock().unwrap().iter().any(|l| l == n);
        let mut rest = None;
        for reduce in [true, false] {
            at(0);
            let _ = super::super::scene(super::super::Preset::Waiting);
            let (_nova, vcx) = app.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
            vcx.update(|_, cx| cx.set_reduce_motion(reduce));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
            vcx.run_until_parked();
            // The page's own entrance runs out first, so the card stands at rest where it is measured.
            let go = nova_kit::motion::SETTLE_PAST.as_millis() as u64;
            at(go);
            frame(vcx);
            let (first, next, main, n) = vcx.update(|_, cx| {
                let s = super::super::state(cx);
                (s.waiting[0].id.to_string(), s.waiting[1].id.to_string(), s.waiting[0].actions.iter().find(|a| a.primary).map(|a| a.id.to_string()).expect("a main action"), s.waiting.len())
            });
            let (before, after) = (format!("1 of {n}"), format!("1 of {}", n - 1));
            assert!(counted(&rec, &before), "control: the head reads {before}");
            rec.0.lock().unwrap().clear();
            let approve = get(vcx, format!("deck-{main}")).expect("its main action");
            vcx.simulate_click(approve.center(), gpui::Modifiers::none());
            frame(vcx);
            // Measured from the deck's own top: Home centres its column, so the page moves as the stack's edge folds away.
            let deck = get(vcx, "home-deck".into()).expect("the deck");
            let ask = get(vcx, format!("home-deck-ask-{next}")).expect("the next ask is on top");
            let shown = gpui::Bounds::new(ask.origin - deck.origin, ask.size);
            assert!(get(vcx, format!("home-deck-ask-{first}")).is_none(), "the approved ask is not read as shown");
            if reduce {
                assert!(get(vcx, "home-deck-gone-0".into()).is_none(), "reduced motion: nothing leaves");
                assert!(counted(&rec, &after), "reduced motion: the count is {after} at once");
                rest = Some(shown);
            } else {
                let rest = rest.expect("the reduced run found the rest");
                let g0 = get(vcx, "home-deck-gone-0".into()).expect("the approved card is leaving");
                assert!((f32::from(g0.left() - deck.left())).abs() < 0.5 && (f32::from(g0.size.width - deck.size.width)).abs() < 0.5, "it starts where it stood, as wide as the deck: {g0:?} {deck:?}");
                assert!((f32::from(g0.size.height - deck.size.height)).abs() < 0.5, "its card covers the deck under it: {g0:?} {deck:?}");
                let below = f32::from(shown.top() - rest.top());
                assert!((below - f32::from(nova_kit::units::u(super::super::waiting::DECK_RISE))).abs() < 0.5, "the next ask starts below its place: {below}");
                let inset = f32::from(shown.left() - rest.left());
                assert!(inset > 1. && inset < f32::from(deck.size.width) * 0.02, "and a little in from its side: {inset}");
                assert!(get(vcx, "home-deck-edge-2".into()).is_some(), "the stack's second edge is there as the swipe starts");
                at(go + 60);
                frame(vcx);
                let deck = get(vcx, "home-deck".into()).expect("the deck");
                let g = get(vcx, "home-deck-gone-0".into()).expect("still leaving at 60 ms");
                let off = (g.left() - deck.left()) / deck.size.width;
                assert!(off > 0.2 && off < 0.4, "at 60 ms it is under two fifths of the way off: {off}");
                at(go + 120);
                frame(vcx);
                let deck = get(vcx, "home-deck".into()).expect("the deck");
                let g = get(vcx, "home-deck-gone-0".into()).expect("still leaving at 120 ms");
                assert!(g.left() > deck.left() + deck.size.width * 0.5, "at 120 ms it is over half the way off: {g:?}");
                at(go + 280);
                frame(vcx);
                assert!(get(vcx, "home-deck-gone-0".into()).is_none(), "gone at 280 ms");
                assert!(!counted(&rec, &after), "the head still reads {before} while the next card comes up");
                at(go + 300);
                frame(vcx);
                let (deck, settled) = (get(vcx, "home-deck".into()).expect("the deck"), get(vcx, format!("home-deck-ask-{next}")).expect("the next ask"));
                let settled = gpui::Bounds::new(settled.origin - deck.origin, settled.size);
                assert!(f32::from(settled.top() - rest.top()).abs() < 0.5 && f32::from(settled.left() - rest.left()).abs() < 0.5, "the next ask settles at its rest at 300 ms: {settled:?} {rest:?}");
                assert!(get(vcx, "home-deck-edge-2".into()).is_none(), "and the stack has folded its second edge away");
                assert!(counted(&rec, &after), "and the head reads {after} once it has");
            }
            vcx.update(|w, _| w.remove_window());
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// BRAND 6, "8 inside a group" (spacing pass, Nov 23): Home's suggestion pills sit 8 apart and See all 8 under the
    /// Needs you card (both sat 6).
    #[gpui::test]
    fn things_of_one_group_sit_eight_apart(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let _ = super::super::scene(super::super::Preset::Overview);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"));
        let (p0, p1) = (b(cx, "home-suggestion-0".into()), b(cx, "home-suggestion-1".into()));
        assert_eq!(p0.top(), p1.top(), "control: the first two share a line");
        assert_eq!(f32::from(p1.left() - p0.right()), 8.0, "8 between the pills of one group");
        let (card, all) = (b(cx, "home-needs-card".into()), b(cx, "home-needs-all".into()));
        assert_eq!(f32::from(all.top() - card.bottom()), 8.0, "See all sits 8 under the Needs you card");
    }

    /// BRAND 6, "10 between an icon and its word" (spacing pass, Nov 23): Home's suggestion pills and each Docs card's
    /// name sat 6 from their icons.
    #[gpui::test]
    fn an_icon_sits_ten_from_its_word(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let gap = |cx: &mut gpui::VisualTestContext, glyph: String, word: String| {
            let mut at = |s: &String| cx.debug_bounds(Box::leak(s.clone().into_boxed_str())).unwrap_or_else(|| panic!("{s} is not drawn"));
            f32::from(at(&word).left() - at(&glyph).right())
        };
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        for i in 0..super::SUGGESTIONS.len() {
            assert_eq!(gap(vcx, format!("home-suggestion-icon-{i}"), format!("home-suggestion-text-{i}")), 10.0, "Home pill {i}");
        }
        vcx.update(|w, _| w.remove_window());
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            let _ = super::super::scene(super::super::Preset::Docs);
            crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac)
        });
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("doc-kind-0").is_some(), "control: the Docs library is drawn");
        assert_eq!(gap(vcx, "doc-kind-0".into(), "doc-name-0".into()), 10.0, "a Docs card's name");
    }

    /// 1048: what is typed in Home's composer and sent starts a new thread, the way the new-thread view sends.
    #[gpui::test]
    fn sending_from_homes_composer_starts_a_new_thread(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            // A send from Home starts an agent thread, so its agent runs: the repo's fake CLIs answer.
            nova_data::install(nova_data::testing::boot_fakes("home-start-send"), cx);
            crate::chat::real::add_test_provider(cx);
            // A first send only goes ahead once a program checks in on the machine (312).
            crate::pages::settings::clis::set(
                cx,
                vec![crate::pages::settings::clis::Cli {
                    kind: "codex".into(),
                    name: "Codex".into(),
                    path: Some(std::path::PathBuf::from("/x/codex")),
                    version: None,
                    sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                    account: None,
                    env: vec![],
                    cwd: None,
                    install: None,
                }],
            );
        });
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac)
        });
        vcx.run_until_parked();
        assert!(
            vcx.debug_bounds("home-composer").is_some(),
            "Home draws the composer"
        );
        let view = vcx.update(|_, cx| crate::chat::thread("new", cx));
        let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
        vcx.update(|_, cx| {
            composer.update(cx, |c, cx| {
                c.set_text("Draft a plan for the next release", cx);
                c.send(cx);
            })
        });
        // The store write lands on a real background thread: wait for the sent text itself
        // (bounded), not for one parked pass, which under load reads before the write lands.
        let mut texts: Vec<String>;
        for _ in 0..600 {
            vcx.run_until_parked();
            if let Some(id) = vcx.update(|_, cx| view.read(cx).real_thread()) {
                texts = api
                    .thread_messages(id, None, None)
                    .unwrap()
                    .into_iter()
                    .filter(|m| m.kind == "text" && m.role == "user")
                    .map(|m| m.body)
                    .collect();
                if !texts.is_empty() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Let any duplicate write land too, so "exactly one" is not read early.
        vcx.run_until_parked();
        let id = vcx
            .update(|_, cx| view.read(cx).real_thread())
            .expect("the send made a thread");
        texts = api
            .thread_messages(id, None, None)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "text" && m.role == "user")
            .map(|m| m.body)
            .collect();
        assert!(
            texts.len() == 1 && texts[0].contains("Draft a plan for the next release"),
            "the one message sent: {texts:?}"
        );
    }
}
