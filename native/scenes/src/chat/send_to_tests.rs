//! Send to (pages-share-plan slice 4): a Page made in a coding thread goes to a Pilot's DM as a copy whose chip opens
//! it beside the DM; a message's words arrive quoted with where they came from; the menu lists the Pilots and never
//! the conversation it is opened from.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_shell::{Chrome, Route};

use super::send_to::{self, Payload, To};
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

fn pilot(api: &nova_data::Api, name: &str) -> String {
    api.teammate_save(
        Draft {
            name: name.into(),
            agent: "claude".into(),
            ..Draft::default()
        },
        None,
        None,
    )
    .unwrap()
    .id
}

#[gpui::test]
fn a_page_from_a_coding_thread_arrives_in_a_pilot_dm_and_opens_beside_it(cx: &mut TestAppContext) {
    let api = boot("send-to-page", cx);
    let mate = pilot(&api, "Scout");
    let page = nova_data::serde_json::json!({"title": "Launch report", "blocks": [
        {"kind": "stats", "data": {"items": [{"k": "Tasks", "v": "41"}]}}
    ]});
    let code = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        s.add_artifact(
            t,
            "launch-report",
            "Launch report",
            "",
            "page",
            "page",
            &page.to_string(),
        )
        .unwrap();
        t
    };
    // The menu lists the Pilot.
    let list = cx.update(|cx| send_to::targets(Some(code), cx));
    assert!(
        list.iter()
            .any(|t| t.to == To::Pilot(mate.clone()) && t.name.as_ref() == "Scout"),
        "the Pilot is listed"
    );
    let dm = cx
        .update(|cx| {
            send_to::send(
                &Payload::Artifact {
                    from: code,
                    key: "launch-report".into(),
                },
                &To::Pilot(mate.clone()),
                cx,
            )
        })
        .expect("sent");
    assert_eq!(
        api.teammate_dm(mate.clone(), None).unwrap()["thread_id"].as_i64(),
        Some(dm),
        "into the Pilot's DM"
    );
    // Opened from the DM itself, the DM is not listed.
    let list = cx.update(|cx| send_to::targets(Some(dm), cx));
    assert!(
        !list.iter().any(|t| t.to == To::Pilot(mate.clone())),
        "never the conversation it is opened from"
    );
    {
        let s = api.store.lock().unwrap();
        let copy = s.artifacts(dm).unwrap();
        assert_eq!(copy.len(), 1);
        assert_eq!(
            (
                copy[0].key.as_str(),
                copy[0].kind.as_str(),
                copy[0].content.clone()
            ),
            ("launch-report", "page", page.to_string())
        );
    }
    // The DM draws the copy's chip, and the chip opens the Page beside the DM.
    let start = Route::Dm(mate.clone().into());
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
    let items = view.read_with(vcx, |v, _| format!("{:?}", v.model.items));
    assert!(
        items.contains("artifact/launch-report"),
        "the copy's chip is in the DM"
    );
    assert!(
        items.contains("Sent \u{201c}Launch report\u{201d}"),
        "with the person's line"
    );
    vcx.update(|window, cx| {
        super::items::open_link(
            super::items::Link::Chip("artifact/launch-report"),
            &view.downgrade(),
            window,
            cx,
        )
    });
    for _ in 0..2 {
        frame(&nova, vcx);
    }
    assert_eq!(nova.read_with(vcx, |n, _| n.route.clone()), start);
    assert!(
        vcx.debug_bounds("page-panel").is_some(),
        "the Page opens beside the DM"
    );
    // Sent on from the pane: its Send opens the menu, and a row sends the copy to that Pilot.
    let ada = pilot(&api, "Ada");
    let send = vcx
        .debug_bounds("page-panel-send")
        .expect("the pane's Send")
        .center();
    vcx.simulate_click(send, gpui::Modifiers::none());
    frame(&nova, vcx);
    let row = vcx
        .debug_bounds("send-to-menu-send-to-0")
        .expect("the menu lists the other Pilot")
        .center();
    vcx.simulate_click(row, gpui::Modifiers::none());
    frame(&nova, vcx);
    let to = api.teammate_dm(ada, None).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        api.store.lock().unwrap().artifacts(to).unwrap().len(),
        1,
        "the copy reached the other Pilot"
    );
}

