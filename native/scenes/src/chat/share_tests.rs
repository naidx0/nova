//! Share a thread (docs/share-thread-plan.md, S1): "Add people" on a coding thread hosts it as `n<id>` with its folder
//! and its own agent, invites a friend, and the friend is admitted when they accept.
//! Until the notice is accepted nothing is hosted, and a run inside a chat is never shared on its own.
#![cfg(test)]
use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext};
use nova_data::seq_shell::peers::commands::now_ms;
use nova_data::seq_shell::peers::machine::NetFactory;
use nova_data::seq_shell::peers::net::{MemNetwork, Net};
use nova_data::seq_shell::peers::store::PeerDb;
use nova_data::seq_shell::peers::testing::MemVault;
use nova_data::seq_shell::peers::Machine;

use super::share;
use crate::Nova;

/// The app's computer with its peer node accepted, and Bo's computer on the same in-memory network (never a real key,
/// socket or account).
struct Two {
    api: Arc<nova_data::Api>,
    app: nova_data::Peers,
    bo: Machine,
}

fn boot(tag: &str, cx: &mut TestAppContext, accepted: bool) -> (Arc<nova_data::Api>, Option<nova_data::Peers>, Machine) {
    cx.executor().allow_parking();
    let net = MemNetwork::new();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        let peers = nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default());
        nova_data::install(nova_data::testing::boot_temp_with(tag, peers), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let app = accepted.then(|| cx.update(|cx| nova_data::accept_peers(cx).unwrap()));
    let mut bo = {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Bo", f, now_ms()).unwrap()
    };
    bo.acknowledge(now_ms()).unwrap();
    (api, app, bo)
}

