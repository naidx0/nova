//! A person's threads on two computers (S10): what one computer does to a thread reads the same on the other. Messages
//! travelled before; a thread's own state did not ("renames stay local"), a Pilot's DM landed as a plain thread named
//! after the Pilot, and a channel as a plain chat.
use crate::store::Store;
use serde_json::json;

fn pilot(id: &str, name: &str) -> crate::teammates::Teammate {
    serde_json::from_value(json!({"id": id, "name": name, "agent": "codex"})).unwrap()
}

/// These tests assert that thread state travels in the op log. A fresh store leaves that scan off
/// so linking a device does not copy every thread, so each store here turns it on.
fn thread_store() -> Store {
    let mut s = crate::store::Store::memory_db().unwrap();
    s.set_auto_thread_backfill(true);
    s
}

/// Everything `from` holds that `to` does not, applied on `to`, as the device sync does; how many were new.
fn sync(from: &Store, to: &Store) -> usize {
    let device = from.mem_device().unwrap();
    let after = to.mem_vector().unwrap().get(&device).copied().unwrap_or(0);
    to.mem_apply(&from.mem_ops_since(&device, after).unwrap())
        .unwrap()
}

/// The thread titled `title` on `s`.
fn titled(s: &Store, title: &str) -> i64 {
    s.conn
        .query_row("SELECT id FROM threads WHERE title=?1", [title], |r| {
            r.get(0)
        })
        .unwrap_or_else(|_| panic!("no thread titled {title:?}"))
}

/// Name, icon, colour, pinned, archived and settled time.
type State = (String, String, Option<String>, bool, bool, Option<i64>);

