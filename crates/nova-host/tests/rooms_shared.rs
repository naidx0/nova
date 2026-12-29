//! What the owner puts into a room: exactly that, as it was, until they end it. Read from what comes over the road.
#![allow(clippy::unwrap_used)]

use crate::house;

use house::*;
use nova_model::{
    changes::Span,
    rooms::{DoRoom, May, See, Share, Shared, SharedIs},
    terminal::{Does, Size, Spot, TerminalDown, TerminalUp},
    *,
};
use std::{path::Path, process::Command, time::Duration};
use uuid::Uuid;

const SIZE: Size = Size { cols: 90, rows: 20 };

async fn put(owner: &mut Seat, thing: ThingId, what: Share) -> ItemId {
    let id = ItemId::new();
    owner.does(Act::Room(DoRoom::Share { thing, id, what })).await;
    id
}

fn card(seat: &Seat, id: ItemId) -> Option<Shared> {
    let item = seat.items().into_iter().find(|i| i.id == id)?;
    if let Body::Shared(it) = item.body { Some(it) } else { None }
}

async fn reads(seat: &mut Seat, thing: ThingId, id: ItemId) -> Result<String, No> {
    let ask = Uuid::now_v7().as_u128() as u64;
    seat.up(&Up::Get { id: ask, get: Get::Shared { thing, id } });
    loop {
        if let Down::Got { id, got } = seat.hear().await.unwrap()
            && id == ask
        {
            return got.map(|got| if let Got::Shared(text) = got { text } else { panic!("{got:?}") });
        }
    }
}

fn file(path: &Path) -> Share {
    Share::File { path: path.display().to_string() }
}

/// The rows of a terminal as this window has them now.
fn screen(seat: &Seat, thing: ThingId) -> String {
    let mut rows = std::collections::BTreeMap::new();
    for down in &seat.heard {
        if let Down::Terminal { thing: of, down: TerminalDown::Frame(frame) } = down
            && *of == thing
        {
            rows.extend(frame.rows.iter().map(|l| (l.n, l.row.text.to_string())));
        }
    }
    rows.into_values().collect::<Vec<_>>().join("\n")
}