impl Two {
    /// Pumps both computers until `done`, as the app's pump would.
    fn wait(&mut self, what: &str, done: &mut dyn FnMut(&mut Machine, &nova_data::Peers) -> bool) {
        // What Bo heard and what the app's pump said, kept for the failure: a wait that never ends says why.
        let (mut heard, mut said) = (Vec::new(), None);
        for _ in 0..1200 {
            self.bo.pump(now_ms()).unwrap();
            if let Err(e) = self.app.with(|m| m.pump(now_ms())) {
                said = Some(e);
            }
            heard.extend(self.bo.take_events().into_iter().map(|(k, _)| k));
            if done(&mut self.bo, &self.app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        heard.dedup();
        // Each side's link as the network counts it: frames in and out, drops on arrival, refused dials, the last error.
        let (bo, app) = (self.bo.peers_status(), self.app.with(|m| Ok(m.peers_status())).unwrap_or_default());
        let link = |v: &serde_json::Value| format!("{} {} peers {}", v["stats"], v["last_error"], v["peers"]);
        panic!("never happened: {what} (Bo heard {heard:?}; the app's last pump error {said:?}; Bo {}; the app {})", link(&bo), link(&app));
    }
}

/// Bo and the app are friends: Bo writes a code, the app redeems it, Bo says yes.
fn friends(cx: &mut TestAppContext) -> Two {
    let (api, app, bo) = boot("share-thread", cx, true);
    let mut two = Two { api, app: app.unwrap(), bo };
    let t0 = now_ms() - nova_data::seq_shell::peers::machine::REDEEM_RETRY_MS;
    let code = two.bo.create_invite("friend", None, false, None, t0).unwrap()["code"].as_str().unwrap().to_string();
    let bo = &mut two.bo;
    two.app.with(|m| m.redeem_blocking(&code, true, t0, || bo.pump(t0).unwrap())).unwrap();
    let req = two.bo.pending_joins()[0]["request"].as_str().unwrap().to_string();
    two.bo.approve_join(&req, true, t0).unwrap();
    two.wait("friends on both sides", &mut |bo, app| {
        bo.list_friends()["friends"].as_array().is_some_and(|f| !f.is_empty())
            && app.with(|m| Ok(m.list_friends())).unwrap()["friends"].as_array().is_some_and(|f| !f.is_empty())
    });
    two
}

fn frame(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

/// A coding thread in a folder of its own: the thread, its folder, and the guard that removes the folder.
fn coding_thread(api: &nova_data::Api) -> (i64, String, nova_data::testing::TestDir) {
    let dir = nova_data::testing::TestDir::new("share-thread-folder");
    let folder = dir.path().to_string_lossy().into_owned();
    let t = api.store.lock().unwrap().create_thread_as("Launch", "claude", None, "chat", Some(&folder)).unwrap();
    (t, folder, dir)
}

/// The sheet lists the friend; a click on their row hosts the thread and invites them; they accept and are in, kept at
/// Ask in the signed roster.
#[gpui::test]
fn a_coding_thread_is_shared_with_a_friend_who_is_in_when_they_accept(cx: &mut TestAppContext) {
    let mut two = friends(cx);
    let (thread, _folder, _dir) = coding_thread(&two.api);
    let chat = share::chat_id(thread);
    assert_eq!(chat, format!("n{thread}"));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    frame(vcx);
    assert!(!nova_data::peers::chats(&two.api_dir(), &two.app).iter().any(|c| c.chat_id == chat), "nothing is hosted until the first invitation");
    let state = vcx.update(|window, cx| share::open(thread, window, cx));
    frame(vcx);
    assert!(state.read_with(vcx, |s, _| s.error.is_none()));
    assert!(vcx.debug_bounds("share-notice").is_none(), "the notice was accepted already");
    assert!(vcx.debug_bounds("share-asks").is_some(), "the line on how their prompts run shows");
    let row = vcx.debug_bounds("share-person-0").expect("Bo is offered").center();
    vcx.simulate_click(row, gpui::Modifiers::none());
    frame(vcx);
    // Hosted here as the thread's chat, under its title, with the folder and the thread's own agent.
    let chats = nova_data::peers::chats(&two.api_dir(), &two.app);
    let hosted = chats.iter().find(|c| c.chat_id == chat).expect("the thread is a chat hosted here");
    assert_eq!(hosted.title, "Launch");
    let status = nova_data::peers::status(&two.app, &chat).expect("status");
    assert_eq!(status.role, "host");
    assert!(!status.needs_folder, "the thread's folder is the chat's folder");
    let members = nova_data::peers::member_rows(&two.app, &chat);
    assert!(members.iter().any(|m| m.name == "Claude Code"), "the thread's own agent is the chat's agent: {members:?}");
    let bo_key = two.bo.key().to_hex();
    let invited = nova_data::peers::invited(&two.app, &chat);
    assert!(invited.iter().any(|i| i.key == bo_key), "Bo is invited: {invited:?}");
    // The sheet no longer offers someone who is invited.
    assert!(vcx.debug_bounds("share-person-0").is_none(), "Bo is not offered twice");
    // Bo accepts, and is in.
    two.wait("the invitation reaches Bo", &mut |bo, _| bo.invitations_view().as_array().is_some_and(|a| !a.is_empty()));
    two.bo.accept_invite(&chat, true, None, now_ms()).unwrap();
    two.wait("Bo is in", &mut |_, app| nova_data::peers::member_rows(app, &chat).iter().any(|m| m.key == bo_key));
    let bo = nova_data::peers::member_rows(&two.app, &chat).into_iter().find(|m| m.key == bo_key).unwrap();
    assert_eq!((bo.mode.as_str(), bo.mode_set), ("ask", true), "the strictest mode is in the signed roster");
    // The thread itself is as it was.
    assert_eq!(two.api.store.lock().unwrap().thread(thread).unwrap().unwrap().title, "Launch");
}

impl Two {
    fn api_dir(&self) -> std::path::PathBuf {
        self.api.live.get().expect("the app is live").data.clone()
    }
}

/// Without a yes to the notice nothing is hosted, and the sheet says why; the yes starts the node and offers the people.
#[gpui::test]
fn the_notice_comes_first_and_nothing_is_hosted_without_it(cx: &mut TestAppContext) {
    let (api, _, _bo) = boot("share-thread-notice", cx, false);
    let (thread, _, _dir) = coding_thread(&api);
    assert!(cx.update(|cx| share::host(thread, cx)).is_err(), "no node, nothing hosted");
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    frame(vcx);
    let state = vcx.update(|window, cx| share::open(thread, window, cx));
    frame(vcx);
    let notice = vcx.debug_bounds("share-notice").expect("the notice shows");
    assert!(vcx.debug_bounds("share-asks").is_none() && vcx.debug_bounds("share-person-0").is_none(), "nothing else until the yes");
    let accept_bounds = vcx.debug_bounds("share-accept").expect("Accept");
    assert!((f32::from(accept_bounds.size.height) - nova_kit::controls::card::PILL_H).abs() <= 0.5, "Accept is PILL_H tall: {accept_bounds:?}");
    assert!((f32::from(accept_bounds.size.width) - f32::from(notice.size.width)).abs() <= 2.0, "Accept fills the sheet foot: accept={accept_bounds:?} notice={notice:?}");
    let accept = accept_bounds.center();
    vcx.simulate_mouse_move(accept, None, gpui::Modifiers::none());
    frame(vcx);
    vcx.simulate_click(accept, gpui::Modifiers::none());
    frame(vcx);
    assert!(vcx.debug_bounds("share-notice").is_none(), "accepted: error={:?} node={}", state.read_with(vcx, |s, _| s.error.clone()), vcx.update(|_, cx| nova_data::peers(cx).is_some()));
    assert!(vcx.debug_bounds("share-asks").is_some(), "the line on how their prompts run follows");
    assert!(vcx.update(|_, cx| nova_data::peers(cx).is_some()));
}

/// A run inside a chat (kind `member`) is never shared on its own, and sharing twice changes nothing.
#[gpui::test]
fn a_member_run_is_refused_and_sharing_twice_is_the_same_chat(cx: &mut TestAppContext) {
    let (api, _app, _bo) = boot("share-thread-twice", cx, true);
    let (thread, _, _dir) = coding_thread(&api);
    let run = api.store.lock().unwrap().create_thread_as("Launch (peer chat)", "claude", None, "member", None).unwrap();
    assert!(cx.update(|cx| share::host(run, cx)).is_err(), "a member run is shared through its chat");
    let a = cx.update(|cx| share::host(thread, cx)).unwrap();
    let b = cx.update(|cx| share::host(thread, cx)).unwrap();
    assert_eq!(a, b);
    let agents = api.store.lock().unwrap().chat_members(&a).unwrap().into_iter().filter(|m| m.agent.is_some()).count();
    assert_eq!(agents, 1, "the thread's agent is added once");
}

/// The thread's member list carries Add people on a thread on this computer, and the row opens the sheet.
#[gpui::test]
fn the_member_list_offers_add_people_and_it_opens_the_sheet(cx: &mut TestAppContext) {
    let (api, _app, _bo) = boot("share-thread-menu", cx, true);
    let (thread, _, _dir) = coding_thread(&api);
    let key = crate::real::thread_key(thread);
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(nova_shell::Route::Channel(key.clone().into()), nova_shell::Chrome::Mac));
    frame(vcx);
    let press = |vcx: &mut VisualTestContext, sel: &'static str| {
        let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn")).center();
        vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        frame(vcx);
        vcx.simulate_click(at, gpui::Modifiers::none());
        frame(vcx);
    };
    press(vcx, "hdr-members");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open("hdr-members-menu", cx)), "the member list opens");
    let (pilot, people) = (vcx.debug_bounds("hdr-members-menu-member-add"), vcx.debug_bounds("hdr-members-menu-member-add-people"));
    assert!(pilot.is_some(), "Add a Pilot or agent stays");
    let (pilot, people) = (pilot.unwrap(), people.expect("Add people is offered on a thread on this computer"));
    assert!(people.top() >= pilot.bottom(), "Add people follows it: {people:?} {pilot:?}");
    press(vcx, "hdr-members-menu-member-add-people");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(share::SHEET, cx)), "the sheet opened");
}