fn state(s: &Store, id: i64) -> State {
    s.conn
        .query_row(
            "SELECT title, topic, color, pinned, archived, settled_at FROM threads WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap()
}

fn bodies(s: &Store, thread: i64) -> Vec<String> {
    s.conn
        .prepare("SELECT body FROM messages WHERE thread_id=?1 ORDER BY id")
        .unwrap()
        .query_map([thread], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn thread_count(s: &Store) -> i64 {
    s.conn
        .query_row("SELECT count(*) FROM threads", [], |r| r.get(0))
        .unwrap()
}

/// The thread `s` opens as Pilot `id`'s DM (`teammate.<id>.dm`, as `seq_shell::dm` keeps it).
fn dm_of(s: &Store, id: &str) -> Option<i64> {
    s.kv(&format!("teammate.{id}.dm"))
        .unwrap()
        .and_then(|v| v.parse().ok())
}

/// A DM opened here, as `seq_shell::dm::open` makes one: the thread, then both keys.
fn open_dm(s: &Store, id: &str, name: &str) -> i64 {
    let t = s.create_thread(name, "codex", None).unwrap();
    s.set_kv(&format!("teammate.{id}.dm"), &t.to_string())
        .unwrap();
    s.set_kv(&crate::teammates::dm_thread_key(t), id).unwrap();
    t
}

/// Threads settled and renamed on a PC kept their old state on the same person's Mac. A thread's name, icon, colour, pin,
/// archive and settled mark now travel both ways, the newest change winning, and taking another computer's changes
/// logs nothing of the taker's own (no echo).
#[test]
fn a_threads_name_icon_colour_pin_and_settle_land_on_the_other_computer_and_back() {
    let a = thread_store();
    let b = thread_store();
    let dev_b = b.mem_device().unwrap();
    let t = a.create_thread("New chat", "claude", None).unwrap();
    a.add_message(t, "user", "text", "plan the launch").unwrap();
    sync(&a, &b);
    let tb = titled(&b, "New chat");

    a.rename_thread(t, "Launch plan").unwrap();
    a.set_thread_topic(t, "plan").unwrap();
    assert!(a.set_thread_color(t, Some("sky")).unwrap());
    a.set_thread_pinned(t, true).unwrap();
    a.set_thread_settled(t, true, 1_800_000_000_000).unwrap();
    sync(&a, &b);
    let want: State = (
        "Launch plan".into(),
        "plan".into(),
        Some("sky".into()),
        true,
        false,
        Some(1_800_000_000_000),
    );
    assert_eq!(
        state(&b, tb),
        want,
        "the PC's changes read the same on the Mac"
    );
    assert!(
        b.mem_ops_since(&dev_b, 0)
            .unwrap()
            .iter()
            .all(|o| o.kind != "thread"),
        "taking the PC's changes logs nothing on the Mac: nothing echoes back"
    );

    // The Mac unsettles, renames and archives it: the PC follows.
    b.set_thread_settled(tb, false, 0).unwrap();
    b.rename_thread(tb, "Launch plan v2").unwrap();
    b.set_archived(tb, true, crate::store::ArchiveSource::Menu)
        .unwrap();
    sync(&b, &a);
    let want: State = (
        "Launch plan v2".into(),
        "plan".into(),
        Some("sky".into()),
        true,
        true,
        None,
    );
    assert_eq!(
        state(&a, t),
        want,
        "the Mac's changes read the same on the PC"
    );
    assert_eq!(state(&b, tb), want);
    assert_eq!(sync(&b, &a), 0, "the same changes again are nothing new");
    assert_eq!(sync(&a, &b), 0, "and the PC sends nothing back");
}

/// A Pilot's DM on the PC was not that Pilot's DM on the Mac: a DM is the thread a local key names, so its messages
/// landed as a plain thread named after the Pilot. They now land in that Pilot's DM on the other computer (its own DM
/// there when it has one), so both computers read one conversation; a computer with none takes the other's as its own.
#[test]
fn a_pilots_dm_on_one_computer_is_that_pilots_dm_on_the_other() {
    let pc = thread_store();
    let mac = thread_store();
    for s in [&pc, &mac] {
        s.put_teammate(&pilot("shipper", "Donny")).unwrap();
    }
    let on_pc = open_dm(&pc, "shipper", "Donny");
    pc.add_message(on_pc, "user", "text", "hi Donny, from the PC")
        .unwrap();
    let on_mac = open_dm(&mac, "shipper", "Donny");
    mac.add_message(on_mac, "user", "text", "hi Donny, from the Mac")
        .unwrap();

    sync(&pc, &mac);
    sync(&mac, &pc);
    let both = ["hi Donny, from the PC", "hi Donny, from the Mac"];
    for (s, dm, name) in [(&pc, on_pc, "PC"), (&mac, on_mac, "Mac")] {
        let got = bodies(s, dm);
        assert!(
            both.iter().all(|w| got.contains(&w.to_string())),
            "the {name}'s Donny DM holds both: {got:?}"
        );
        assert_eq!(
            dm_of(s, "shipper"),
            Some(dm),
            "the {name}'s Donny opens the same DM"
        );
        assert_eq!(
            thread_count(s),
            1,
            "no plain thread named Donny beside it on the {name}"
        );
    }

    // A third computer with no DM yet: the DM it takes is Donny's there.
    let laptop = thread_store();
    laptop.put_teammate(&pilot("shipper", "Donny")).unwrap();
    sync(&pc, &laptop);
    sync(&mac, &laptop);
    let dm = dm_of(&laptop, "shipper").expect("Donny has a DM on the laptop");
    let got = bodies(&laptop, dm);
    assert!(both.iter().all(|w| got.contains(&w.to_string())), "{got:?}");
    assert_eq!(
        laptop.dm_teammate(dm).unwrap().as_deref(),
        Some("shipper"),
        "kept out of the chat list as a DM"
    );
}

/// A thread an older build sent only as messages is a plain thread on the other computer. Once its thread state says
/// it is a Pilot's DM, the plain copy folds into that Pilot's DM there and is gone.
#[test]
fn a_plain_copy_of_a_dm_folds_into_the_pilots_dm() {
    let pc = thread_store();
    let mac = thread_store();
    for s in [&pc, &mac] {
        s.put_teammate(&pilot("shipper", "Donny")).unwrap();
    }
    let x = pc.create_thread("Donny", "codex", None).unwrap();
    pc.add_message(x, "user", "text", "written before the DM was known")
        .unwrap();
    let on_mac = open_dm(&mac, "shipper", "Donny");
    mac.add_message(on_mac, "user", "text", "the Mac's own")
        .unwrap();
    sync(&pc, &mac);
    assert_eq!(
        thread_count(&mac),
        2,
        "the PC's thread came as a plain copy"
    );

    pc.set_kv("teammate.shipper.dm", &x.to_string()).unwrap();
    pc.set_kv(&crate::teammates::dm_thread_key(x), "shipper")
        .unwrap();
    pc.rename_thread(x, "Donny").unwrap();
    sync(&pc, &mac);
    assert_eq!(thread_count(&mac), 1, "the plain copy is gone");
    let got = bodies(&mac, on_mac);
    assert!(
        got.contains(&"written before the DM was known".to_string()),
        "{got:?}"
    );
    assert!(got.contains(&"the Mac's own".to_string()));
    // The fold is kept: a replay of the whole log does not bring the plain copy back.
    super::rebuild(&mac.conn).unwrap();
    assert_eq!(thread_count(&mac), 1);
    assert_eq!(bodies(&mac, on_mac).len(), 2);
}

/// A "hi" written in a channel on the PC: a channel is a `project` thread and the work it started sits under it.
/// Both arrive as what they are, not as plain chats side by side.
#[test]
fn a_channel_and_its_side_thread_arrive_as_a_channel_and_a_side_thread() {
    let pc = thread_store();
    let mac = thread_store();
    let ch = pc
        .create_thread_as("Studio site", "claude", None, "project", None)
        .unwrap();
    pc.add_message(ch, "user", "text", "hi").unwrap();
    let side = pc
        .create_thread("Make a simple viewer", "claude", Some(ch))
        .unwrap();
    pc.add_message(side, "user", "text", "make a page").unwrap();
    sync(&pc, &mac);
    let (ch_m, side_m) = (
        titled(&mac, "Studio site"),
        titled(&mac, "Make a simple viewer"),
    );
    let kind: String = mac
        .conn
        .query_row("SELECT kind FROM threads WHERE id=?1", [ch_m], |r| r.get(0))
        .unwrap();
    assert_eq!(kind, "project", "a channel on the Mac too");
    let parent: Option<i64> = mac
        .conn
        .query_row("SELECT parent_id FROM threads WHERE id=?1", [side_m], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(parent, Some(ch_m), "the side thread under its channel");
    assert_eq!(bodies(&mac, ch_m), ["hi"]);
}

/// The parent each thread has on `s`, and its workspace there, by title.
fn tree(s: &Store, titles: &[&str]) -> Vec<(String, Option<String>, String)> {
    titles
        .iter()
        .map(|t| {
            let id = titled(s, t);
            let parent: Option<String> = s
                .conn
                .query_row(
                    "SELECT up.title FROM threads t JOIN threads up ON up.id=t.parent_id WHERE t.id=?1",
                    [id],
                    |r| r.get(0),
                )
                .ok();
            (t.to_string(), parent, s.thread_workspace(id).unwrap().unwrap())
        })
        .collect()
}

/// A side or reply thread the Mac makes under the PC's chat is, on the PC, under that chat and in its workspace (Studio,
/// which links the chat's folder), as one made on the PC is, whatever order its rows come in: the parent's op folded
/// first, or after it (a side thread renamed once a reply was made under it, so its newest op is the newer). Through a
/// rebuild too, and on a third computer that takes the Mac's ops before the PC's: the same parents. Control: under a
/// chat in Personal it is in Personal, and a chat the Mac starts is in Personal.
#[test]
fn a_side_thread_from_another_computer_is_in_its_chats_workspace_in_any_order() {
    use crate::workspaces::LinkKind;
    let pc = thread_store();
    let mac = thread_store();
    let mac_dev = mac.mem_device().unwrap();
    let studio = pc.create_workspace("Studio", "me").unwrap().id;
    pc.workspace_link(&studio, "me", LinkKind::Project, "/site")
        .unwrap();
    let chat = pc
        .create_thread_as("Site", "claude", None, "chat", Some("/site"))
        .unwrap();
    pc.create_thread("Errands", "claude", None).unwrap();
    sync(&pc, &mac);
    let (chat_m, home_m) = (titled(&mac, "Site"), titled(&mac, "Errands"));
    let side = mac.create_thread("Side", "claude", Some(chat_m)).unwrap();
    mac.create_thread("Reply", "claude", Some(side)).unwrap();
    let late = mac.create_thread("Late", "claude", Some(chat_m)).unwrap();
    mac.create_thread("Free", "claude", Some(home_m)).unwrap();
    mac.create_thread("Mac chat", "claude", None).unwrap();
    mac.mem_ops_since(&mac_dev, 0).unwrap();
    mac.create_thread("Under late", "claude", Some(late))
        .unwrap();
    mac.mem_ops_since(&mac_dev, 0).unwrap();
    mac.rename_thread(late, "Late, renamed").unwrap();
    let third = thread_store();
    sync(&mac, &third);
    sync(&mac, &pc);
    sync(&pc, &third);

    let personal = pc.personal_workspace().unwrap();
    let under = |parent: &str, ws: &str| (Some(parent.to_string()), ws.to_string());
    let want = [
        under("Site", &studio),
        under("Side", &studio),
        under("Site", &studio),
        under("Late, renamed", &studio),
        under("Errands", &personal),
        (None, personal.clone()),
    ];
    let titles = [
        "Side",
        "Reply",
        "Late, renamed",
        "Under late",
        "Free",
        "Mac chat",
    ];
    let got = |s: &Store| {
        tree(s, &titles)
            .into_iter()
            .map(|(_, p, w)| (p, w))
            .collect::<Vec<_>>()
    };
    assert_eq!(got(&pc), want, "on the PC: {:?}", tree(&pc, &titles));
    super::rebuild(&pc.conn).unwrap();
    assert_eq!(got(&pc), want, "after a rebuild");
    assert_eq!(chat, titled(&pc, "Site"));

    let parents: Vec<_> = tree(&third, &titles)
        .into_iter()
        .map(|(_, p, _)| p)
        .collect();
    let want_parents: Vec<_> = want.iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(
        parents, want_parents,
        "the third computer: the same parents"
    );
    // There every chat is a copy in Personal; the same late heal placing into Studio is
    // `a_side_thread_put_in_a_workspace_by_hand_keeps_it_when_its_chat_comes`.
}

/// A side thread that came before its chat and was put in a workspace by hand keeps it when its chat comes and it is
/// placed under it. The chat is a side thread of a chat this computer keeps in Studio; control: a side thread left
/// where it came (Personal) follows its chat into Studio.
#[test]
fn a_side_thread_put_in_a_workspace_by_hand_keeps_it_when_its_chat_comes() {
    let pc = thread_store();
    let mac = thread_store();
    let third = thread_store();
    let home = pc.create_thread("Home", "claude", None).unwrap();
    sync(&pc, &mac);
    sync(&pc, &third);
    let studio = third.create_workspace("Studio", "me").unwrap().id;
    let keep = third.create_workspace("Keep", "me").unwrap().id;
    third
        .set_thread_workspace(titled(&third, "Home"), &studio)
        .unwrap();
    pc.create_thread("Site", "claude", Some(home)).unwrap();
    sync(&pc, &mac);
    let site_m = titled(&mac, "Site");
    mac.create_thread("Moved", "claude", Some(site_m)).unwrap();
    mac.create_thread("Left", "claude", Some(site_m)).unwrap();
    sync(&mac, &third);
    let parents = |s: &Store| {
        tree(s, &["Moved", "Left"])
            .into_iter()
            .map(|(_, p, _)| p)
            .collect::<Vec<_>>()
    };
    assert_eq!(parents(&third), [None, None], "their chat is not here yet");
    third
        .set_thread_workspace(titled(&third, "Moved"), &keep)
        .unwrap();
    sync(&pc, &third);
    assert_eq!(
        tree(&third, &["Site", "Moved", "Left"]),
        [
            ("Site".into(), Some("Home".into()), studio.clone()),
            ("Moved".into(), Some("Site".into()), keep),
            ("Left".into(), Some("Site".into()), studio),
        ]
    );
}

/// A chat deleted on this computer stays deleted when a side thread made under it on the other computer comes later:
/// the side thread arrives as a thread of its own, never under another thread. Three Macs: the chat was the newest row
/// (the side thread's row takes its number); a thread made before the delete is newer; one made after takes the
/// chat's number. Each Mac's own thread reaches the PC before the side thread is made, so the side thread's op is the
/// newest and folds on its own (a fold of the whole log brings a deleted chat back: no delete is logged).
#[test]
fn a_chat_deleted_here_is_not_brought_back_by_a_side_thread_made_under_it() {
    let pc = thread_store();
    let chat = pc.create_thread("Site", "claude", None).unwrap();
    pc.add_message(chat, "user", "text", "hi").unwrap();
    let macs: Vec<Store> = (0..3).map(|_| thread_store()).collect();
    let mut gone = vec![];
    for (k, mac) in macs.iter().enumerate() {
        sync(&pc, mac);
        if k == 1 {
            mac.create_thread("Mine", "claude", None).unwrap();
        }
        let site = titled(mac, "Site");
        assert!(mac.discard_thread(site).unwrap());
        gone.push(site);
        if k == 2 {
            assert_eq!(
                mac.create_thread("Mine", "claude", None).unwrap(),
                site,
                "mac 2: its number again"
            );
        }
        // The PC takes it, so the PC's clock is past it.
        sync(mac, &pc);
    }
    pc.create_thread("Side", "claude", Some(chat)).unwrap();
    for (k, mac) in macs.iter().enumerate() {
        sync(&pc, mac);
        let titles: Vec<String> = mac
            .conn
            .prepare("SELECT title FROM threads ORDER BY title")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let want: &[&str] = if k == 0 { &["Side"] } else { &["Mine", "Side"] };
        assert_eq!(titles, want, "mac {k}: the deleted chat is not made again");
        assert_eq!(tree(mac, &["Side"])[0].1, None, "mac {k}: under no thread");
    }
    assert_eq!(titled(&macs[0], "Side"), gone[0], "mac 0: its number again");
}

/// A rename by sync is no placement. On the Mac, chat Site is in Studio with its coding side thread Kept, and chat Plan
/// is in Studio with side thread Aside put in Personal by hand. The Mac deletes Site: Kept stays, detached, in Studio.
/// The PC then renames both side threads: Site does not come back, Kept stays in Studio with no parent, and Aside stays
/// in Personal under Plan. The same after a fold of the whole log.
#[test]
fn a_rename_by_sync_brings_back_no_deleted_chat_and_moves_no_thread() {
    let pc = thread_store();
    let mac = thread_store();
    let site = pc.create_thread("Site", "claude", None).unwrap();
    let plan = pc.create_thread("Plan", "claude", None).unwrap();
    sync(&pc, &mac);
    let studio = mac.create_workspace("Studio", "me").unwrap().id;
    let personal = mac.personal_workspace().unwrap();
    for t in ["Site", "Plan"] {
        mac.set_thread_workspace(titled(&mac, t), &studio).unwrap();
    }
    let kept = pc.create_thread("Kept", "claude", Some(site)).unwrap();
    let aside = pc.create_thread("Aside", "claude", Some(plan)).unwrap();
    sync(&pc, &mac);
    let (kept_m, aside_m) = (titled(&mac, "Kept"), titled(&mac, "Aside"));
    mac.set_thread_workspace(aside_m, &personal).unwrap();
    mac.conn
        .execute(
            "UPDATE threads SET worktree='/wt/kept' WHERE id=?1",
            [kept_m],
        )
        .unwrap();
    assert!(mac.discard_thread(titled(&mac, "Site")).unwrap());
    let count = thread_count(&mac);
    // The Mac's own change (Kept detached) reaches the PC first, so the renames are the newest ops.
    sync(&mac, &pc);
    pc.rename_thread(kept, "Kept, renamed").unwrap();
    pc.rename_thread(aside, "Aside, renamed").unwrap();
    sync(&pc, &mac);
    let want = [
        ("Kept, renamed".into(), None, studio),
        ("Aside, renamed".into(), Some("Plan".into()), personal),
    ];
    let titles = ["Kept, renamed", "Aside, renamed"];
    assert_eq!(thread_count(&mac), count, "Site does not come back");
    assert_eq!(tree(&mac, &titles), want);
    assert_eq!(
        [titled(&mac, titles[0]), titled(&mac, titles[1])],
        [kept_m, aside_m]
    );
    // A fold of the whole log makes every thread it holds again, Site's newest op included: still not Site.
    super::rebuild(&mac.conn).unwrap();
    assert_eq!(thread_count(&mac), count, "nor after a rebuild");
    assert_eq!(tree(&mac, &titles), want, "after a rebuild");
}

/// A store from before the delete record (schema 52) kept a deleted thread's portable id mapped to its row number. Its
/// upgrade keeps that thread as gone and drops the mapping, once; a mapping to a row that is still here stays. The
/// "once" is `review_ux_rust::opening_an_up_to_date_store_does_not_need_the_write_lock`: an up-to-date open writes
/// nothing.
#[test]
fn an_older_stores_mapping_of_a_deleted_thread_is_kept_as_gone_when_it_upgrades() {
    let dir = std::env::temp_dir().join(format!("seq-gone-upgrade-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let kept = s.create_thread("Kept", "claude", None).unwrap();
    s.conn
        .execute_batch(&format!(
            "DELETE FROM sync_uids WHERE kind='thread';
             INSERT INTO sync_uids(kind, local, uid) VALUES('thread', '{kept}', 'uid-kept'), ('thread', '{}', 'uid-deleted');
             DELETE FROM sync_thread_gone;
             PRAGMA user_version=52;",
            kept + 1
        ))
        .unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    let col = |sql: &str| -> Vec<String> {
        let mut q = s.conn.prepare(sql).unwrap();
        q.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(col("SELECT uid FROM sync_thread_gone"), ["uid-deleted"]);
    assert_eq!(
        col("SELECT uid FROM sync_uids WHERE kind='thread' ORDER BY uid"),
        ["uid-kept"],
        "the deleted thread's mapping goes; the kept one's stays"
    );
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plain copy of a DM folds into the Pilot's DM with the side threads made under it: there they are under the DM, and
/// one that shared the copy's workspace is in the DM's (Studio, which links the DM's folder on the Mac), not left where
/// the copy was. One put in another workspace by hand keeps it.
#[test]
fn a_side_thread_of_a_plain_copy_that_folds_into_a_dm_is_in_the_dms_workspace() {
    use crate::workspaces::LinkKind;
    let pc = thread_store();
    let mac = thread_store();
    for s in [&pc, &mac] {
        s.put_teammate(&pilot("shipper", "Donny")).unwrap();
    }
    let studio = mac.create_workspace("Studio", "me").unwrap().id;
    mac.workspace_link(&studio, "me", LinkKind::Project, "/ship")
        .unwrap();
    let dm = mac
        .create_thread_as("Donny", "codex", None, "chat", Some("/ship"))
        .unwrap();
    mac.set_kv("teammate.shipper.dm", &dm.to_string()).unwrap();
    mac.set_kv(&crate::teammates::dm_thread_key(dm), "shipper")
        .unwrap();
    let x = pc.create_thread("Donny", "codex", None).unwrap();
    pc.add_message(x, "user", "text", "before the DM was known")
        .unwrap();
    pc.create_thread("Check the deploy", "codex", Some(x))
        .unwrap();
    pc.create_thread("Kept aside", "codex", Some(x)).unwrap();
    sync(&pc, &mac);
    let aside = mac.create_workspace("Aside", "me").unwrap().id;
    mac.set_thread_workspace(titled(&mac, "Kept aside"), &aside)
        .unwrap();
    pc.set_kv("teammate.shipper.dm", &x.to_string()).unwrap();
    pc.set_kv(&crate::teammates::dm_thread_key(x), "shipper")
        .unwrap();
    pc.rename_thread(x, "Donny").unwrap();
    sync(&pc, &mac);
    assert_eq!(
        tree(&mac, &["Check the deploy", "Kept aside"]),
        [
            ("Check the deploy".into(), Some("Donny".into()), studio),
            ("Kept aside".into(), Some("Donny".into()), aside),
        ]
    );
    assert_eq!(thread_count(&mac), 3, "the copy is gone");
}

/// A thread that took a message from another computer moves up the list there, as it does where it was written.
#[test]
fn a_thread_that_took_a_message_from_the_other_computer_is_newer_there() {
    let pc = thread_store();
    let mac = thread_store();
    let t = pc.create_thread("Old talk", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "first").unwrap();
    sync(&pc, &mac);
    let tm = titled(&mac, "Old talk");
    mac.conn
        .execute("UPDATE threads SET updated_at=1 WHERE id=?1", [tm])
        .unwrap();
    pc.add_message(t, "user", "text", "second").unwrap();
    sync(&pc, &mac);
    let at: i64 = mac
        .conn
        .query_row("SELECT updated_at FROM threads WHERE id=?1", [tm], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(at > 1, "updated when the message came: {at}");
}

/// Old settled threads came back unsettled after a sync: a person's message from before the settle that was logged
/// after it (a backfill of old messages, a computer whose clock runs behind) folded in after the settle and the unsettle
/// trigger cleared it. Only a message written after the settle reopens a thread.
#[test]
fn a_message_from_before_the_settle_logged_after_it_leaves_the_thread_settled() {
    let pc = thread_store();
    let mac = thread_store();
    let old = pc.create_thread("Old work", "claude", None).unwrap();
    let reopened = pc.create_thread("Reopened", "claude", None).unwrap();
    pc.add_message(old, "user", "text", "start").unwrap();
    pc.add_message(reopened, "user", "text", "start").unwrap();
    sync(&pc, &mac);
    let (old_m, reopened_m) = (titled(&mac, "Old work"), titled(&mac, "Reopened"));

    // The PC settles one after the Mac's next message is written and the other before it.
    let later = crate::store::now() + 600_000;
    pc.set_thread_settled(old, true, later).unwrap();
    pc.set_thread_settled(reopened, true, 1_000).unwrap();
    sync(&pc, &mac);
    mac.add_message(old_m, "user", "text", "one more thing")
        .unwrap();
    mac.add_message(reopened_m, "user", "text", "and again")
        .unwrap();
    sync(&mac, &pc);
    sync(&pc, &mac);

    assert_eq!(state(&pc, old).5, Some(later), "the PC keeps its settle");
    assert_eq!(state(&mac, old_m).5, Some(later), "and so does the Mac");
    assert_eq!(
        state(&pc, reopened).5,
        None,
        "control: a message written after the settle reopens it"
    );
}

/// A rename or a settle made here wakes the device sync (`on_mem_ops`), which logs it on its next pass and offers it:
/// without the nudge it would wait for the next note or network event.
#[test]
fn a_thread_changed_here_wakes_the_device_sync_and_is_offered_on_its_next_pass() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let mut s = thread_store();
    let t = s.create_thread("New chat", "claude", None).unwrap();
    let device = s.mem_device().unwrap();
    let before = s.mem_vector().unwrap().get(&device).copied().unwrap_or(0);
    let heard = std::sync::Arc::new(AtomicUsize::new(0));
    let h = heard.clone();
    s.on_mem_ops(move || {
        h.fetch_add(1, SeqCst);
    })
    .unwrap();
    s.set_thread_settled(t, true, 1_800_000_000_000).unwrap();
    assert_eq!(heard.load(SeqCst), 1, "the settle woke the sync");
    let after = s.mem_vector().unwrap()[&device];
    assert_eq!(after, before + 1, "its next pass logged one thread op");
    let op = s.mem_ops_since(&device, before).unwrap();
    assert_eq!(
        op.iter().map(|o| o.kind.as_str()).collect::<Vec<_>>(),
        ["thread"]
    );
    assert!(op[0].body.contains("1800000000000"));
    s.create_workspace("Garden", "ann").unwrap();
    assert_eq!(
        s.mem_vector().unwrap()[&device],
        after,
        "nothing else changed: nothing more"
    );
}

/// A thread copied to the other computer said nothing of where it lives: the Mac took the PC's coding thread as a chat
/// of its own with no folder, and a send there started a fresh turn in the default folder. The copy now names the
/// computer that owns it and its project (the git remote, never the path); the owner's own thread names none, a change
/// made to the copy keeps the owner on both, and a Pilot's DM is every computer's own.
#[test]
fn a_thread_from_the_other_computer_names_the_computer_that_owns_it_and_its_project() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join(".git")).unwrap();
    std::fs::write(
        repo.path().join(".git").join("config"),
        "[remote \"origin\"]\n\turl = https://github.com/acme/widget.git\n",
    )
    .unwrap();
    let pc = thread_store();
    let mac = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.set_thread_project(t, Some(&repo.path().to_string_lossy()))
        .unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Fix the build");
    let owner = mac
        .thread_owner(copy)
        .unwrap()
        .expect("the copy names its owner");
    assert_eq!(owner.device, pc_dev, "the PC owns it");
    assert_eq!(
        owner.project.as_deref(),
        Some("git:github.com/acme/widget"),
        "its project by the git remote"
    );
    assert_eq!(
        pc.thread_owner(t).unwrap(),
        None,
        "the PC's own thread names no other owner"
    );
    let folder: Option<String> = mac
        .conn
        .query_row("SELECT project FROM threads WHERE id=?1", [copy], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(folder, None, "the PC's folder path never travels");

    mac.rename_thread(copy, "Fix the CI build").unwrap();
    sync(&mac, &pc);
    sync(&pc, &mac);
    assert_eq!(
        state(&pc, t).0,
        "Fix the CI build",
        "the Mac's rename lands"
    );
    assert_eq!(
        pc.thread_owner(t).unwrap(),
        None,
        "and the thread is still the PC's"
    );
    assert_eq!(
        mac.thread_owner(copy).unwrap().map(|o| o.device),
        Some(pc_dev),
        "on both"
    );

    for s in [&pc, &mac] {
        s.put_teammate(&pilot("shipper", "Donny")).unwrap();
    }
    let dm = open_dm(&pc, "shipper", "Donny");
    pc.add_message(dm, "user", "text", "hi Donny").unwrap();
    sync(&pc, &mac);
    let on_mac = dm_of(&mac, "shipper").expect("Donny's DM on the Mac");
    assert_eq!(
        mac.thread_owner(on_mac).unwrap(),
        None,
        "a Pilot's DM is every computer's own"
    );
}

/// A copy of another computer's thread keeps that computer's key once the device circle names it: the key stays when
/// the circle no longer names that device, and when the thread changes on either computer.
#[test]
fn a_copy_keeps_the_key_of_the_computer_that_owns_it() {
    let pc = thread_store();
    let mac = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Fix the build");
    let key = |s: &Store| s.thread_owner(copy).unwrap().and_then(|o| o.key);
    assert_eq!(key(&mac), None, "not before the circle names it");
    let circle = |d: &str| (d == pc_dev).then(|| "ab12".to_string());
    assert_eq!(mac.key_thread_owners(circle).unwrap(), 1);
    assert_eq!(key(&mac).as_deref(), Some("ab12"));
    assert_eq!(mac.key_thread_owners(|_| None).unwrap(), 0);
    assert_eq!(
        key(&mac).as_deref(),
        Some("ab12"),
        "kept once the circle forgets the device"
    );
    mac.rename_thread(copy, "Fix the CI build").unwrap();
    pc.add_message(t, "user", "text", "and the tests").unwrap();
    sync(&mac, &pc);
    sync(&pc, &mac);
    assert_eq!(
        key(&mac).as_deref(),
        Some("ab12"),
        "kept through changes on both"
    );
    assert_eq!(
        pc.thread_owner(t).unwrap(),
        None,
        "the PC's own thread names no owner"
    );
}

/// A linked computer that does not own a thread cannot name another owner for it: its op leaves the owner and the
/// owner's key as they were, on a copy and on the owner's own thread. An op from the owner can hand it over.
#[test]
fn only_the_computer_that_owns_a_thread_names_another_owner() {
    let pc = thread_store();
    let mac = thread_store();
    let other = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let other_dev = other.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    sync(&pc, &other);
    let copy = titled(&mac, "Fix the build");
    mac.key_thread_owners(|d| (d == pc_dev).then(|| "ab12".to_string()))
        .unwrap();
    let owner = |s: &Store, id: i64| s.thread_owner(id).unwrap().map(|o| (o.device, o.key));

    // The third computer's copy names itself the owner, and its next change goes out.
    let theirs = titled(&other, "Fix the build");
    other
        .conn
        .execute("DELETE FROM sync_thread_owner WHERE id=?1", [theirs])
        .unwrap();
    other.rename_thread(theirs, "Mine now").unwrap();
    sync(&other, &mac);
    sync(&other, &pc);
    assert_eq!(state(&mac, copy).0, "Mine now", "the rename itself lands");
    assert_eq!(
        owner(&mac, copy),
        Some((pc_dev.clone(), Some("ab12".into()))),
        "the copy keeps its owner and the owner's key"
    );
    assert_eq!(owner(&pc, t), None, "the PC's own thread stays the PC's");

    // The owner hands it over: its op moves it, and the old owner's key goes.
    pc.conn
        .execute(
            "INSERT INTO sync_thread_owner(id,device) VALUES(?1,?2)",
            rusqlite::params![t, other_dev],
        )
        .unwrap();
    pc.rename_thread(t, "Yours now").unwrap();
    sync(&pc, &mac);
    assert_eq!(state(&mac, copy).0, "Yours now");
    assert_eq!(owner(&mac, copy), Some((other_dev, None)));
}

/// A third computer that meets the Mac first takes the PC's thread from the Mac's message alone, and guesses the Mac
/// owns it. That guess holds only until a `thread` op for it lands: the PC's, arriving in a later sync, names the PC.
#[test]
fn a_copy_first_seen_in_a_message_takes_its_owner_from_the_thread_op_that_comes_later() {
    let pc = thread_store();
    let mac = thread_store();
    let third = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let mac_dev = mac.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Fix the build");
    mac.add_message(copy, "agent", "text", "On it.").unwrap();
    assert!(
        mac.mem_ops_since(&mac_dev, 0)
            .unwrap()
            .iter()
            .all(|o| o.kind == "msg"),
        "the Mac sends only its message"
    );
    let owner = |s: &Store| {
        let id = titled(s, "Fix the build");
        s.thread_owner(id).unwrap().map(|o| o.device)
    };
    sync(&mac, &third);
    assert_eq!(owner(&third), Some(mac_dev), "a guess from the message");
    sync(&pc, &third);
    assert_eq!(
        owner(&third),
        Some(pc_dev),
        "the PC's thread op names the PC"
    );
}

/// A store from before a copy's owner was keyed or guessed gains both columns when it opens, and keeps its owners.
#[test]
fn an_older_owner_table_gains_the_key_and_the_guess() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE sync_thread_owner(id INTEGER PRIMARY KEY, device TEXT NOT NULL, project TEXT);
             INSERT INTO sync_thread_owner(id,device) VALUES(1,'pc');",
        )
        .unwrap();
    // Opening twice is fine: the columns are there the second time.
    for _ in 0..2 {
        let s = Store::open(&path).unwrap();
        let columns: Vec<String> = s
            .conn
            .prepare("SELECT name FROM pragma_table_info('sync_thread_owner')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            columns,
            [
                "id",
                "device",
                "project",
                "key",
                "guess",
                "dropped",
                "local_base_hash",
                // A copy can display the shared folder name without a local path.
                "project_leaf"
            ]
        );
        let device: String = s
            .conn
            .query_row("SELECT device FROM sync_thread_owner WHERE id=1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(device, "pc");
    }
}

#[test]
fn linked_side_thread_never_appears_as_a_lead_between_sync_batches() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let lead = pc.create_thread("Plan", "codex", None).unwrap();
    pc.add_message(lead, "user", "text", "start").unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    let child = pc.create_thread("Check", "codex", Some(lead)).unwrap();
    pc.add_message(child, "user", "text", "verify").unwrap();
    pc.log_linked_conversations().unwrap();
    let device = pc.mem_device().unwrap();
    let after = mac.mem_vector().unwrap()[&device];
    let ops = pc.mem_ops_since(&device, after).unwrap();
    for op in ops {
        mac.mem_apply(&[op]).unwrap();
        let rows = mac.threads().unwrap();
        assert_eq!(rows.iter().filter(|t| t.parent_id.is_none()).count(), 1);
    }
    assert_eq!(bodies(&mac, titled(&mac, "Check")), ["verify"]);
    assert_eq!(tree(&mac, &["Check"])[0].1.as_deref(), Some("Plan"));
}

#[test]
fn linked_side_threads_repair_a_message_only_upgrade_without_touching_local_leads() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let local = mac.create_thread("Local", "codex", None).unwrap();
    let lead = pc.create_thread("Plan", "codex", None).unwrap();
    assert_eq!(local, lead);
    pc.add_message(lead, "user", "text", "start").unwrap();
    for n in 0..10 {
        let child = pc
            .create_thread(&format!("Side {n}"), "codex", Some(lead))
            .unwrap();
        pc.add_message(child, "user", "text", "verify").unwrap();
    }
    sync(&pc, &mac);
    let roots = || {
        mac.threads()
            .unwrap()
            .iter()
            .filter(|t| t.parent_id.is_none())
            .count()
    };
    assert_eq!(roots(), 12);
    pc.conn
        .execute("DELETE FROM sync_threads_dirty", [])
        .unwrap();
    mac.log_linked_conversations().unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    let check = || {
        assert_eq!(roots(), 2);
        let copy = titled(&mac, "Plan");
        let owner = mac.thread_owner(copy).unwrap().unwrap();
        assert!(owner.confirmed);
        assert_eq!(owner.device, pc.mem_device().unwrap());
        assert_eq!(mac.child_threads(copy).unwrap().len(), 10);
        assert!(mac.child_threads(local).unwrap().is_empty());
        for n in 0..10 {
            assert_eq!(bodies(&mac, titled(&mac, &format!("Side {n}"))), ["verify"]);
        }
    };
    check();
    mac.mem_rebuild().unwrap();
    check();
    assert_eq!(sync(&mac, &pc), 0);
}

#[test]
fn linked_side_thread_finds_its_parent_after_a_later_batch() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let parent = pc.create_thread("Plan", "codex", None).unwrap();
    let side = pc.create_thread("Check", "codex", Some(parent)).unwrap();
    pc.create_thread("Private draft", "codex", None).unwrap();
    pc.add_message(side, "user", "text", "verify").unwrap();
    pc.set_thread_settled(side, true, 1234).unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Check");
    assert_eq!(thread_count(&mac), 1, "neither empty thread travelled");
    assert!(
        mac.threads().unwrap().is_empty(),
        "waiting child listed as a lead"
    );
    assert_eq!(tree(&mac, &["Check"])[0].1, None);
    let owner = mac.thread_owner(copy).unwrap().unwrap().device;

    pc.add_message(parent, "agent", "text", "done").unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    let check = || {
        assert_eq!(thread_count(&mac), 2, "the unrelated draft stayed private");
        assert_eq!(tree(&mac, &["Check"])[0].1.as_deref(), Some("Plan"));
        assert_eq!(mac.thread_marks().unwrap()[&copy].settled_at, Some(1234));
        assert_eq!(mac.thread_owner(copy).unwrap().unwrap().device, owner);
    };
    check();
    mac.mem_rebuild().unwrap();
    check();
    assert_eq!(sync(&mac, &pc), 0, "attaching the copy did not echo it");
}

#[test]
fn linked_side_threads_cannot_become_each_others_ancestors() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    for (uid, parent) in [("A", "B"), ("B", "A")] {
        let body = json!({"title": uid, "agent": "codex", "kind": "chat", "parent": parent});
        super::append(&pc.conn, uid, false, "thread", body.to_string()).unwrap();
        sync(&pc, &mac);
    }
    let roots = || {
        tree(&mac, &["A", "B"])
            .iter()
            .filter(|t| t.1.is_none())
            .count()
    };
    assert_eq!(roots(), 1);
    mac.mem_rebuild().unwrap();
    assert_eq!(roots(), 1);
}

#[test]
fn linked_profile_preserves_a_local_settlement_across_replay_before_the_next_wake() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Review", "codex", None).unwrap();
    s.add_message(t, "user", "text", "check").unwrap();
    s.log_linked_conversations().unwrap();
    s.set_thread_settled(t, true, 1234).unwrap();
    s.mem_rebuild().unwrap();
    assert_eq!(s.thread_marks().unwrap()[&t].settled_at, Some(1234));
}

#[test]
fn linked_copy_keeps_local_edits_until_its_owner_changes_it() {
    let pc = Store::memory_db().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("receiver.db");
    let mac = Store::open(&path).unwrap();
    let t = pc.create_thread("Review", "codex", None).unwrap();
    pc.add_message(t, "user", "text", "check").unwrap();
    pc.log_linked_conversations().unwrap();
    mac.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Review");
    mac.set_thread_settled(copy, true, 1234).unwrap();
    mac.set_thread_pinned(copy, true).unwrap();
    mac.rename_thread(copy, "Read later").unwrap();
    let local = state(&mac, copy);

    mac.mem_rebuild().unwrap();
    assert_eq!(state(&mac, copy), local);
    mac.log_linked_conversations().unwrap();
    drop(mac);
    let mac = Store::open(&path).unwrap();
    mac.mem_rebuild().unwrap();
    assert_eq!(state(&mac, copy), local);
    assert_eq!(sync(&mac, &pc), 0, "the copy never published its edits");
    assert_eq!(
        mac.thread_owner(copy).unwrap().unwrap().device,
        pc.mem_device().unwrap()
    );

    // A new operation counts even when the owner changed the title back while offline.
    pc.rename_thread(t, "Final review").unwrap();
    pc.log_linked_conversations().unwrap();
    pc.rename_thread(t, "Review").unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    assert_eq!(state(&mac, copy), state(&pc, t));

    // A pending edit must not hide a new owner change arriving before the next wake.
    mac.set_thread_pinned(copy, true).unwrap();
    pc.rename_thread(t, "Approved").unwrap();
    pc.log_linked_conversations().unwrap();
    sync(&pc, &mac);
    assert_eq!(state(&mac, copy), state(&pc, t));
    mac.mem_rebuild().unwrap();
    assert_eq!(state(&mac, copy), state(&pc, t));
}

#[test]
fn linked_profile_keeps_the_legacy_author_even_after_a_local_reply() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let t = pc.create_thread("Review", "codex", None).unwrap();
    pc.add_message(t, "user", "text", "check").unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Review");
    mac.conn
        .execute_batch("DELETE FROM sync_thread_owner")
        .unwrap();
    mac.add_message(copy, "user", "text", "reply").unwrap();
    mac.log_linked_conversations().unwrap();
    assert_eq!(
        mac.thread_owner(copy).unwrap().map(|o| o.device),
        Some(pc.mem_device().unwrap())
    );
    assert!(mac
        .mem_ops_since(&mac.mem_device().unwrap(), 0)
        .unwrap()
        .iter()
        .all(|op| op.kind != "thread"));
}