fn frames(seat: &Seat) -> usize {
    seat.heard.iter().filter(|d| matches!(d, Down::Terminal { .. })).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_shared_as_it_was_and_with_those_who_were_there() {
    let (house, mut owner) = House::new().await;
    let path = house.work.path().join("prices.txt");
    std::fs::write(&path, "Coffee 3").unwrap();
    let alone = Act::Room(DoRoom::Share { thing: house.thread, id: ItemId::new(), what: file(&path) });
    assert!(matches!(owner.act(alone).await, Outcome::No(_)), "nobody is there to share it with");
    let (_, mut ben) = house.guest(&mut owner, May::Read, See::FromNow, "Ben").await;
    let id = put(&mut owner, house.thread, file(&path)).await;
    ben.until("the card", |s| card(s, id).is_some()).await;
    let it = card(&ben, id).unwrap();
    assert_eq!((it.is, &*it.name, it.open), (SharedIs::File, "prices.txt", true));
    std::fs::write(&path, "Coffee 4, and what I owe").unwrap();
    assert_eq!(reads(&mut ben, house.thread, id).await.unwrap(), "Coffee 3", "what it became was not chosen");
    assert!(!ben.all().contains(&*house.work.path().to_string_lossy()), "nor where it lies");

    // Whoever comes later was not meant.
    let (_, mut late) = house.guest(&mut owner, May::Ask, See::FromNow, "Late").await;
    assert_eq!(reads(&mut late, house.thread, id).await.unwrap_err().code, NoCode::Forbidden);
    assert!(!late.all().contains("prices"));

    owner.does(Act::Room(DoRoom::Unshare { thing: house.thread, id })).await;
    ben.until("it is over", |s| card(s, id).is_some_and(|it| !it.open)).await;
    let ended = reads(&mut ben, house.thread, id).await.unwrap_err();
    let never = reads(&mut ben, house.thread, ItemId::new()).await.unwrap_err();
    assert_eq!(ended, never);
    assert!(reads(&mut owner, house.thread, id).await.is_err(), "and no copy is kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_read_is_refused_with_the_reason() {
    let (house, mut owner) = House::new().await;
    let (_, _ben) = house.guest(&mut owner, May::Read, See::FromNow, "Ben").await;
    let at = |name: &str| house.work.path().join(name);
    std::fs::write(at("photo"), [0xff, 0xd8, 0xff]).unwrap();
    std::fs::write(at("long"), vec![b'a'; (1 << 20) + 1]).unwrap();
    let nova = owner.heard.iter().find_map(|d| if let Down::Welcome { nova, .. } = d { Some(*nova) } else { None });
    let all = [
        file(&at("photo")),
        file(&at("long")),
        file(&at("none")),
        file(house.work.path()),
        Share::Thing(nova.unwrap()),
    ];
    for what in all {
        let act = Act::Room(DoRoom::Share { thing: house.thread, id: ItemId::new(), what: what.clone() });
        assert!(matches!(owner.act(act).await, Outcome::No(_)), "{what:?}");
    }
    assert!(owner.room().unwrap().shared.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_a_thread_and_a_page_are_copies_and_end_when_nobody_is_there_any_more() {
    let (house, mut owner) = House::new().await;
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=n", "-c", "user.email=n@example.com"];
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(house.work.path())
                .args(who)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q"]);
    std::fs::write(house.work.path().join("refund.txt"), "one\n14 days\nthree\n").unwrap();
    git(&["add", "refund.txt"]);
    git(&["commit", "-qm", "First"]);
    std::fs::write(house.work.path().join("refund.txt"), "one\n30 days\nthree\n").unwrap();

    let (other, page) = (ThingId::new(), ThingId::new());
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    let kind = Kind::Thread { pick };
    owner.does(Act::Make { id: other, workspace: house.space, kind, name: Some("Weekly numbers".into()) }).await;
    owner.open(other);
    owner.does(say(other, "say All is well", How::Next)).await;
    owner.until_said("All is well").await;
    let kind = Kind::Page { url: "https://example.com/first".into(), profile: Profile::Mine };
    owner.does(Act::Make { id: page, workspace: house.space, kind, name: None }).await;

    let (ben_id, mut ben) = house.guest(&mut owner, May::Read, See::FromNow, "Ben").await;
    let change = put(&mut owner, house.thread, Share::Change { thing: house.thread, span: Span::Folder }).await;
    let thread = put(&mut owner, house.thread, Share::Thing(other)).await;
    let address = put(&mut owner, house.thread, Share::Thing(page)).await;
    let went = Act::Went { id: page, url: "https://example.com/private".into(), title: "Private".into() };
    owner.does(went).await;
    owner.does(say(other, "say Not for others", How::Next)).await;
    ben.until("three cards", |s| card(s, address).is_some()).await;
    let read = reads(&mut ben, house.thread, change).await.unwrap();
    assert!(read.contains("refund.txt +1 -1") && read.contains("-14 days\n+30 days\n"), "{read}");
    let read = reads(&mut ben, house.thread, thread).await.unwrap();
    assert!(read.contains("All is well") && !read.contains("Not for others"), "{read}");
    assert_eq!(reads(&mut ben, house.thread, address).await.unwrap(), "https://example.com/first");
    for private in [other.to_string(), page.to_string(), "Private".into(), "Not for others".into()] {
        assert!(!ben.all().contains(&private), "{private}");
    }
    owner.until("three of them", |s| s.room().is_some_and(|r| r.shared.len() == 3)).await;
    owner.does(Act::Room(DoRoom::End { guest: ben_id })).await;
    owner.until("nothing is shared", |s| s.room().is_some_and(|r| r.shared.is_empty())).await;
    let (_, mut next) = house.guest(&mut owner, May::Read, See::All, "Next").await;
    next.until("the card", |s| card(s, change).is_some_and(|it| !it.open)).await;
    assert!(reads(&mut next, house.thread, change).await.is_err());
}

/// Says that it has each frame, as a window does: without that no more come.
async fn sees(seat: &mut Seat, thing: ThingId, words: &str) {
    seat.up(&Up::Terminal { thing, up: TerminalUp::Seen { n: u64::MAX } });
    while !screen(seat, thing).contains(words) {
        if let Down::Terminal { down: TerminalDown::Frame(frame), .. } = seat.hear().await.unwrap() {
            seat.up(&Up::Terminal { thing, up: TerminalUp::Seen { n: frame.n } });
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_can_be_looked_at_and_nothing_else_until_it_is_ended() {
    let (house, mut owner) = House::new().await;
    let (terminal, private) = (ThingId::new(), ThingId::new());
    for id in [terminal, private] {
        let kind = Kind::Terminal { shell: None };
        owner.does(Act::Make { id, workspace: house.space, kind, name: None }).await;
    }
    owner.up(&Up::Terminal { thing: terminal, up: TerminalUp::Open { size: SIZE, front: true, pen: None } });
    owner.until("a screen", |s| frames(s) > 0).await;
    let run = owner
        .heard
        .iter()
        .find_map(|d| match d {
            Down::Terminal { down: TerminalDown::Frame(f), .. } => Some(f.run),
            _ => None,
        })
        .unwrap();
    let (pen, mut at) = (Uuid::now_v7(), 0);
    let mut types = |owner: &Seat, words: &str| {
        let bytes = format!("{words}\r").into_bytes();
        let before = at;
        at += bytes.len() as u64;
        owner.up(&Up::Terminal { thing: terminal, up: TerminalUp::Type { pen, run, at: before, bytes } });
    };
    let (_, mut ben) = house.guest(&mut owner, May::Ask, See::FromNow, "Ben").await;
    let open = |thing| Up::Terminal {
        thing,
        up: TerminalUp::Open { size: Size { cols: 20, rows: 5 }, front: true, pen: None },
    };
    ben.up(&open(terminal));
    ben.up(&open(private));
    let id = put(&mut owner, house.thread, Share::Thing(terminal)).await;
    let row = |s: &Seat| {
        let rows = s.heard.iter().flat_map(|d| if let Down::Rows { rows, .. } = d { &rows[..] } else { &[] });
        rows.filter(|r| matches!(r, Row::Thing(t) if t.id == terminal && t.from.is_none())).count() == 1
    };
    ben.until("the card, and the terminal", |s| card(s, id).is_some() && row(s)).await;
    assert_eq!(frames(&ben), 0, "asking before it was shared gave something");
    assert!(ben.all().contains(&terminal.to_string()) && !ben.all().contains(&private.to_string()));
    assert_eq!(card(&ben, id).unwrap().from, Some(terminal));

    ben.up(&open(terminal));
    ben.until("the screen", |s| frames(s) > 0).await;
    // Everything else that a window can say to a terminal.
    let bytes = b"echo by-the-guest\r".to_vec();
    let from = Spot::Row { era: 0, n: 0 };
    for up in [
        TerminalUp::Type { pen: Uuid::now_v7(), run, at: 0, bytes },
        TerminalUp::Size { size: Size { cols: 20, rows: 5 }, front: true },
        TerminalUp::Again { after: run },
        TerminalUp::Past { from, count: 100 },
        TerminalUp::Find { text: "e".into(), count: 100 },
    ] {
        ben.up(&Up::Terminal { thing: terminal, up });
    }
    types(&owner, "echo first-$((20+3))");
    sees(&mut ben, terminal, "first-23").await;
    for down in &ben.heard {
        if let Down::Terminal { down, .. } = down {
            let TerminalDown::Frame(frame) = down else { panic!("{down:?}") };
            assert_eq!((frame.size, frame.first, &frame.folder), (SIZE, frame.top, &None));
        }
    }
    assert!(!screen(&ben, terminal).contains("by-the-guest"));

    owner.does(Act::Room(DoRoom::Unshare { thing: house.thread, id })).await;
    ben.until("it is gone", |s| s.all().contains("\"gone\"")).await;
    let had = frames(&ben);
    types(&owner, "echo second-$((20+4))");
    sees(&mut owner, terminal, "second-24").await;
    ben.up(&open(terminal));
    tokio::time::sleep(Duration::from_millis(300)).await;
    owner.does(say(house.thread, "still here", How::Next)).await;
    ben.until_said("still here").await;
    assert_eq!(frames(&ben), had, "it went on");
    assert!(!ben.all().contains("second-24"));
}

/// Nova types a command of its own only for who sits at this computer: not for a guest, not for a phone, and not for the program
/// of an agent, which is on a line of this computer too and is no window.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_window_of_this_computer_lets_nova_run_a_command() {
    let (house, mut owner) = House::new().await;
    let terminal = ThingId::new();
    let kind = Kind::Terminal { shell: Some(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into()) };
    owner.does(Act::Make { id: terminal, workspace: house.space, kind, name: None }).await;
    let (_, guest) = house.guest(&mut owner, May::Write, See::All, "Ben").await;
    put(&mut owner, house.thread, Share::Thing(terminal)).await;
    let (near, far) = tokio::io::duplex(1 << 20);
    let door = nova_link::Accepted {
        stream: Box::new(far),
        thread: None,
        who: Some("phone-key".into()),
        active: Box::new(|| true),
    };
    assert!(house.door.send(door).await.is_ok());
    let phone = Seat::at_as(Box::new(near), "iPhone");
    let stream = nova_link::Road::dial(&nova_link::Local::of(house.folder.path()).unwrap()).await.unwrap();
    let (ear, line, send) = nova_link::open(stream);
    tokio::spawn(send);
    let agent = Seat { ear, line, heard: vec![] };
    agent.up(&Up::Hello { protocol: PROTOCOL, window: "agent".into() });
    let mut all = [("guest", guest), ("phone", phone), ("agent", agent), ("owner", owner)];
    for (name, seat) in &mut all {
        let file = house.folder.path().join(format!("by-{name}"));
        let command = format!("echo {name}> \"{}\"", file.display());
        // More than one line is more than one command.
        for command in [format!("{command}\r{command}"), command] {
            let id = Uuid::now_v7();
            let is_one = !command.contains('\r');
            seat.up(&Up::Get { id: 77, get: Get::Runs { thing: terminal, id, command } });
            seat.until("the answer", |s| s.heard.iter().any(|it| matches!(it, Down::Got { id: 77, .. }))).await;
            let taken = seat.heard.iter().any(|it| matches!(it, Down::Got { id: 77, got: Ok(Got::Runs) }));
            assert_eq!(taken, *name == "owner" && is_one, "{name}");
            seat.heard.retain(|it| !matches!(it, Down::Got { .. }));
            if *name == "owner" && is_one {
                let over = |it: &Down| matches!(it, Down::Does { id: of, is: Does::Over, .. } if *of == id);
                seat.until("that it is over", |s| s.heard.iter().any(over)).await;
            }
            let does = |it: &Down| matches!(it, Down::Does { .. });
            assert_eq!(seat.heard.iter().any(does), *name == "owner" && is_one, "{name}");
        }
        assert_eq!(file.exists(), *name == "owner", "{name}");
    }
}