/// S4: Bo is in a shared coding thread (invited, accepted). The thread's member list shows him once; his row opens what
/// the owner can change.
fn shared_with_bo(cx: &mut TestAppContext) -> (Two, i64, String, String, nova_data::testing::TestDir) {
    let mut two = friends(cx);
    let (thread, _folder, dir) = coding_thread(&two.api);
    let bo_key = two.bo.key().to_hex();
    let chat = cx.update(|cx| share::invite(thread, &bo_key, cx)).unwrap();
    two.wait("the invitation reaches Bo", &mut |bo, _| bo.invitations_view().as_array().is_some_and(|a| !a.is_empty()));
    two.bo.accept_invite(&chat, true, None, now_ms()).unwrap();
    two.wait("Bo is in", &mut |_, app| nova_data::peers::member_rows(app, &chat).iter().any(|m| m.key == bo_key));
    (two, thread, chat, bo_key, dir)
}

/// Contract change: a friend's run asks the owner on every tool call whatever mode is stored (`Seat::Peer` in
/// crates/core/src/approval.rs), so the person menu offers no Ask, Auto or Skip; what it changes is real.
#[gpui::test]
fn the_threads_member_list_offers_no_mode_for_a_person(cx: &mut TestAppContext) {
    let (_two, thread, _chat, bo_key, _dir) = shared_with_bo(cx);
    let people = cx.update(|cx| share::shared_people(thread, cx));
    assert_eq!(people.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), vec![bo_key.as_str()], "only Bo, not this person");
    assert!(cx.update(|cx| share::owns(thread, cx)));
    let key = crate::real::thread_key(thread);
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(nova_shell::Route::Channel(key.clone().into()), nova_shell::Chrome::Mac));
    frame(vcx);
    let press = |vcx: &mut VisualTestContext, sel: &str| {
        let at = vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn")).center();
        vcx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        frame(vcx);
        vcx.simulate_click(at, gpui::Modifiers::none());
        frame(vcx);
    };
    press(vcx, "hdr-members");
    assert!(vcx.debug_bounds("hdr-members-menu-share-person-0").is_some(), "Bo has his own row");
    assert!(vcx.debug_bounds("hdr-members-menu-share-person-1").is_none(), "and only one");
    press(vcx, "hdr-members-menu-share-person-0");
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(share::PERSON_MENU, cx)), "his menu opens");
    for id in ["person-history", "person-admin", "person-owner", "person-remove"] {
        assert!(vcx.debug_bounds(Box::leak(format!("{}-{id}", share::PERSON_MENU).into_boxed_str())).is_some(), "{id} is offered");
    }
    for id in ["person-mode-ask", "person-mode-auto", "person-mode-skip"] {
        assert!(vcx.debug_bounds(Box::leak(format!("{}-{id}", share::PERSON_MENU).into_boxed_str())).is_none(), "{id} is not offered");
    }
}

