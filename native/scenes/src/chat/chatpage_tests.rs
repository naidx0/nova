//! The open chat page of a people chat, a group chat and a shared chat: mentions, side threads, the header, search
//! and the composer's "+".
#![cfg(test)]
use gpui::{TestAppContext, VisualTestContext};
use nova_kit::controls::composer::Menu;

use super::peer::{self, PeerView};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// Focuses a people chat's box, as a click in it does.
fn focus_box(view: &gpui::Entity<PeerView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |v, window, cx| {
        let f = v.field.read(cx).area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx)
    });
    cx.run_until_parked();
}

/// "@" in a group chat opens the mention menu with
/// the chat's other people and its agents, never this machine's own person; a pick writes the name the send resolves.
#[gpui::test]
fn at_in_a_group_chat_lists_its_people_and_agents(cx: &mut TestAppContext) {
    init(cx);
    peer::stage(peer::group_fixture());
    let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
    cx.run_until_parked();
    focus_box(&view, cx);
    cx.simulate_input("@");
    cx.run_until_parked();
    let composer = view.read_with(cx, |v, _| v.field.clone());
    composer.read_with(cx, |c, _| {
        assert!(matches!(c.menu, Menu::Mention { .. }), "the @ list opens");
        let names: Vec<String> = c.mention_matches("").into_iter().map(|m| m.name.to_string()).collect();
        assert_eq!(names, ["Priya Shah", "Bo Lindqvist", "Claude Code"], "the others in the chat, people then agents, by the names the chat shows");
    });
    frame(cx);
    let menu = cx.debug_bounds("peer-chat-mention-menu").expect("the @ list draws");
    let window_h = cx.update(|w, _| f32::from(w.viewport_size().height));
    assert!(f32::from(menu.top()) >= 0. && f32::from(menu.bottom()) <= window_h && menu.size.height > gpui::px(40.), "on screen: {menu:?}");
    cx.simulate_input("Cla");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    composer.read_with(cx, |c, cx| assert_eq!(c.text(cx), "@Claude Code ", "Enter picks the agent"));
}

/// A person's DM lists the one other person too.
#[gpui::test]
fn at_in_a_dm_lists_the_other_person(cx: &mut TestAppContext) {
    init(cx);
    peer::stage(peer::dm_fixture());
    let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c1", cx));
    cx.run_until_parked();
    focus_box(&view, cx);
    cx.simulate_input("@");
    cx.run_until_parked();
    let composer = view.read_with(cx, |v, _| v.field.clone());
    composer.read_with(cx, |c, _| {
        let names: Vec<String> = c.mention_matches("").into_iter().map(|m| m.name.to_string()).collect();
        assert_eq!(names, ["Priya Shah"]);
    });
}

/// Draws one frame of `cx`'s window.
fn frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

/// A group chat's line, hovered, offers Reply in thread; it aims the
/// box at a side thread with that line's author, the bar says so, and Done leaves it. A person's DM offers none.
#[gpui::test]
fn a_group_line_starts_a_side_thread(cx: &mut TestAppContext) {
    use super::reactions::Reacts;
    init(cx);
    peer::stage(peer::group_fixture());
    let (view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
    cx.run_until_parked();
    frame(cx);
    // Line 1 is Bo's.
    let row = cx.debug_bounds("peer-msg-1").expect("Bo's line draws");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    frame(cx);
    frame(cx);
    let button = cx.debug_bounds("thread-reply-1").expect("the hovered line offers Reply in thread");
    assert!(cx.debug_bounds("reply-1").is_none(), "no inline reply that does nothing");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    frame(cx);
    view.read_with(cx, |v, _| assert_eq!(v.thread_with, ["bo"], "the side thread goes to the line's author"));
    assert!(cx.debug_bounds("peer-thread-bar").is_some(), "the bar over the box says whose thread it is");
    // This person's own line goes to the chat's other people.
    cx.update(|w, cx| view.update(cx, |v, cx| { v.exit_thread(cx); v.reply_in_thread(5, w, cx) }));
    view.read_with(cx, |v, _| assert_eq!(v.thread_with, ["priya", "bo"]));
    // A person's DM has no side threads.
    peer::stage(peer::dm_fixture());
    let (dm, cx2) = cx.add_window_view(|_, cx| PeerView::new("c1", cx));
    dm.read_with(cx2, |v, _| assert!(!v.threads(), "a DM is one conversation"));
}

/// A shared chat hosted
/// here draws neither the link line nor its members over its lines; the People button holds them. A chat whose host is
/// away still says so.
#[gpui::test]
fn a_group_chat_has_no_hosted_here_or_member_strip(cx: &mut TestAppContext) {
    init(cx);
    let mut s = peer::call_card_fixture();
    s.role = "host";
    peer::stage(s);
    let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("n7", cx));
    cx.run_until_parked();
    frame(cx);
    assert!(cx.debug_bounds("peer-msg-0").is_some(), "the lines draw");
    assert!(cx.debug_bounds("peer-link").is_none(), "no Hosted here");
    assert!(cx.debug_bounds("peer-member-0").is_none(), "no member strip");
    // Control: the host away is news, and the line says so.
    let mut s = peer::call_card_fixture();
    s.link = "connecting";
    peer::stage(s);
    let (_view, cx2) = cx.add_window_view(|_, cx| PeerView::new("n7", cx));
    cx2.run_until_parked();
    frame(cx2);
    assert!(cx2.debug_bounds("peer-link").is_some(), "Reconnecting shows");
}