/// A Mac took the PC's threads before thread state travelled. A copy made from the PC's messages alone, and one the
/// Mac held from then, are the PC's; the Mac logs no state of its own for them.
#[test]
fn a_thread_first_seen_in_the_other_computers_messages_is_that_computers() {
    // The PC on a build from before thread state travelled: it logs messages and no thread state.
    let pc = thread_store();
    pc.conn
        .execute_batch(
            "DROP TRIGGER threads_sync_new; DROP TRIGGER threads_sync_changed; DROP TRIGGER threads_sync_gone;
             DROP TABLE sync_threads_dirty;",
        )
        .unwrap();
    let pc_dev = pc.mem_device().unwrap();
    let t = pc.create_thread("Old chat", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "hello").unwrap();

    let mac = thread_store();
    let dev = mac.mem_device().unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Old chat");
    let owner = |s: &Store| s.thread_owner(copy).unwrap().map(|o| o.device);
    assert_eq!(
        owner(&mac),
        Some(pc_dev.clone()),
        "made from the PC's message: the PC's"
    );

    // The Mac as it was when it took the copy on the older build: no owner kept, its threads not yet looked over.
    mac.conn
        .execute_batch(
            "DELETE FROM sync_thread_owner; DELETE FROM app_kv WHERE key='sync.threads';",
        )
        .unwrap();
    mac.mem_vector().unwrap();
    assert_eq!(owner(&mac), Some(pc_dev), "held from before: the PC's");
    assert!(
        mac.mem_ops_since(&dev, 0)
            .unwrap()
            .iter()
            .all(|o| o.kind != "thread"),
        "the Mac logs no state of its own for the PC's thread"
    );
}