/// A friend's run asks the owner on every tool call (`Seat::Peer` in crates/core/src/approval.rs): the sheet offers no
/// Ask, Auto or Skip and says what happens in one line.
#[gpui::test]
fn the_sheet_offers_no_mode_and_says_every_call_asks(cx: &mut TestAppContext) {
    let (_api, _, _bo) = boot("share-asks", cx, true);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    frame(vcx);
    vcx.update(|window, cx| share::open_staged(0, true, nova_data::peers::People::default(), window, cx));
    frame(vcx);
    assert!(vcx.debug_bounds("share-mode").is_none(), "no Ask, Auto or Skip choice");
    assert!(vcx.debug_bounds("share-asks").is_some(), "one line says every call asks");
    assert!(share::ASKS.starts_with("Every tool call") && share::ASKS.contains("asks you"), "{}", share::ASKS);
    assert!(!share::ASKS.contains("Auto") && !share::ASKS.contains("Skip"), "{}", share::ASKS);
}

/// S4: earlier messages, admin, owner and remove each change the roster; an admin who is not the owner gets only
/// Remove, and nobody gets a menu for the owner beyond what the roster allows.
#[gpui::test]
fn history_admin_transfer_and_remove_change_the_roster(cx: &mut TestAppContext) {
    let (mut two, thread, chat, bo_key, _dir) = shared_with_bo(cx);
    let bo = |two: &Two| nova_data::peers::member_rows(&two.app, &chat).into_iter().find(|m| m.key == bo_key);
    let ids = |entries: Vec<nova_kit::overlays::MenuEntry>| {
        entries.into_iter().filter_map(|e| if let nova_kit::overlays::MenuEntry::Item(i) = e { Some(i.id.to_string()) } else { None }).collect::<Vec<_>>()
    };
    let m = bo(&two).unwrap();
    assert!(m.history, "history is on by default (decision 6)");
    assert_eq!(ids(share::person_entries(thread, &m, false, true)), vec!["person-remove"], "an admin only removes");
    assert!(share::person_entries(thread, &m, false, false).is_empty(), "a member changes nothing");
    nova_data::peers::set_history(&two.app, &chat, &m.id, false).unwrap();
    assert!(!bo(&two).unwrap().history);
    assert_eq!(bo(&two).unwrap().mode, "ask", "history leaves the mode alone");
    nova_data::peers::set_admin(&two.app, &chat, &m.id, true).unwrap();
    assert_eq!(bo(&two).unwrap().role, "admin");
    nova_data::peers::set_admin(&two.app, &chat, &m.id, false).unwrap();
    assert_eq!(bo(&two).unwrap().role, "member");
    nova_data::peers::remove_member(&two.app, &chat, &m.id).unwrap();
    two.wait("Bo is out", &mut |_, app| !nova_data::peers::member_rows(app, &chat).iter().any(|x| x.key == bo_key));
    assert!(cx.update(|cx| share::shared_people(thread, cx)).is_empty());
}