#[gpui::test]
fn a_messages_words_arrive_quoted_in_a_dm(cx: &mut TestAppContext) {
    let api = boot("send-to-text", cx);
    let mate = pilot(&api, "Iris");
    let code = api
        .store
        .lock()
        .unwrap()
        .create_thread("Launch", "claude", None)
        .unwrap();
    let dm = cx
        .update(|cx| {
            send_to::send(
                &Payload::Text {
                    from: Some(code),
                    text: "Ship the small thing.".into(),
                },
                &To::Pilot(mate.clone()),
                cx,
            )
        })
        .expect("sent");
    let said = api.store.lock().unwrap().messages(dm, 0, 100).unwrap();
    assert_eq!(
        said.last().map(|m| (m.role.as_str(), m.body.as_str())),
        Some(("user", "\u{201c}Ship the small thing.\u{201d}\nFrom Launch"))
    );
    // Nothing to send sends nothing.
    assert!(cx
        .update(|cx| send_to::send(
            &Payload::Text {
                from: None,
                text: "  ".into()
            },
            &To::Thread(dm),
            cx
        ))
        .is_none());
    assert!(cx
        .update(|cx| send_to::send(
            &Payload::Artifact {
                from: code,
                key: "missing".into()
            },
            &To::Thread(dm),
            cx
        ))
        .is_none());
}

/// A message's hover carries Send to with its whole text, not only the first line a reply quotes.
#[test]
fn send_to_carries_every_line_of_a_message() {
    use super::data::{Item, Quote, Span, Who};
    let m = Item::message(
        Who::me(),
        "9:00",
        vec![Span::Text("first line\nsecond line".into())],
    );
    assert_eq!(Quote::words(&m).as_deref(), Some("first line\nsecond line"));
    assert_eq!(
        Quote::of(&m).map(|q| q.text.to_string()).as_deref(),
        Some("first line")
    );
    assert!(Quote::words(&Item::System("joined".into())).is_none());
}

/// Panes-plan slice 4: the passage sheet sends the highlighted words, or all of them when nothing is highlighted.
#[test]
fn a_passage_is_the_highlighted_words_or_all_of_them() {
    let text = "Ship the small thing. Then rest.";
    assert_eq!(send_to::passage(text, 0..21), "Ship the small thing.");
    assert_eq!(send_to::passage(text, 5..5), text, "nothing highlighted: all of it");
    assert_eq!(send_to::passage(text, 21..22), text, "only a space: all of it");
    assert_eq!(send_to::passage(text, 0..999), text, "past the end: all of it");
}

/// The sheet end to end: a message's Send to opens its words highlighted; narrowing the highlight and picking a Pilot
/// sends only that part.
#[gpui::test]
fn a_highlighted_passage_is_sent_to_a_pilot(cx: &mut TestAppContext) {
    let api = boot("send-to-passage", cx);
    let mate = pilot(&api, "Scout");
    let code = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    frame(&nova, vcx);
    let area = vcx.update(|window, cx| send_to::open_passage("Ship the small thing. Then rest.".into(), Some(code), window, cx));
    frame(&nova, vcx);
    assert!(vcx.debug_bounds("send-passage-text").is_some(), "the words, to highlight");
    assert_eq!(area.read_with(vcx, |a, _| a.selection()), 0..32, "all of it highlighted at first");
    // Narrow the highlight to the first sentence, as a drag over it would.
    vcx.update(|_, cx| area.update(cx, |a, cx| a.select(0..21, cx)));
    frame(&nova, vcx);
    let row = vcx.debug_bounds("send-passage-0").expect("the Pilot's row").center();
    vcx.simulate_click(row, gpui::Modifiers::none());
    frame(&nova, vcx);
    let dm = api.teammate_dm(mate, None).unwrap()["thread_id"].as_i64().unwrap();
    let said = api.store.lock().unwrap().messages(dm, 0, 100).unwrap();
    assert_eq!(said.last().map(|m| m.body.as_str()), Some("\u{201c}Ship the small thing.\u{201d}\nFrom Launch"));
}

