//! What was said in a meeting comes into the Inbox by itself, once it is written down.
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::Here, *},
    house::House,
};
use nova_host::Limits;
use nova_model::{
    brain::{AskBrain, DoFeed, DoTalk, Entry, GotBrain, How, Look, Met, Stand, Stream, Talk, Which},
    rooms::{May, See},
    *,
};
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

const MINUTE: Ms = 60_000;

/// As a program for that writes it: who said what, and when.
fn vtt(all: &[(Ms, &str, &str)]) -> String {
    let clock =
        |ms: Ms| format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1_000 % 60, ms % 1_000);
    let one = |(at, who, says): &(Ms, &str, &str)| {
        format!("{} --> {}\n<v {who}>{says}</v>\n\n", clock(*at), clock(at + 4_000))
    };
    format!("WEBVTT\n\n{}", all.iter().map(one).collect::<String>())
}

/// 41 minutes from the first word to the last.
fn harvest() -> String {
    vtt(&[
        (0, "Ada Byron", "Shall we begin with the plums?"),
        (12 * MINUTE, "Bo Ek", "They are ripe on Thursday, and the press is free."),
        (30 * MINUTE, "Cleo Marsh", "Then I order the boxes today."),
        (41 * MINUTE - 4_000, "Ada Byron", "Good. We meet at the gate at eight."),
    ])
}

struct Place {
    w: Window,
    asks: u64,
}

impl Place {
    async fn open(at: &Path, notes: &Path) -> Self {
        let mut it = Self { w: Window::open(at), asks: 900 };
        let does = DoFeed::Meetings(notes.display().to_string());
        it.asked(AskBrain::Feed { key: "meetings".into(), does }).await;
        it.asked(AskBrain::Now).await;
        it
    }

    async fn asked(&mut self, ask: AskBrain) -> GotBrain {
        self.asks += 1;
        let had = self.w.got.len();
        self.w.send(Up::Get { id: self.asks, get: Get::Inbox(ask) });
        self.w.until("the inbox", |w| w.got.len() > had).await;
        let Some(Got::Inbox(it)) = self.w.got.last() else { panic!("{:?}", self.w.got.last()) };
        it.clone()
    }

    async fn stream(&mut self, which: Which) -> Stream {
        let look = Look { which, count: 50, ..Look::default() };
        let GotBrain::Stream(it) = self.asked(AskBrain::Look(look)).await else { panic!("no stream") };
        it
    }

    async fn all(&mut self, which: Which) -> Vec<Talk> {
        self.stream(which).await.talks.into_iter().filter(|it| it.feed == "meetings").collect()
    }

