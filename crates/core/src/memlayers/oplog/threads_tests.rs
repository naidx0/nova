//! A person's threads on two computers (S10): what one computer does to a thread reads the same on the other. Messages
//! travelled before; a thread's own state did not ("renames stay local"), a Pilot's DM landed as a plain thread named
//! after the Pilot, and a channel as a plain chat.
use crate::store::Store;
use serde_json::json;

fn pilot(id: &str, name: &str) -> crate::teammates::Teammate {
    serde_json::from_value(json!({"id": id, "name": name, "agent": "codex"})).unwrap()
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
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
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
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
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
    let laptop = Store::memory_db().unwrap();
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
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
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
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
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

/// A thread that took a message from another computer moves up the list there, as it does where it was written.
#[test]
fn a_thread_that_took_a_message_from_the_other_computer_is_newer_there() {
    let pc = Store::memory_db().unwrap();
    let mac = Store::memory_db().unwrap();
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

/// A rename or a settle made here wakes the device sync (`on_mem_ops`), which logs it on its next pass and offers it:
/// without the nudge it would wait for the next note or network event.
#[test]
fn a_thread_changed_here_wakes_the_device_sync_and_is_offered_on_its_next_pass() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let mut s = Store::memory_db().unwrap();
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
