//! Walk Dec 1 (lane CHATS): channels, group chats and the thread list, from Max's walk of Nova 0.2.1 with a friend.
#![cfg(test)]
use gpui::TestAppContext;
use std::sync::Arc;

use super::add::NewKind;
use super::data;
use super::view::ThreadView;
use crate::pages::foundations::workspace;
use crate::real::{sidebar, thread_key};

fn boot(tag: &str, cx: &mut TestAppContext) -> Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp(tag), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn listed(api: &nova_data::Api) -> Vec<String> {
    sidebar(api).sections.iter().flat_map(|s| s.channels.iter().map(|c| c.key.to_string())).collect()
}

/// A, C (Max, b/01 and b/02: "channels are workspace specific... these channels I made during on the Shoko workspace",
/// and before a switch the sidebar showed no Channels at all): with nothing kept the sidebar opens the first other
/// workspace, and a channel made then is that workspace's, listed there and never under Personal; a switch keeps it so.
#[gpui::test]
fn a_channel_lists_only_in_the_workspace_it_was_made_in(cx: &mut TestAppContext) {
    let api = boot("walk1201-ws", cx);
    let shoko = api.workspaces_create("Shoko".into(), "me".into()).unwrap().id;
    let personal = api.workspaces_list(None).unwrap().into_iter().find(|w| w.personal).unwrap().id;
    assert_eq!(sidebar(&api).workspace.as_ref(), "Shoko", "nothing kept: the first other workspace opens");
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
    let id = view
        .update(cx, |v, cx| {
            v.set_new_kind(NewKind::Channel, cx);
            let api = ThreadView::api(cx).unwrap();
            v.create_thread(&api, "brain-storming", cx)
        })
        .expect("the channel is made");
    let key = thread_key(id);
    let channels = |api: &nova_data::Api| sidebar(api).sections.iter().find(|s| s.title.as_ref() == nova_shell::sidebar::CHANNELS).map(|s| s.channels.iter().map(|c| c.key.to_string()).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(channels(&api), vec![key.clone()], "made in Shoko: Shoko's Channels list it at once");
    workspace::keep_current(&api, &personal).unwrap();
    assert!(!listed(&api).contains(&key), "and Personal does not: {:?}", listed(&api));
    workspace::keep_current(&api, &shoko).unwrap();
    assert_eq!(channels(&api), vec![key.clone()], "back in Shoko");
    // The real app's first turn gives a chat the default folder ("Agent Work"), which no workspace links: still Shoko's.
    let folder = nova_data::testing::TestDir::new(format!("walk1201-ws-{}", std::process::id()));
    api.store.lock().unwrap().set_thread_project(id, Some(&folder.to_string_lossy())).unwrap();
    assert_eq!(channels(&api), vec![key.clone()], "a folder no workspace links keeps it in Shoko");
    workspace::keep_current(&api, &personal).unwrap();
    assert!(!listed(&api).contains(&key), "and out of Personal: {:?}", listed(&api));
}

/// Control for A: a channel made while Personal is current is Personal's, and Shoko does not list it.
#[gpui::test]
fn a_channel_made_in_personal_stays_in_personal(cx: &mut TestAppContext) {
    let api = boot("walk1201-ws-personal", cx);
    let shoko = api.workspaces_create("Shoko".into(), "me".into()).unwrap().id;
    let personal = api.workspaces_list(None).unwrap().into_iter().find(|w| w.personal).unwrap().id;
    workspace::keep_current(&api, &personal).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
    let id = view
        .update(cx, |v, cx| {
            v.set_new_kind(NewKind::Channel, cx);
            let api = ThreadView::api(cx).unwrap();
            v.create_thread(&api, "hello123", cx)
        })
        .expect("the channel is made");
    assert!(listed(&api).contains(&thread_key(id)));
    workspace::keep_current(&api, &shoko).unwrap();
    assert!(!listed(&api).contains(&thread_key(id)), "Shoko does not list Personal's channel");
}

/// F (Max, walk 3: "you click it, and it still comes back after... three seconds later"; the rows were peer chats,
/// whose key is no thread id, so Settle changed only the drawn row and the next rebuild brought it back): a peer
/// chat's settle is kept in the store, its rebuilt row reads settled, and Restore takes the mark away.
#[test]
fn a_peer_chats_settle_is_kept_across_rebuilds() {
    use crate::pages::foundations::sidebar_menu::settle_store;
    let api = nova_data::testing::boot_temp("walk1201-peer-settle").api;
    let chat = || nova_data::peers::Chat { chat_id: "c1".into(), title: "brain-storming".into(), role: "host".into(), link: "online".into() };
    settle_store(&api, "peer:c1", true).unwrap();
    assert!(crate::real::peer_row_in(&api, chat(), None, None).settled(), "the rebuilt row reads settled");
    settle_store(&api, "peer:c1", false).unwrap();
    assert!(!crate::real::peer_row_in(&api, chat(), None, None).settled(), "restored");
    let id = api.create_thread("Plain".into(), "claude".into(), None, None, None).unwrap();
    settle_store(&api, &thread_key(id), true).unwrap();
    assert!(api.thread_marks().unwrap().get(&id).is_some_and(|m| m.settled_at.is_some()), "control: a thread settles in the store");
}