    /// Nobody asks for a look: it comes by itself.
    async fn comes(&mut self, which: Which, is: impl Fn(&[Talk]) -> bool) -> Vec<Talk> {
        for _ in 0..400 {
            let all = self.all(which).await;
            if is(&all) {
                return all;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("never so: {:?}", self.all(which).await);
    }

    async fn does(&mut self, id: i64, does: DoTalk) {
        self.asked(AskBrain::Do { talks: vec![id], does, how: How::default() }).await;
    }

    async fn words(&mut self, id: i64) -> Vec<Entry> {
        let GotBrain::Talk { entries, .. } = self.asked(AskBrain::Talk(id)).await else { panic!("no talk") };
        entries
    }
}

/// Where a real one waits two minutes this one waits a part of that.
fn quick(folder: &Path) -> Here {
    waits(folder, 1_200)
}

fn waits(folder: &Path, ms: u64) -> Here {
    Here::with(folder, &[], Limits { mail: Duration::from_millis(ms), ..Limits::default() })
}

fn names(it: &Talk) -> Vec<&str> {
    it.met.as_ref().map_or(vec![], |it| it.who.iter().map(|it| &**it).collect())
}

#[tokio::test]
async fn a_meeting_that_was_written_down_is_new_until_somebody_opened_it_and_clear_deletes_nothing() {
    let (folder, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // What lay there long before the person named the folder is no news.
    fs::write(notes.path().join("Old.vtt"), vtt(&[(0, "Ada Byron", "This was said last week, before Nova.")])).unwrap();
    let last_week = SystemTime::now() - Duration::from_secs(5 * 24 * 3_600);
    let old = fs::File::options().write(true).open(notes.path().join("Old.vtt")).unwrap();
    old.set_modified(last_week).unwrap();
    drop(old);
    let _host = quick(folder.path());
    let mut s = Place::open(folder.path(), notes.path()).await;
    let old = s.all(Which::Open).await;
    assert_eq!(old.iter().map(|it| (&*it.title, it.stand)).collect::<Vec<_>>(), [("Old", Stand::Seen)]);

    fs::write(notes.path().join("The_harvest.vtt"), harvest()).unwrap();
    let all = s.comes(Which::Open, |all| all.len() == 2).await;
    let it = all.iter().find(|it| it.title == "The harvest").unwrap_or_else(|| panic!("{all:?}")).clone();
    assert_eq!((it.stand, it.many), (Stand::New, 4));
    let met = Met {
        who: ["Ada Byron", "Bo Ek", "Cleo Marsh"].map(String::from).to_vec(),
        long: Some(41 * MINUTE),
        broke: false,
    };
    assert_eq!(it.met.as_deref(), Some(&met));
    let place = s.stream(Which::Open).await.feeds.into_iter().find(|it| it.key == "meetings").unwrap();
    assert_eq!((place.open, place.new), (2, 1));

    s.does(it.id, DoTalk::Seen).await;
    assert_eq!(s.comes(Which::Open, |all| all.len() == 2).await[0].stand, Stand::Seen);
    s.does(it.id, DoTalk::Done).await;
    assert_eq!(s.all(Which::Open).await.len(), 1);
    // Its program writes a name better afterwards. That is no reason to bring it back.
    let mended = harvest().replace("Cleo Marsh", "Cleo Marsh-Ek");
    fs::write(notes.path().join("The_harvest.vtt"), mended).unwrap();
    let done = s.comes(Which::Done, |all| all.iter().any(|it| names(it).contains(&"Cleo Marsh-Ek"))).await;
    assert!(done.len() == 1 && done[0].id == it.id, "{done:?}");
    assert_eq!(s.all(Which::Open).await.len(), 1);
    assert_eq!(s.words(it.id).await.len(), 4, "and all of its words are there");
}

#[tokio::test]
async fn a_meeting_that_broke_off_stands_there_too_and_says_so() {
    let (folder, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let _host = quick(folder.path());
    let mut s = Place::open(folder.path(), notes.path()).await;
    let whole = harvest();
    // The computer was switched off in the middle of a line.
    fs::write(notes.path().join("Harvest.vtt"), &whole[..whole.find("order the boxes").unwrap()]).unwrap();
    let it = s.comes(Which::Open, |all| all.len() == 1).await.remove(0);
    let met = it.met.clone().unwrap_or_default();
    assert!(met.broke && it.stand == Stand::New, "{it:?}");
    assert_eq!(met.long, Some(30 * MINUTE + 4_000), "so far it came");
    assert!(s.words(it.id).await[2].text.starts_with("Then I"));
}

/// As long as it is written on the meeting goes on. It comes when it is over, whole and once.
#[tokio::test]
async fn a_meeting_that_still_goes_on_is_not_there_yet() {
    let (folder, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let _host = waits(folder.path(), 5_000);
    let mut s = Place::open(folder.path(), notes.path()).await;
    let file = notes.path().join("Live.vtt");
    let said = ["We begin.", "The plums are ripe.", "Who has the key?", "Bo has it.", "Then all is said."];
    for many in 1..=said.len() {
        let all: Vec<_> = said[..many].iter().enumerate().map(|(n, it)| (n as Ms * 100, "Ada Byron", *it)).collect();
        fs::write(&file, vtt(&all)).unwrap();
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(s.all(Which::Open).await, [], "after {many} of {}", said.len());
        }
    }
    let it = s.comes(Which::Open, |all| all.len() == 1).await.remove(0);
    assert!(s.words(it.id).await[0].text.ends_with("Then all is said."));
}

#[tokio::test]
async fn a_meeting_is_there_once_also_after_a_restart_with_another_name_and_in_two_kinds_of_file() {
    let (folder, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = |name: &str| notes.path().join(name);
    let host = quick(folder.path());
    let mut s = Place::open(folder.path(), notes.path()).await;
    fs::write(at("Recording 12.vtt"), harvest()).unwrap();
    let first = s.comes(Which::Open, |all| all.len() == 1).await.remove(0);
    s.does(first.id, DoTalk::Seen).await;
    drop((s, host));

    // While Nova does not run it gets its name, and its words lie beside it as plain text.
    fs::rename(at("Recording 12.vtt"), at("Harvest.vtt")).unwrap();
    let plain = "Ada Byron: Shall we begin with the plums?\nBo Ek: They are ripe on Thursday, and the press is free.\n\
        Cleo Marsh: Then I order the boxes today.\nAda Byron: Good. We meet at the gate at eight.\n";
    fs::write(at("Harvest.txt"), plain).unwrap();
    let _host = quick(folder.path());
    let mut s = Place::open(folder.path(), notes.path()).await;
    let all = s.comes(Which::Open, |all| all.iter().any(|it| it.title == "Harvest")).await;
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((all[0].id, all[0].stand), (first.id, Stand::Seen), "it is the one that was read");
    assert_eq!(all[0].met.as_ref().and_then(|it| it.long), Some(41 * MINUTE), "the one with the times counts");
    assert_eq!(s.words(first.id).await.len(), 4);
}

/// Some programs know one name only. Each meeting is there, and the one before keeps its words.
#[tokio::test]
async fn a_meeting_that_is_written_over_the_one_before_is_another_one() {
    let (folder, notes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let _host = quick(folder.path());
    let mut s = Place::open(folder.path(), notes.path()).await;
    let file = notes.path().join("Transcript.vtt");
    fs::write(&file, harvest()).unwrap();
    let first = s.comes(Which::Open, |all| all.len() == 1).await.remove(0);
    s.does(first.id, DoTalk::Done).await;
    // The name of the next one has the words of this one now.
    fs::rename(&file, notes.path().join("Harvest.vtt")).unwrap();
    let other = [
        (0, "Dan Oduya", "The till was open the whole night."),
        (9 * MINUTE, "Ada Byron", "Then we need another lock before Monday."),
    ];
    fs::write(&file, vtt(&other)).unwrap();
    let it = s.comes(Which::Open, |all| all.len() == 1).await.remove(0);
    assert_eq!((it.stand, it.many, names(&it)), (Stand::New, 2, vec!["Dan Oduya", "Ada Byron"]));
    let done = s.comes(Which::Done, |all| all.len() == 1).await.remove(0);
    assert_eq!((done.id, done.many), (first.id, 4));
    assert!(s.words(first.id).await[0].text.contains("plums"));
}

/// What another computer calls it, so that a window with both shows it once.
#[tokio::test]
async fn two_computers_with_the_same_folder_call_a_meeting_the_same() {
    let notes = tempfile::tempdir().unwrap();
    let mut said = vec![];
    for _ in 0..2 {
        let folder = tempfile::tempdir().unwrap();
        let _host = quick(folder.path());
        let mut s = Place::open(folder.path(), notes.path()).await;
        fs::write(notes.path().join("Harvest.vtt"), harvest()).unwrap();
        said.push(s.comes(Which::Open, |all| all.len() == 1).await.remove(0).same);
    }
    assert!(!said[0].is_empty() && said[0] == said[1], "{said:?}");
}

#[tokio::test]
async fn a_guest_sees_no_meeting() {
    let (house, mut owner) = House::new().await;
    let notes = tempfile::tempdir().unwrap();
    fs::write(notes.path().join("Harvest.vtt"), harvest()).unwrap();
    let does = DoFeed::Meetings(notes.path().display().to_string());
    owner.up(&Up::Get { id: 61, get: Get::Inbox(AskBrain::Feed { key: "meetings".into(), does }) });
    owner.up(&Up::Get { id: 62, get: Get::Inbox(AskBrain::Now) });
    let mut had = 0;
    while had < 2 {
        if let Down::Got { id: 61 | 62, got } = owner.hear().await.unwrap() {
            got.unwrap();
            had += 1;
        }
    }
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Dan").await;
    let look = AskBrain::Look(Look { count: 9, ..Look::default() });
    for (n, ask) in [look, AskBrain::Talk(1), AskBrain::Copy { had: 0 }].into_iter().enumerate() {
        guest.up(&Up::Get { id: 71 + n as u64, get: Get::Inbox(ask) });
        let got = loop {
            let down = guest.hear().await.unwrap();
            assert!(!format!("{down:?}").contains("plums"), "{down:?}");
            if let Down::Got { id, got } = down
                && id == 71 + n as u64
            {
                break got;
            }
        };
        assert_eq!(got.unwrap_err().code, NoCode::Forbidden);
    }
}