/// Panes-plan slice 5: what a chip sends. A published artifact and the artifact that wrote a file go as copies; a file
/// in the thread's folder that no artifact holds goes as the file; a chip that is no file sends nothing.
#[gpui::test]
fn a_chip_sends_its_artifact_or_its_file(cx: &mut TestAppContext) {
    let api = boot("send-to-chip", cx);
    let dir = std::env::temp_dir().join(format!("send-chip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let t = {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("Launch", "claude", None).unwrap();
        s.set_thread_project(t, Some(&dir.to_string_lossy())).unwrap();
        s.add_artifact(t, "src/plan.md", "", "src/plan.md", "markdown", "markdown", "# Plan").unwrap();
        t
    };
    let pay = |open: &str, cx: &mut TestAppContext| cx.update(|cx| send_to::chip_payload(t, open, cx));
    assert_eq!(pay("artifact/week", cx), Some(Payload::Artifact { from: t, key: "week".into() }));
    assert_eq!(pay("file/src/plan.md", cx), Some(Payload::Artifact { from: t, key: "src/plan.md".into() }), "the artifact that wrote it");
    assert_eq!(pay("file/notes.txt", cx), Some(Payload::File { from: t, path: dir.join("notes.txt") }), "a file in the folder");
    assert_eq!(pay("canvas", cx), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right-click on a chip in a DM opens Send to, and a row sends the copy to another Pilot.
#[gpui::test]
fn a_right_click_on_a_chip_sends_it(cx: &mut TestAppContext) {
    let api = boot("send-to-chip-click", cx);
    let scout = pilot(&api, "Scout");
    let dm = api.teammate_dm(scout.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    {
        let s = api.store.lock().unwrap();
        s.add_message(dm, "user", "text", "the plan please").unwrap();
        s.add_artifact(dm, "plan", "The plan", "", "markdown", "markdown", "# Plan").unwrap();
    }
    let ada = pilot(&api, "Ada");
    let (nova, vcx) = cx.add_window_view({
        let r = Route::Dm(scout.clone().into());
        move |_, _| Nova::new(r, Chrome::Mac)
    });
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let chip = (0..40)
        .find_map(|ix| vcx.debug_bounds(Box::leak(format!("made-{ix}-0").into_boxed_str())))
        .expect("the plan's chip");
    vcx.simulate_mouse_down(chip.center(), gpui::MouseButton::Right, gpui::Modifiers::none());
    vcx.simulate_mouse_up(chip.center(), gpui::MouseButton::Right, gpui::Modifiers::none());
    frame(&nova, vcx);
    let row = vcx.debug_bounds("send-to-menu-send-to-0").expect("Send to lists Ada").center();
    vcx.simulate_click(row, gpui::Modifiers::none());
    frame(&nova, vcx);
    let to = api.teammate_dm(ada, None).unwrap()["thread_id"].as_i64().unwrap();
    let got = api.store.lock().unwrap().artifacts(to).unwrap();
    assert_eq!(got.iter().map(|a| (a.key.as_str(), a.content.as_str())).collect::<Vec<_>>(), [("plan", "# Plan")]);
}

/// A chat with a friend on another computer is listed in Send to, and a passage sent there reaches
/// the friend's machine over the relay, quoted with where it came from.
#[gpui::test]
fn a_friend_on_another_computer_is_listed_and_receives_the_text(cx: &mut TestAppContext) {
    use nova_data::seq_shell::peers::commands::now_ms;
    use nova_data::seq_shell::peers::machine::NetFactory;
    use nova_data::seq_shell::peers::net::{MemNetwork, Net};
    use nova_data::seq_shell::peers::store::PeerDb;
    use nova_data::seq_shell::peers::testing::MemVault;
    use nova_data::seq_shell::peers::Machine;
    use nova_data::sequence_core::approval::Mode;
    use std::sync::Arc;
    cx.executor().allow_parking();
    let net = MemNetwork::new();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        let peers = nova_data::testing::mem_peers(&net, Arc::new(MemVault::default()), Arc::default());
        nova_data::install(nova_data::testing::boot_temp_with("send-to-friend", peers), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let pa = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
    // Bo's computer, on the same in-memory network (never a real key, socket or account).
    let mut bo = {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Bo", f, now_ms()).unwrap()
    };
    bo.acknowledge(now_ms()).unwrap();
    let wait = |what: &str, bo: &mut Machine, done: &mut dyn FnMut(&mut Machine) -> bool| {
        for _ in 0..1200 {
            bo.pump(now_ms()).unwrap();
            let _ = pa.with(|m| m.pump(now_ms()));
            let _ = bo.take_events();
            if done(bo) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("never happened: {what}");
    };
    // Friends: Bo writes a code, the app redeems it, Bo says yes (backdated by REDEEM_RETRY_MS to avoid a 30 s idle sleep).
    let t0 = now_ms() - nova_data::seq_shell::peers::machine::REDEEM_RETRY_MS;
    let code = bo.create_invite("friend", None, false, None, t0).unwrap()["code"].as_str().unwrap().to_string();
    pa.with(|m| m.redeem_blocking(&code, true, t0, || bo.pump(t0).unwrap())).unwrap();
    let req = bo.pending_joins()[0]["request"].as_str().unwrap().to_string();
    bo.approve_join(&req, true, t0).unwrap();
    wait("friends on both sides", &mut bo, &mut |bo| {
        bo.list_friends()["friends"].as_array().is_some_and(|f| !f.is_empty())
            && pa.with(|m| Ok(m.list_friends())).unwrap()["friends"].as_array().is_some_and(|f| !f.is_empty())
    });
    // Bo's chat with the app's person, joined from the app.
    bo.host_chat("dm-bo", "Bo", None, &[], Mode::Ask, None, now_ms()).unwrap();
    let me = pa.with(|m| Ok(m.key().to_hex())).unwrap();
    bo.invite_to_chat("dm-bo", &me, now_ms()).unwrap();
    wait("the invitation reaches the app", &mut bo, &mut |_| !nova_data::peers::invitations(&pa).is_empty());
    nova_data::peers::answer_invitation(&pa, "dm-bo", true).unwrap();
    wait("the app is in", &mut bo, &mut |bo| bo.members("dm-bo").is_ok_and(|ms| ms.iter().any(|p| p["id"] == "max")));

    let code_thread = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let list = cx.update(|cx| send_to::targets(Some(code_thread), cx));
    let bo_row = list.iter().find(|t| t.to == To::Peer("dm-bo".into())).expect("Bo's chat is listed");
    assert_eq!(bo_row.name.as_ref(), "Bo");
    let what = Payload::Text { from: Some(code_thread), text: "Ship the small thing.".into() };
    let landed = cx.update(|cx| send_to::deliver(&what, &To::Peer("dm-bo".into()), cx));
    assert_eq!(landed, Some(send_to::Landed::Peer("dm-bo".into())));
    let want = "\u{201c}Ship the small thing.\u{201d}\nFrom Launch";
    wait("the words reach Bo's computer", &mut bo, &mut |bo| {
        bo.messages("dm-bo", 20).is_ok_and(|ms| ms.iter().any(|m| m["text"].as_str() == Some(want)))
    });
    // Nothing to send sends nothing.
    let blank = Payload::Text { from: None, text: "  ".into() };
    assert!(cx.update(|cx| send_to::deliver(&blank, &To::Peer("dm-bo".into()), cx)).is_none());
    pa.shutdown();
}

/// Multiplayer slice 1: the quote button under a selection offers this chat box, then everyone Send to reaches. A
/// Pilot's row puts the selected words in its DM, quoted with the thread they came from.
#[gpui::test]
fn a_quoted_selection_goes_to_a_pilot_from_the_quote_menu(cx: &mut TestAppContext) {
    let api = boot("quote-to-pilot", cx);
    let mate = pilot(&api, "Iris");
    let code = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    frame(&nova, vcx);
    let view = vcx.update(|_, cx| super::thread(&crate::real::thread_key(code), cx));
    let take = super::view::quote_owner(view.downgrade());
    vcx.update(|window, cx| take("7:msg-0.0", "  Ship the small thing. ".into(), nova_kit::overlays::Rect::new(400., 300., 26., 26.), window, cx));
    frame(&nova, vcx);
    assert!(vcx.debug_bounds("quote-menu-here").is_some(), "this chat box first");
    let row = vcx.debug_bounds("quote-menu-send-to-0").expect("then the Pilot").center();
    vcx.simulate_click(row, gpui::Modifiers::none());
    frame(&nova, vcx);
    let dm = api.teammate_dm(mate, None).unwrap()["thread_id"].as_i64().unwrap();
    let said = api.store.lock().unwrap().messages(dm, 0, 100).unwrap();
    assert_eq!(said.last().map(|m| m.body.as_str()), Some("\u{201c}Ship the small thing.\u{201d}\nFrom Launch"));
    assert!(view.read_with(vcx, |v, _| v.replying.is_none()), "sending elsewhere leaves this chat box alone");
}

/// Multiplayer slice 1: a quote can go to another coding thread. It waits in that thread's chat box (its draft),
/// quoted with the thread it came from, after anything already typed there, and posts nothing in the thread. The
/// thread it comes from is not offered.
#[gpui::test]
fn a_quote_to_a_coding_thread_waits_in_its_chat_box(cx: &mut TestAppContext) {
    let api = boot("quote-to-box", cx);
    let dir = nova_data::testing::TestDir::new("quote-to-box-folder");
    let folder = dir.path().to_string_lossy().into_owned();
    let (from, to) = {
        let s = api.store.lock().unwrap();
        let from = s.create_thread_as("Launch", "claude", None, "chat", Some(&folder)).unwrap();
        let to = s.create_thread_as("Signup form", "claude", None, "chat", Some(&folder)).unwrap();
        for t in [from, to] {
            s.set_thread_topic(t, "code").unwrap();
        }
        (from, to)
    };
    let list = cx.update(|cx| send_to::targets(Some(from), cx));
    assert!(list.iter().any(|t| t.to == To::Box(to) && t.name.as_ref() == "Signup form"), "the other coding thread is offered");
    assert!(!list.iter().any(|t| t.to == To::Box(from)), "never the thread it comes from");
    let what = Payload::Text { from: Some(from), text: " One field first. ".into() };
    assert_eq!(cx.update(|cx| send_to::deliver(&what, &To::Box(to), cx)), Some(send_to::Landed::Thread(to)));
    let key = crate::real::thread_key(to);
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("\u{201c}One field first.\u{201d}\nFrom Launch\n"));
    api.draft_set(&key, "half a thought").unwrap();
    cx.update(|cx| send_to::deliver(&what, &To::Box(to), cx));
    assert_eq!(api.draft_get(&key).unwrap().as_deref(), Some("half a thought\n\n\u{201c}One field first.\u{201d}\nFrom Launch\n"), "after what was typed");
    assert!(api.store.lock().unwrap().messages(to, 0, 10).unwrap().is_empty(), "nothing is posted in the thread");
}