/// The person renames the PC's thread on a third computer that knows it only from the Mac's message (so it guesses the
/// Mac owns it), before the PC's own ops reach it. A guess never goes into an op: the rename names no owner. The owner
/// is read off the log alone, so the PC's older op still names it: on the third computer once it arrives, on the Mac,
/// on computers that take the three chains in either order, and through a rebuild.
#[test]
fn a_guess_never_goes_into_an_op_and_the_op_that_names_an_owner_names_it_in_any_order() {
    let pc = thread_store();
    let mac = thread_store();
    let third = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let mac_dev = mac.mem_device().unwrap();
    let third_dev = third.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    mac.add_message(titled(&mac, "Fix the build"), "agent", "text", "On it.")
        .unwrap();
    sync(&mac, &third);
    let owner =
        |s: &Store, title: &str| s.thread_owner(titled(s, title)).unwrap().map(|o| o.device);
    assert_eq!(
        owner(&third, "Fix the build"),
        Some(mac_dev.clone()),
        "a guess"
    );
    third
        .rename_thread(titled(&third, "Fix the build"), "Fix the CI build")
        .unwrap();
    let origins: Vec<serde_json::Value> = third
        .mem_ops_since(&third_dev, 0)
        .unwrap()
        .iter()
        .filter(|o| o.kind == "thread")
        .map(|o| serde_json::from_str::<serde_json::Value>(&o.body).unwrap()["origin"].clone())
        .collect();
    assert_eq!(
        origins,
        [serde_json::Value::Null],
        "the rename names no owner"
    );

    // Later computers take the three chains in one order and the other.
    let fourth = thread_store();
    let fifth = thread_store();
    for s in [&pc, &mac, &third] {
        sync(s, &fourth);
    }
    for s in [&third, &mac, &pc] {
        sync(s, &fifth);
    }
    sync(&pc, &third);
    sync(&third, &mac);
    for (name, s) in [
        ("third", &third),
        ("mac", &mac),
        ("fourth", &fourth),
        ("fifth", &fifth),
    ] {
        assert_eq!(
            owner(s, "Fix the CI build"),
            Some(pc_dev.clone()),
            "{name}: the rename lands and the PC owns it"
        );
    }
    crate::memlayers::oplog::rebuild(&third.conn).unwrap();
    assert_eq!(
        owner(&third, "Fix the CI build"),
        Some(pc_dev),
        "and after a rebuild"
    );
}