#[gpui::test]
fn the_owner_hands_a_shared_thread_to_a_member(cx: &mut TestAppContext) {
    let (two, thread, chat, bo_key, _dir) = shared_with_bo(cx);
    let m = nova_data::peers::member_rows(&two.app, &chat).into_iter().find(|m| m.key == bo_key).unwrap();
    nova_data::peers::transfer(&two.app, &chat, &m.id).unwrap();
    let rows = nova_data::peers::member_rows(&two.app, &chat);
    assert_eq!(rows.iter().find(|x| x.key == bo_key).unwrap().role, "owner");
    assert!(!cx.update(|cx| share::owns(thread, cx)), "this person no longer owns it");
}

/// The share sheet omits its grey subtitle when the thread has no title, rather than drawing a filler "This thread"
/// line, and keeps the subtitle when the thread has a real title.
#[gpui::test]
fn the_share_sheet_omits_its_subtitle_when_the_thread_has_no_title(cx: &mut TestAppContext) {
    let (api, _, _bo) = boot("share-thread-subtitle", cx, false);
    let (titled, _, _dir) = coding_thread(&api);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    frame(vcx);
    vcx.update(|window, cx| share::open_staged(0, false, nova_data::peers::People::default(), window, cx));
    frame(vcx);
    assert!(vcx.debug_bounds("share-subtitle").is_none(), "no filler 'This thread' subtitle when untitled");
    vcx.update(|window, cx| share::open(titled, window, cx));
    frame(vcx);
    assert!(vcx.debug_bounds("share-subtitle").is_some(), "a real thread title stays as subtitle");
}

/// The sheet's line on how their prompts run is whole: at the full and the smallest window, at Default and Large text, it
/// stands inside the sheet and is as many lines tall as its words need there. Contract change: it was Auto's line, which
/// is gone with the mode choice; this line is the one the sheet says now.
#[gpui::test]
fn the_asks_line_is_whole_inside_the_sheet(cx: &mut TestAppContext) {
    use nova_kit::typeface::{line_px, text_width, Role, TextSize};
    let (_api, _, _bo) = boot("share-auto-line", cx, true);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
    frame(vcx);
    vcx.update(|window, cx| share::open_staged(0, true, nova_data::peers::People::default(), window, cx));
    let asks = share::ASKS;
    let mut bad = Vec::new();
    for (w, h) in [(nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H), (720., 480.)] {
        for size in [TextSize::Default, TextSize::Large] {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
            frame(vcx);
            let at = format!("{w}x{h} {size:?}");
            let (Some(line), Some(sheet)) = (vcx.debug_bounds("share-asks"), vcx.debug_bounds("share-dialog")) else {
                bad.push(format!("{at}: the line or the sheet is not drawn"));
                continue;
            };
            if line.left() < sheet.left() || line.right() > sheet.right() || line.top() < sheet.top() || line.bottom() > sheet.bottom() {
                bad.push(format!("{at}: the line {line:?} runs out of the sheet {sheet:?}"));
            }
            let z = nova_kit::units::zoom();
            let words = vcx.update(|w, _| text_width(asks, Role::CAPTION, w));
            let (room, tall) = (f32::from(line.size.width) / z, f32::from(line.size.height) / z);
            let lines = (words / room).ceil().max(1.);
            if tall < lines * line_px(Role::CAPTION) - 0.5 {
                bad.push(format!("{at}: {words} px of words in {room} px is {lines} lines, but the line is {tall} tall"));
            }
            if lines < 2. {
                bad.push(format!("{at}: control: the line fits on one line here, so wrapping is not tested"));
            }
        }
    }
    vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "{bad:#?}");
}