/// The search
/// glyph opens a small popover hung under it, its right edge on the glyph's, never a bar across the chat; a hit's click
/// shuts it and brings that line into view.
#[gpui::test]
fn search_is_a_small_popover_and_a_hit_jumps_to_its_line(cx: &mut TestAppContext) {
    init(cx);
    let mut s = peer::call_card_fixture();
    for k in 0..60i64 {
        s.entries.push(nova_data::peers::Entry::Message { host_seq: 100 + k, from: "ana".into(), text: format!("note number {k}"), msg: "text".into(), at: 0 });
    }
    s.entries.push(nova_data::peers::Entry::Message { host_seq: 900, from: "bo".into(), text: "the last word".into(), msg: "text".into(), at: 0 });
    peer::stage(s);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:n7".into()), nova_shell::Chrome::Mac));
    cx.run_until_parked();
    frame(cx);
    let toggle = cx.debug_bounds("peer-search-toggle").expect("the search glyph");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    frame(cx);
    frame(cx);
    let pop = cx.debug_bounds("peer-search").expect("the popover opens");
    assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some(peer::SEARCH_PANEL), "it is an overlay");
    assert!((f32::from(pop.size.width) - peer::SEARCH_PANEL_W).abs() <= 1., "small: {pop:?}");
    assert!(pop.top() >= toggle.bottom() && (f32::from(pop.right()) - f32::from(toggle.right())).abs() <= 1., "hung under the glyph, right edges met: {pop:?} vs {toggle:?}");
    let window_h = cx.update(|w, _| f32::from(w.viewport_size().height));
    // Control: line 62 ("note number 59") starts below the window.
    let far = cx.debug_bounds("peer-msg-62").expect("the far line is laid out");
    assert!(f32::from(far.top()) > window_h, "the far line starts out of view: {far:?}");
    cx.simulate_input("number 59");
    frame(cx);
    let hit = cx.debug_bounds("peer-search-hit-0").expect("the first hit lists");
    let pop = cx.debug_bounds("peer-search").expect("the popover");
    assert!(pop.contains(&hit.center()), "the hit is inside the popover");
    assert!(cx.debug_bounds("peer-search-hit-1").is_none(), "one line says number 59");
    cx.simulate_click(hit.center(), gpui::Modifiers::none());
    for _ in 0..4 {
        frame(cx);
    }
    assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)), None, "the pick shuts the popover");
    let line = cx.debug_bounds("peer-msg-62").expect("the picked line draws");
    assert!(f32::from(line.top()) >= 0. && f32::from(line.bottom()) <= window_h, "the picked line is in view: {line:?}");
}

/// The words matching nothing say so in the popover.
#[gpui::test]
fn search_with_no_match_says_so(cx: &mut TestAppContext) {
    init(cx);
    peer::stage(peer::call_card_fixture());
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:n7".into()), nova_shell::Chrome::Mac));
    cx.run_until_parked();
    frame(cx);
    let toggle = cx.debug_bounds("peer-search-toggle").expect("the search glyph");
    cx.simulate_click(toggle.center(), gpui::Modifiers::none());
    frame(cx);
    cx.simulate_input("zebra");
    frame(cx);
    assert!(cx.debug_bounds("peer-search-none").is_some(), "No messages found");
}

struct Root(gpui::Entity<PeerView>);
impl gpui::Render for Root {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        gpui::div().size_full().relative().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
    }
}