/// A third computer on an older build met the PC's thread first in the Mac's message and kept the Mac as its owner,
/// not marked a guess; the PC's op then came and was ignored (it was not from the owner it held). When this build opens
/// it, an owner some op names is read off the log (the PC), and one no op names (a thread from a computer that logs no
/// thread state, known only from its message) becomes a guess.
#[test]
fn an_owner_kept_before_guesses_were_marked_is_read_off_the_log_when_the_store_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("third.db");
    let pc = thread_store();
    let mac = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let mac_dev = mac.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    mac.add_message(titled(&mac, "Fix the build"), "agent", "text", "On it.")
        .unwrap();
    // A thread the third computer knows only from a message: its computer is on a build that logs no thread state, so no
    // op names its owner.
    let older = thread_store();
    older
        .conn
        .execute_batch(
            "DROP TRIGGER threads_sync_new; DROP TRIGGER threads_sync_changed; DROP TRIGGER threads_sync_gone;
             DROP TABLE sync_threads_dirty;",
        )
        .unwrap();
    let older_dev = older.mem_device().unwrap();
    let notes = older.create_thread("Old notes", "claude", None).unwrap();
    older.add_message(notes, "user", "text", "jot").unwrap();
    {
        let third = Store::open(&path).unwrap();
        sync(&mac, &third);
        sync(&pc, &third);
        sync(&older, &third);
        // As the older build left it: each owner the writer of the first message, nothing marked a guess.
        let fix = titled(&third, "Fix the build");
        third
            .conn
            .execute_batch(&format!(
                "UPDATE sync_thread_owner SET device='{mac_dev}', key=NULL WHERE id={fix};
                 UPDATE sync_thread_owner SET guess=NULL;
                 ALTER TABLE sync_thread_owner DROP COLUMN guess;"
            ))
            .unwrap();
    }
    let third = Store::open(&path).unwrap();
    let owner = |title: &str| {
        third
            .conn
            .query_row(
                "SELECT o.device, o.guess FROM sync_thread_owner o JOIN threads t ON t.id=o.id WHERE t.title=?1",
                [title],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .unwrap()
    };
    assert_eq!(
        owner("Fix the build"),
        (pc_dev, None),
        "the PC's op names it"
    );
    assert_eq!(
        owner("Old notes"),
        (older_dev, Some(1)),
        "no op names it: a guess"
    );
}