/// The people chat's + opens a small menu over it, as the
/// coding thread's does: Photos and files, then Mention someone, which starts an @ in the box.
#[gpui::test]
fn the_plus_opens_a_small_menu(cx: &mut TestAppContext) {
    use gpui::AppContext as _;
    init(cx);
    peer::stage(peer::group_fixture());
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| PeerView::new("c2", cx))));
    cx.run_until_parked();
    frame(cx);
    let view = root.read_with(cx, |r, _| r.0.clone());
    let plus = cx.debug_bounds("peer-chat-add").expect("the +");
    cx.simulate_mouse_down(plus.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    frame(cx);
    frame(cx);
    assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some(peer::ADD_MENU), "a menu, not the file dialog");
    let files = cx.debug_bounds("peer-add-menu-attach").expect("Photos and files");
    let mention = cx.debug_bounds("peer-add-menu-mention").expect("Mention someone");
    assert!(files.top() < mention.top(), "files first");
    cx.simulate_click(mention.center(), gpui::Modifiers::none());
    frame(cx);
    let composer = view.read_with(cx, |v, _| v.field.clone());
    composer.read_with(cx, |c, cx| {
        assert_eq!(c.text(cx), "@");
        assert!(matches!(c.menu, Menu::Mention { .. }), "the @ list opens");
    });
}

/// "@" in the whole window, as the app opens a group chat: a click in the box, "@", and the list draws.
#[gpui::test]
fn at_lists_people_in_the_app_window(cx: &mut TestAppContext) {
    init(cx);
    peer::stage(peer::group_fixture());
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("peer:c2".into()), nova_shell::Chrome::Mac));
    cx.run_until_parked();
    frame(cx);
    let boxed = cx.debug_bounds("peer-chat-box").expect("the box");
    cx.simulate_click(boxed.center(), gpui::Modifiers::none());
    frame(cx);
    cx.simulate_input("@");
    frame(cx);
    frame(cx);
    assert!(cx.debug_bounds("peer-chat-mention-menu").is_some(), "the @ list draws in the app");
}

/// A chat names each agent once, the same way everywhere: a run's header and a held prompt's card both say "Codex" and "Claude Code", never the raw ids "codex" and "claude" the wire carries.
#[test]
fn every_place_a_chat_names_an_agent_uses_its_display_name() {
    use super::peer::{agent_name, call_card_fixture};
    let s = call_card_fixture();
    assert_eq!(agent_name(&s.members, "codex"), "Codex", "a run's header by its member id");
    assert_eq!(agent_name(&s.members, "claude"), "Claude Code");
    // An agent the roster does not hold yet (a run that streams before the roster lands) still reads by its provider.
    assert_eq!(agent_name(&[], "claude"), "Claude Code", "a run whose agent is not on the roster");
    assert_eq!(agent_name(&[], "some-bot"), "some-bot", "an unknown id stays as it is");
}

/// The reply pane reads top to bottom as the parent post, its replies, then the chat box. A fresh thread had the post
/// clipped in a short scroll over an empty reply area held open at a fixed height, so a dead box stood between the post
/// and the box. A post that fits is drawn whole, and the box follows what is above it with no empty band between.
#[gpui::test]
fn the_reply_pane_is_the_post_then_its_replies_then_the_box(cx: &mut TestAppContext) {
    use super::data::{self, ChatSource, Item, Who};
    use super::view::ThreadView;
    use nova_kit::icons::Mark;
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    let words: Vec<String> = (0..6).map(|n| format!("Point {n} of the summary, long enough to wrap once or twice in the side pane at its width.")).collect();
    let post = Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(&words.join("\n\n"))]);
    view.update(cx, |v, _| v.set_items(vec![post]));
    let frames = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    };
    frames(cx);
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    let panel = cx.debug_bounds("thread-panel").expect("the pane");
    let shown = cx.debug_bounds("thread-panel-parent").expect("the post's place");
    let post = cx.debug_bounds("thread-panel-parent-item").expect("the post");
    assert!(shown.size.height + gpui::px(1.) >= post.size.height, "a post that fits is drawn whole: {post:?} shown in {shown:?} of {panel:?}");
    let boxed = cx.debug_bounds("composer-reply:site-launch/0-box").expect("the reply box");
    assert!(boxed.bottom() <= panel.bottom() + gpui::px(1.), "the box is inside the pane");
    let gap = boxed.top() - shown.bottom();
    assert!(gap >= gpui::px(0.), "the box never covers the post: {shown:?} {boxed:?}");
    assert!(gap <= gpui::px(80.), "the box follows the post with no dead band: {gap:?} between {shown:?} and {boxed:?}");
}