/// A computer names itself owner only of a thread made on it. The PC is on an older build (it logs no thread state) when
/// the Mac learns its thread from a message (a guess), and the person renames it there. A third computer first hears of
/// the thread through that rename: it holds a guess too, never an owner of its own, so the pin made there names no owner.
/// The PC then upgrades and its op names it, later in the log than the pin. Once every op is everywhere (also on two
/// computers that join late, taking the chains in opposite orders, and through a rebuild), each one says the PC.
#[test]
fn a_thread_first_seen_in_another_computers_op_is_never_this_ones() {
    let pc = thread_store();
    let mac = thread_store();
    let third = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let third_dev = third.mem_device().unwrap();
    pc.conn
        .execute_batch(
            "DROP TRIGGER threads_sync_new; DROP TRIGGER threads_sync_changed; DROP TRIGGER threads_sync_gone;
             DROP TABLE sync_threads_dirty;",
        )
        .unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    sync(&pc, &mac);
    mac.rename_thread(titled(&mac, "Fix the build"), "Fix the CI build")
        .unwrap();
    sync(&mac, &third);
    let owner =
        |s: &Store, title: &str| s.thread_owner(titled(s, title)).unwrap().map(|o| o.device);
    assert!(
        owner(&third, "Fix the CI build").is_some(),
        "a guess, never this computer's"
    );
    third
        .set_thread_pinned(titled(&third, "Fix the CI build"), true)
        .unwrap();
    // The PC upgrades later, so its own op comes after the pin in the log (its clock is later).
    std::thread::sleep(std::time::Duration::from_millis(5));
    pc.conn.execute_batch(super::THREADS_SCHEMA).unwrap();

    let fourth = thread_store();
    let fifth = thread_store();
    let all = [&pc, &mac, &third, &fourth, &fifth];
    for to in all {
        for from in all {
            if !std::ptr::eq(from, to) {
                sync(from, to);
            }
        }
    }
    for to in all.iter().rev() {
        for from in all.iter().rev() {
            if !std::ptr::eq(*from, *to) {
                sync(from, to);
            }
        }
    }
    assert_eq!(pc.thread_owner(t).unwrap(), None, "the PC's own");
    for (name, s) in [
        ("mac", &mac),
        ("third", &third),
        ("fourth", &fourth),
        ("fifth", &fifth),
    ] {
        assert_eq!(
            owner(s, "Fix the CI build"),
            Some(pc_dev.clone()),
            "{name}: the PC owns it"
        );
    }
    for s in [&third, &fourth] {
        crate::memlayers::oplog::rebuild(&s.conn).unwrap();
        assert_eq!(
            owner(s, "Fix the CI build"),
            Some(pc_dev.clone()),
            "and after a rebuild"
        );
    }
    let named: Vec<serde_json::Value> = third
        .mem_ops_since(&third_dev, 0)
        .unwrap()
        .iter()
        .filter(|o| o.kind == "thread")
        .map(|o| serde_json::from_str::<serde_json::Value>(&o.body).unwrap()["origin"].clone())
        .collect();
    assert!(
        !named.contains(&serde_json::Value::String(third_dev.clone())),
        "the third computer's ops never name it: {named:?}"
    );
}

/// The pass that reads an older store's owners off its log runs until it has run, whatever stopped it on an earlier
/// open (the app and the daemon open one file; a crash, or a busy store): it is marked done on its own, not taken as
/// done because the column it came with is there.
#[test]
fn an_owner_pass_stopped_on_one_open_runs_on_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    let t = {
        let s = Store::open(&path).unwrap();
        s.conn
            .execute(
                "INSERT INTO threads(title,agent,created_at,updated_at) VALUES('Old notes','claude',1,1)",
                [],
            )
            .unwrap();
        let t = s.conn.last_insert_rowid();
        s.conn
            .execute_batch(&format!(
                "INSERT INTO sync_thread_owner(id,device) VALUES({t},'{}');
                 ALTER TABLE sync_thread_owner DROP COLUMN guess;
                 DELETE FROM app_kv WHERE key='sync.owners';
                 CREATE TRIGGER stop_the_pass BEFORE UPDATE ON sync_thread_owner
                 BEGIN SELECT RAISE(ABORT, 'stopped'); END;",
                "ab".repeat(16)
            ))
            .unwrap();
        t
    };
    assert!(Store::open(&path).is_err(), "the pass is stopped");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TRIGGER stop_the_pass")
        .unwrap();
    let s = Store::open(&path).unwrap();
    let guess: Option<i64> = s
        .conn
        .query_row(
            "SELECT guess FROM sync_thread_owner WHERE id=?1",
            [t],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        guess,
        Some(1),
        "the pass ran: no op names it, so it is a guess"
    );
}

/// Whether this computer wrote a fact's source reads that note's own ops, found by the note's uid: a large log costs it
/// nothing more.
#[test]
fn a_facts_writer_is_read_off_its_notes_own_ops() {
    let s = thread_store();
    let plan: Vec<String> = s
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {}", super::SOURCE_FIRST))
        .unwrap()
        .query_map(rusqlite::params!["u", "s"], |r| r.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        plan.iter()
            .any(|p| p.contains("USING INDEX mem_ops_uid (uid=?)")),
        "{plan:?}"
    );
    assert!(!plan.iter().any(|p| p.starts_with("SCAN")), "{plan:?}");
}