/// A person's line that calls an agent carries no "Asked ..." tag: the highlighted mention already says who was asked.
#[test]
fn a_prompt_line_carries_no_asked_tag() {
    assert_eq!(peer::kind_tag("prompt"), "", "the mention says who was asked");
    assert_eq!(peer::kind_tag("thread"), "Side thread");
    assert_eq!(peer::kind_tag("approval"), "On an approval");
}

/// Who called an agent is one quiet word on the run's own header line, beside its name and model, never a line of
/// its own between the header and the work.
#[gpui::test]
fn called_by_sits_on_the_runs_header_line(cx: &mut TestAppContext) {
    init(cx);
    peer::stage(peer::call_card_fixture());
    let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let model = cx.debug_bounds("peer-run-model-0").expect("the run's model on its header");
    let called = cx.debug_bounds("peer-run-called-0").expect("who called it");
    assert!(called.center().y > model.top() && called.center().y < model.bottom(), "on the header's line: {called:?} beside {model:?}");
    assert!(called.left() > model.right(), "after the model: {called:?} {model:?}");
}

/// An agent's reply reads top-down: its header (name, state, who called it) and its folded work, then its answer. A
/// finished run's card was drawn at the foot of the chat, under the answer it led to.
#[gpui::test]
fn a_finished_runs_card_sits_above_its_answer(cx: &mut TestAppContext) {
    init(cx);
    let mut s = peer::call_card_fixture();
    s.runs[1].1.steps = vec!["Read docs/notes.md".into()];
    peer::stage(s);
    let (_view, cx) = cx.add_window_view(|_, cx| PeerView::new("c2", cx));
    cx.run_until_parked();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    // Entry 2 is claude's answer to Bo's prompt (seq 5); run 1 is that call.
    let card = cx.debug_bounds("peer-run-1").expect("the finished run's card");
    let answer = cx.debug_bounds("peer-msg-2").expect("its answer");
    assert!(card.bottom() <= answer.top() + gpui::px(1.), "the card leads its answer: {card:?} over {answer:?}");
    let live = cx.debug_bounds("peer-run-0").expect("the live run");
    assert!(live.top() >= answer.bottom(), "a run still going stays at the foot: {live:?}");
}

/// A mention chip names the member as the chat names them everywhere: "@Claude" (the member's own word) reads
/// "Claude Code", never the raw "claude".
#[test]
fn a_mention_chip_shows_the_display_name() {
    let s = peer::call_card_fixture();
    assert_eq!(peer::mention_shown(&s.members, "claude"), "Claude Code");
    assert_eq!(peer::mention_shown(&s.members, "Codex"), "Codex");
    assert_eq!(peer::mention_shown(&s.members, "Bo"), "Bo");
    assert_eq!(peer::mention_shown(&s.members, "someone"), "someone");
}

/// A reply thread with replies fills the pane under its post: its first reply is drawn whole under the post's rule
/// and the box sits at the pane's foot, never pulled up into a short band that clips the replies.
#[gpui::test]
fn a_reply_thread_with_replies_fills_the_pane(cx: &mut TestAppContext) {
    use super::data::{self, ChatSource, Item, Who};
    use super::view::ThreadView;
    use nova_kit::icons::Mark;
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
    view.update(cx, |v, _| v.set_items(vec![Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t("The plan is up.")])]));
    let frames = |cx: &mut VisualTestContext| {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    };
    frames(cx);
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    let child = view.read_with(cx, |v, _| v.reply_panel.as_ref().unwrap().view.clone());
    let replies: Vec<Item> = (0..3).map(|n| Item::message(Who::Pilot(Mark::Lead), "5:50 PM", vec![data::t(&format!("Reply {n}."))])).collect();
    child.update(cx, |v, _| v.set_items(replies));
    frames(cx);
    let panel = cx.debug_bounds("thread-panel").expect("the pane");
    let boxed = cx.debug_bounds("composer-reply:site-launch/0-box").expect("the reply box");
    assert!(panel.bottom() - boxed.bottom() < gpui::px(60.), "the box sits at the pane's foot: {boxed:?} in {panel:?}");
    let area = cx.debug_bounds("thread-panel-replies").expect("the replies");
    assert!(area.size.height > panel.size.height / 2., "the replies fill what the post leaves: {area:?} in {panel:?}");
}