/// A copy whose owner left the device circle drops out of the thread list, and comes back when that computer is a
/// member again: [`Store::drop_thread_owners`] follows the circle both ways and says the threads moved.
#[test]
fn a_copy_leaves_the_list_with_its_computer_and_comes_back_with_it() {
    let pc = thread_store();
    let mut mac = thread_store();
    let pc_dev = pc.mem_device().unwrap();
    let t = pc.create_thread("Fix the build", "claude", None).unwrap();
    pc.add_message(t, "user", "text", "fix it").unwrap();
    let own = mac.create_thread("Mac's own", "claude", None).unwrap();
    sync(&pc, &mac);
    let copy = titled(&mac, "Fix the build");
    mac.key_thread_owners(|d| (d == pc_dev).then(|| "ab12".to_string()))
        .unwrap();
    let moved = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let m = moved.clone();
    mac.set_change_hook(move |c| {
        if *c == crate::changes::Change::Threads {
            m.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let listed = |s: &Store| {
        s.threads()
            .unwrap()
            .iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        mac.drop_thread_owners(|_| true).unwrap(),
        0,
        "control: a member's copy stays"
    );
    assert!(listed(&mac).contains(&copy) && listed(&mac).contains(&own));
    let side = mac
        .create_thread("Side of the copy", "claude", Some(copy))
        .unwrap();
    let found = |s: &Store| {
        let q = crate::search::Query {
            query: "fix".into(),
            ..Default::default()
        };
        (s.search(&q).unwrap().items.iter()).any(|h| h.thread_id == Some(copy))
    };
    let unread = |s: &Store| (s.thread_unread(None).unwrap().iter()).any(|u| u.thread_id == copy);
    assert!(found(&mac) && unread(&mac), "control: searched and counted");
    assert_eq!(mac.drop_thread_owners(|k| k != "ab12").unwrap(), 1);
    assert!(
        !found(&mac),
        "search still finds the removed computer's thread"
    );
    assert!(!unread(&mac), "its unread still counts");
    assert!(
        !listed(&mac).contains(&side),
        "a side thread of it is still listed"
    );
    assert!(
        !listed(&mac).contains(&copy),
        "the removed computer's thread is still listed"
    );
    assert!(
        listed(&mac).contains(&own),
        "this computer's own thread left with it"
    );
    assert_eq!(
        moved.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the list was not told"
    );
    assert_eq!(
        mac.drop_thread_owners(|k| k != "ab12").unwrap(),
        0,
        "a second pass changes nothing"
    );
    pc.add_message(t, "user", "text", "and the tests").unwrap();
    sync(&pc, &mac);
    assert!(
        !listed(&mac).contains(&copy),
        "an op that came after brought it back"
    );
    moved.store(1, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(mac.drop_thread_owners(|_| true).unwrap(), 1);
    assert!(
        listed(&mac).contains(&copy),
        "linked again, it did not come back"
    );
    assert_eq!(moved.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn pilot_uid_converges_across_two_stores_in_mem_ops() {
    let a = thread_store();
    let b = thread_store();
    let shared_uid = crate::ids::PilotId::new().0;
    let make_pilot = |id: &str| {
        let mut p = pilot(id, "Scout");
        p.pilot_uid = Some(shared_uid.clone());
        p
    };
    a.put_teammate(&make_pilot("scout")).unwrap();
    b.put_teammate(&make_pilot("scout")).unwrap();

    let a_dev = a.mem_device().unwrap();
    let b_dev = b.mem_device().unwrap();
    let a_ops = a.mem_ops_since(&a_dev, 0).unwrap();
    let b_ops = b.mem_ops_since(&b_dev, 0).unwrap();
    let a_uid = a_ops
        .iter()
        .find(|o| o.kind == "pilot")
        .map(|o| o.uid.clone())
        .expect("a pilot op");
    let b_uid = b_ops
        .iter()
        .find(|o| o.kind == "pilot")
        .map(|o| o.uid.clone())
        .expect("b pilot op");

    assert_eq!(a_uid, b_uid);
    assert_eq!(a_uid.len(), 32);
    assert!(a_uid.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_eq!(
        a_uid,
        crate::ids::UuidV7::parse(&shared_uid)
            .unwrap()
            .compact_hex()
    );
}

#[test]
fn auto_thread_backfill_false_skips_scanning_local_threads() {
    let s = Store::memory_db().unwrap();
    assert!(
        !s.auto_thread_backfill(),
        "a fresh store does not backfill threads"
    );
    let _tid = s
        .create_thread("Private before linking", "claude", None)
        .unwrap();
    let dev = s.mem_device().unwrap();
    let _vec = s.mem_vector().unwrap();
    let ops = s.mem_ops_since(&dev, 0).unwrap();
    assert!(
        !ops.iter().any(|o| o.kind == "thread"),
        "threads must not auto-backfill when auto_thread_backfill is false: {ops:?}"
    );

    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("seq-no-thread-backfill-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let opened = Store::open(dir.join("sequence.db")).unwrap();
    assert!(!opened.auto_thread_backfill());
    drop(opened);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every copy here of another computer's thread, with that computer and the thread's project by its portable key, in
/// one read: this computer's own threads are not in it, and a copy dropped from the list is not either.
#[test]
fn the_copies_here_name_their_computer_and_project_in_one_read() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("nova");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::write(
        repo.join(".git").join("config"),
        "[remote \"origin\"]\n\turl = git@github.com:Owner/Nova.git\n",
    )
    .unwrap();
    let (mac, pc) = (thread_store(), thread_store());
    let own = mac.create_thread("Mac fix", "claude", None).unwrap();
    let theirs = pc
        .create_thread_as(
            "PC fix",
            "codex",
            None,
            "chat",
            Some(&repo.to_string_lossy()),
        )
        .unwrap();
    pc.add_message(theirs, "user", "text", "go").unwrap();
    assert!(sync(&pc, &mac) > 0);
    let copy = titled(&mac, "PC fix");
    let owners = mac.thread_owners().unwrap();
    assert_eq!(owners.len(), 1, "{owners:?}");
    let owner = &owners[&copy];
    assert_eq!(owner.device, pc.mem_device().unwrap());
    assert_eq!(owner.project.as_deref(), Some("git:github.com/owner/nova"));
    assert!(!owners.contains_key(&own));
    mac.drop_thread_owners(|_| false).unwrap();
    mac.key_thread_owners(|_| Some("bb".into())).unwrap();
    mac.drop_thread_owners(|k| k != "bb").unwrap();
    assert!(
        mac.thread_owners().unwrap().is_empty(),
        "a dropped copy is not listed"
    );
}

#[test]
fn simultaneous_first_threads_stay_distinct_in_both_directions() {
    let (a, b) = (thread_store(), thread_store());
    let create = |s: &Store, title: &str| {
        let id = s.create_thread(title, "codex", None).unwrap();
        s.conn
            .execute("UPDATE threads SET created_at=42 WHERE id=?1", [id])
            .unwrap();
        s.add_message(id, "user", "text", title).unwrap();
        id
    };
    let left = create(&a, "Left");
    let right = create(&b, "Right");
    assert_eq!(left, right, "control: independent stores reused the row id");
    let uid = |s: &Store, id: i64| s.sync_uid("thread", &id.to_string()).unwrap();
    let (l, r) = (uid(&a, left), uid(&b, right));
    assert_ne!(
        l, r,
        "different conversations may start in the same millisecond"
    );
    assert!(sync(&a, &b) > 0);
    assert!(sync(&b, &a) > 0);
    for (here, there, own, other, key) in [(&a, &b, left, "Right", &r), (&b, &a, right, "Left", &l)]
    {
        let copy = titled(here, other);
        assert_ne!(copy, own);
        assert_eq!(&uid(here, copy), key);
        assert_eq!(&here.sync_uid("chat", &copy.to_string()).unwrap(), key);
        let owners = here.thread_owners().unwrap();
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[&copy].device, there.mem_device().unwrap());
        let messages = here.messages_before(copy, i64::MAX, 10).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].body, other);
    }
}

#[test]
fn a_chat_note_before_the_first_message_follows_the_thread() {
    note_before_message(false);
}

#[test]
fn a_chat_note_before_the_first_message_follows_the_dm() {
    note_before_message(true);
}

fn note_before_message(dm: bool) {
    use crate::memlayers::{Layer, MemOpts, Place, Who};
    let sender = Store::memory_db().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("receiver.db");
    let receiver = Store::open(&path).unwrap();
    let mut scout = pilot("scout", "Scout");
    crate::teammates::ensure_pilot_uid(&mut scout);
    sender.put_teammate(&scout).unwrap();
    let who = Who::Teammate("scout".into());
    let place = |id| Place {
        chat: Some(id),
        ..Place::default()
    };
    let thread = if dm {
        open_dm(&sender, "scout", "Scout")
    } else {
        sender.create_thread("Plans", "codex", None).unwrap()
    };
    let note = sender
        .mem_remember(
            &who,
            &place(thread),
            Layer::Chat,
            "Staging is blue",
            &MemOpts::default(),
        )
        .unwrap();
    sync(&sender, &receiver);
    assert_eq!(thread_count(&receiver), 0);
    assert!(receiver.mem_by_uid(&note.uid).unwrap().is_some());
    let unrelated = receiver.create_thread("Other", "codex", None).unwrap();
    sender
        .add_message(thread, "user", "text", "Use staging")
        .unwrap();
    sync(&sender, &receiver);
    let check = |s: &Store| {
        let copy = if dm {
            dm_of(s, "scout").unwrap()
        } else {
            titled(s, "Plans")
        };
        assert_ne!(copy, thread);
        assert_eq!(bodies(s, copy), ["Use staging"]);
        let recalls = |id| {
            s.mem_recall(&who, &place(id), "staging", 1000)
                .unwrap()
                .picked
                .iter()
                .any(|p| p.entry.uid == note.uid)
        };
        assert!(!recalls(unrelated));
        assert!(
            recalls(copy),
            "the earlier note must be recalled in the incoming chat"
        );
    };
    check(&receiver);
    drop(receiver);
    check(&Store::open(&path).unwrap());
}

#[test]
fn a_pilots_dm_carries_its_memory_when_both_computers_opened_it_offline() {
    use crate::memlayers::{Layer, MemOpts, Place, Who};
    let desktop = Store::memory_db().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mac.db");
    let mac = Store::open(&path).unwrap();
    let mut pilot = pilot("scout", "Scout");
    crate::teammates::ensure_pilot_uid(&mut pilot);
    desktop.put_teammate(&pilot).unwrap();
    sync(&desktop, &mac);
    let local = open_dm(&desktop, "scout", "Scout");
    let unrelated = mac.create_thread("Scout", "codex", None).unwrap();
    let other = open_dm(&mac, "scout", "Scout");
    desktop
        .add_message(local, "user", "text", "Use staging")
        .unwrap();
    mac.add_message(other, "user", "text", "Build it").unwrap();
    sync(&desktop, &mac);
    drop(mac);
    let mac = Store::open(&path).unwrap();
    desktop
        .mate_remember(
            "scout",
            crate::matememory::GLOBAL,
            "Use a blue staging site",
            Some(local),
        )
        .unwrap();
    let note = desktop
        .mem_remember(
            &Who::Teammate("scout".into()),
            &Place {
                chat: Some(local),
                ..Place::default()
            },
            Layer::Chat,
            "Staging is blue",
            &MemOpts::default(),
        )
        .unwrap();
    sync(&desktop, &mac);
    sync(&mac, &desktop);
    for (store, dm) in [(&desktop, local), (&mac, other)] {
        let mut seen = bodies(store, dm);
        seen.sort();
        assert_eq!(seen, ["Build it", "Use staging"]);
        assert_eq!(
            store.mem_by_uid(&note.uid).unwrap().unwrap().key,
            dm.to_string()
        );
    }
    let recalls = |chat| {
        mac.mem_recall(
            &Who::Teammate("scout".into()),
            &Place {
                chat: Some(chat),
                ..Place::default()
            },
            "staging",
            1000,
        )
        .unwrap()
        .picked
        .iter()
        .any(|p| p.entry.uid == note.uid)
    };
    assert!(recalls(other));
    assert!(mac
        .mate_recall_in("scout", None, 1000)
        .unwrap()
        .iter()
        .any(|m| m.text == "Use a blue staging site"));
    assert!(mac
        .mem_recall(
            &Who::Teammate("scout".into()),
            &Place::workspace("unrelated"),
            "staging",
            1000
        )
        .is_err());
    assert!(mac.mem_home(&Who::Teammate("unknown".into())).is_err());
    assert!(!recalls(unrelated));
    assert!(bodies(&mac, unrelated).is_empty());
    let uid = desktop.thread_uid(local).unwrap().unwrap();
    assert_eq!(mac.thread_with_uid(&uid).unwrap(), Some(other));
    super::rebuild(&mac.conn).unwrap();
    assert!(recalls(other));
    assert_eq!(bodies(&mac, other).len(), 2);
}

/// `git` in `dir`, with no system or global config.
fn run_git(dir: &std::path::Path, args: &[&str]) {
    let mut cmd = std::process::Command::new("git");
    crate::process::hide_console(&mut cmd);
    let result = cmd
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("empty"))
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn linked_project_follows_folder_edits_without_rekeying_memory() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| run_git(dir.path(), args);
    git(&["init", "--bare", "source"]);
    let ssh = dir.path().join("first");
    let https = dir.path().join("second");
    let folder = ssh.to_str().unwrap();
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
    let t = pc.create_thread("Review", "codex", None).unwrap();
    pc.add_message(t, "user", "text", "check").unwrap();
    let send = || {
        pc.log_linked_conversations().unwrap();
        sync(&pc, &mac)
    };
    assert!(send() > 0);
    let copy = titled(&mac, "Review");
    let project = || {
        let owner = mac.thread_owner(copy).unwrap().unwrap();
        assert_eq!(owner.device, pc.mem_device().unwrap());
        assert_eq!(mac.thread_project(copy), None);
        owner.project
    };
    assert_eq!(project(), None);

    // Memory already knows this folder from before the checkout existed.
    let memory = pc.sync_uid("project", folder).unwrap();
    assert!(memory.starts_with("path:"));
    for (name, url) in [
        ("first", "git@example.org:Team/Tool.git"),
        ("second", "https://reader@example.org/team/tool.git"),
    ] {
        git(&["clone", "source", name]);
        git(&["-C", name, "remote", "set-url", "origin", url]);
    }
    let local = super::project_key(https.to_str().unwrap());
    assert_eq!(local, "git:example.org/team/tool");
    pc.set_thread_project(t, Some(folder)).unwrap();
    assert_eq!(send(), 1);
    assert_eq!(project(), Some(local.clone()));
    // A rename reuses the assignment. Selecting the folder again refreshes it.
    git(&[
        "-C",
        "first",
        "remote",
        "set-url",
        "origin",
        "git@example.org:team/new.git",
    ]);
    pc.rename_thread(t, "Revised").unwrap();
    assert_eq!(send(), 1);
    assert_eq!(project(), Some(local));
    pc.set_thread_project(t, Some(folder)).unwrap();
    assert_eq!(send(), 1);
    assert_eq!(project().as_deref(), Some("git:example.org/team/new"));
    assert_eq!(pc.sync_uid("project", folder).unwrap(), memory);
    assert_eq!(send(), 0);

    git(&[
        "-C",
        "second",
        "remote",
        "set-url",
        "origin",
        "https://example.org/team/other.git",
    ]);
    pc.set_thread_project(t, https.to_str()).unwrap();
    assert_eq!(send(), 1);
    assert_eq!(project().as_deref(), Some("git:example.org/team/other"));
    // The leaf is now shared for display. Keep the random parent as a canary for any path disclosure.
    let plain = dir.path().join("Notes");
    std::fs::create_dir(&plain).unwrap();
    pc.set_thread_project(t, plain.to_str()).unwrap();
    assert_eq!(send(), 1);
    assert_eq!(
        mac.thread_owner(copy)
            .unwrap()
            .unwrap()
            .project_leaf
            .as_deref(),
        Some("Notes")
    );
    let key = project().unwrap();
    assert!(key.starts_with("path:"));
    assert!(!key.contains(dir.path().to_str().unwrap()));
    assert!(pc
        .mem_ops_since(&pc.mem_device().unwrap(), 0)
        .unwrap()
        .iter()
        .all(|op| !op
            .body
            .contains(dir.path().file_name().unwrap().to_str().unwrap())));
    pc.set_thread_project(t, None).unwrap();
    assert_eq!(send(), 1);
    assert_eq!(project(), None);
    assert_eq!(mac.thread_owner(copy).unwrap().unwrap().project_leaf, None);
    assert_eq!(pc.thread_owner(t).unwrap(), None);
    mac.log_linked_conversations().unwrap();
    assert_eq!(sync(&mac, &pc), 0);
}

/// Chats that synced before folder changes travelled keep, on the other computer, the project an older build sent:
/// none when the folder came after the first sync, or memory's key from before the checkout had a remote. Once per
/// computer, as its store opens, each chat it owns that already synced is offered again with its project worked out
/// afresh: the copies converge on one exchange, a chat whose project was right sends nothing, another computer's chat
/// is never offered, a stop before the mark is written leaves nothing marked, and opening again changes nothing.
#[test]
fn an_upgrade_offers_each_synced_chat_this_computer_owns_again_with_its_current_project() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| run_git(dir.path(), args);
    let folder = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
    let db = dir.path().join("sequence.db");
    let dirty = |s: &Store| -> Vec<i64> {
        s.conn
            .prepare("SELECT id FROM sync_threads_dirty ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let mac = Store::memory_db().unwrap();
    let send = |pc: &Store| {
        pc.log_linked_conversations().unwrap();
        sync(pc, &mac)
    };
    let project = |title: &str| {
        let owner = mac.thread_owner(titled(&mac, title)).unwrap().unwrap();
        owner.project
    };
    let theirs = mac.create_thread("Theirs", "codex", None).unwrap();
    mac.add_message(theirs, "user", "text", "elsewhere")
        .unwrap();
    mac.log_linked_conversations().unwrap();

    let pc = Store::open(&db).unwrap();
    assert!(sync(&mac, &pc) > 0);
    assert!(pc.thread_owner(titled(&pc, "Theirs")).unwrap().is_some());
    let made = |title: &str| {
        let t = pc.create_thread(title, "codex", None).unwrap();
        pc.add_message(t, "user", "text", "check").unwrap();
        t
    };
    // Memory's key for the first folder, made before its checkout had a remote: what an older build sent.
    let memory = pc.sync_uid("project", &folder("first")).unwrap();
    assert!(memory.starts_with("path:"));
    git(&["init", "--bare", "source"]);
    for (name, url) in [
        ("first", "git@example.org:team/tool.git"),
        ("second", "https://example.org/team/other.git"),
    ] {
        git(&["clone", "source", name]);
        git(&["-C", name, "remote", "set-url", "origin", url]);
    }
    let (stale, missing, current) = (made("Stale"), made("Missing"), made("Current"));
    pc.set_thread_project(current, Some(&folder("second")))
        .unwrap();
    assert!(send(&pc) > 0);
    assert_eq!(
        project("Current").as_deref(),
        Some("git:example.org/team/other")
    );
    assert_eq!(project("Missing"), None);
    pc.set_thread_project(stale, Some(&folder("first")))
        .unwrap();
    pc.conn
        .execute(
            "INSERT INTO sync_thread_project(id,project) VALUES(?1,?2)",
            rusqlite::params![stale, memory],
        )
        .unwrap();
    // Nor did an older build offer a chat again when only its folder changed.
    pc.set_thread_project(missing, Some(&folder("second")))
        .unwrap();
    pc.conn
        .execute("DELETE FROM sync_threads_dirty WHERE id=?1", [missing])
        .unwrap();
    assert_eq!(send(&pc), 1);
    assert_eq!(project("Stale"), Some(memory));
    assert_eq!(project("Missing"), None);
    assert_eq!(dirty(&pc), Vec::<i64>::new());

    // The upgrade: this computer's store from before its chats were offered again.
    pc.conn
        .execute(
            "DELETE FROM app_kv WHERE key='sync.thread_project_keys'",
            [],
        )
        .unwrap();
    drop(pc);
    let pc = Store::open(&db).unwrap();
    assert_eq!(
        dirty(&pc),
        [stale, missing, current],
        "each chat this computer owns, never a copy"
    );
    assert_eq!(send(&pc), 2, "one op for each chat whose project changed");
    assert_eq!(
        project("Stale").as_deref(),
        Some("git:example.org/team/tool")
    );
    assert_eq!(
        project("Missing").as_deref(),
        Some("git:example.org/team/other")
    );
    assert_eq!(
        project("Current").as_deref(),
        Some("git:example.org/team/other")
    );
    drop(pc);
    let pc = Store::open(&db).unwrap();
    assert_eq!(dirty(&pc), Vec::<i64>::new(), "once per computer");
    assert_eq!(send(&pc), 0);

    // A stop before the mark is written leaves nothing marked; the next open does it all, and again is harmless.
    pc.conn
        .execute_batch(
            "DELETE FROM app_kv WHERE key='sync.thread_project_keys';
             CREATE TRIGGER stop_mark BEFORE INSERT ON app_kv WHEN NEW.key='sync.thread_project_keys'
             BEGIN SELECT RAISE(ABORT, 'stopped'); END;",
        )
        .unwrap();
    drop(pc);
    assert!(Store::open(&db).is_err());
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch("DROP TRIGGER stop_mark").unwrap();
    let marked: i64 = raw
        .query_row("SELECT count(*) FROM sync_threads_dirty", [], |r| r.get(0))
        .unwrap();
    assert_eq!(marked, 0);
    drop(raw);
    let pc = Store::open(&db).unwrap();
    assert_eq!(dirty(&pc), [stale, missing, current]);
    assert_eq!(send(&pc), 0);
}

/// A git checkout at `dir` whose origin is `url`.
fn checkout(dir: &std::path::Path, url: &str) {
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(
        dir.join(".git").join("config"),
        format!("[remote \"origin\"]\n\turl = {url}\n"),
    )
    .unwrap();
}

/// A thread started here on another computer's checkout travels as the repository that computer reported. Its folder
/// is a path there: here the same path is a clone of another repository, and with no report it is the path's hash.
#[test]
fn a_thread_started_on_another_computer_travels_as_the_repository_that_computer_reported() {
    let here = tempfile::tempdir().unwrap();
    checkout(here.path(), "https://github.com/else/other.git");
    let folder = here.path().to_string_lossy().into_owned();
    let pc = thread_store();
    let mac = thread_store();
    let place = |title: &str, repo: Option<&str>| {
        let t = pc
            .create_thread_as(title, "claude", None, "chat", Some(&folder))
            .unwrap();
        pc.set_kv(&format!("run_on:{t}"), "host-key").unwrap();
        pc.set_kv(
            &format!("run_on_folder:{t}"),
            &format!("host-key\t{folder}"),
        )
        .unwrap();
        if let Some(repo) = repo {
            pc.set_kv(&format!("run_on_repo:{t}"), repo).unwrap();
        }
        pc.add_message(t, "user", "text", "go").unwrap();
    };
    place("Reported", Some("git:github.com/acme/comet"));
    place("Unreported", None);
    sync(&pc, &mac);
    let project = |title: &str| {
        mac.thread_owner(titled(&mac, title))
            .unwrap()
            .expect("a copy names its owner")
            .project
    };
    assert_eq!(
        project("Reported").as_deref(),
        Some("git:github.com/acme/comet")
    );
    assert_eq!(project("Unreported"), Some(super::path_key(&folder)));
}

/// Deleting a thread takes its linked computer, folder and repository with it: SQLite can give the next thread its id.
#[test]
fn deleting_a_thread_forgets_where_it_ran() {
    let s = thread_store();
    let t = s.create_thread("Gone", "claude", None).unwrap();
    let keys = [
        format!("run_on:{t}"),
        format!("run_on_folder:{t}"),
        format!("run_on_repo:{t}"),
    ];
    for k in &keys {
        s.set_kv(k, "x").unwrap();
    }
    assert!(s.discard_thread(t).unwrap());
    for k in &keys {
        assert_eq!(s.kv(k).unwrap(), None, "{k} outlived its thread");
    }
}

#[test]
fn checkout_binding_round_trips_single_segment_origins() {
    let dir = tempfile::tempdir().unwrap();
    checkout(dir.path(), "ssh://git@git.example.org/Comet.git");
    let key = super::project_key(&dir.path().to_string_lossy());
    let reported = key.strip_prefix("git:").unwrap();
    assert_eq!(reported, "git.example.org/comet");
    assert_eq!(super::repo_identity(reported).as_deref(), Some(reported));
    for bad in ["comet", "/home/comet", "./comet", "../comet", "C:/comet"] {
        assert_eq!(super::repo_identity(bad), None, "{bad}");
    }
}

#[test]
fn checkout_binding_follows_remote_tasks_into_sync() {
    let here = tempfile::tempdir().unwrap();
    checkout(here.path(), "https://git.example.org/fork/comet.git");
    let folder = here.path().to_string_lossy();
    let pc = thread_store();
    let mac = thread_store();
    let repo = "git:git.example.org/team/comet";
    let t = pc
        .create_thread_on("Lead", "claude", "chat", Some(&folder), "host", Some(repo))
        .unwrap();
    pc.create_remote_task_on(
        "Child",
        "claude",
        t,
        Some(&folder),
        "go",
        "",
        Some("Mac"),
        None,
    )
    .unwrap();
    sync(&pc, &mac);
    for title in ["Lead", "Child"] {
        let owner = mac.thread_owner(titled(&mac, title)).unwrap().unwrap();
        assert_eq!(owner.project.as_deref(), Some(repo), "{title}");
    }
}

#[test]
fn shared_project_preferences_converge_in_log_order_and_keep_other_projects() {
    let a = thread_store();
    let b = thread_store();
    let save = |s: &Store, name: &str| {
        s.save_project_styles(&json!({"names":{"name:nova":name}}))
            .unwrap()
    };
    save(&a, "NOVA");
    save(&b, "Nova");
    b.save_project_styles(&json!({"names":{"git:github.com/team/lib":"Library"}}))
        .unwrap();
    sync(&b, &a);
    sync(&a, &b);
    assert_eq!(a.project_styles().unwrap(), b.project_styles().unwrap());
    a.settings_reset().unwrap();
    sync(&a, &b);
    assert_eq!(a.project_styles().unwrap(), b.project_styles().unwrap());
    save(&a, "Nova Studio");
    sync(&a, &b);
    assert_eq!(
        b.project_styles().unwrap(),
        json!({"names":{"name:nova":"Nova Studio","git:github.com/team/lib":"Library"}})
    );
}
