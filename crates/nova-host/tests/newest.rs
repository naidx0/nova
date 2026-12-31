//! A computer brings itself to the newest Nova because its person said so at another one of theirs. What fetches and starts
//! it is a pretend one here: it says what the test wrote.
#![allow(clippy::unwrap_used)]

use crate::{desk, house};

use desk::*;
use nova_host::Within;
use nova_link::{Accepted, Ear, Later, Line, Local, Out, Road, Stands, Stream};
use nova_model::*;
use std::{fs, io, io::Write, path::Path, process::Command, sync::Arc, sync::Mutex, time::Duration};
use tokio::{sync::mpsc, time::timeout};

type Door = mpsc::Sender<Accepted>;

fn brings(folder: &Path, begins: bool) -> Command {
    let mut run = Command::new(env!("CARGO_BIN_EXE_nova-host"));
    run.arg("pretend-newest").arg(folder).arg(begins.to_string());
    run
}

fn start(folder: &Path) -> (Door, Within) {
    house::start_with(folder, Some(brings))
}

/// A line through the door for others. `thread`: a guest who was let into that one. `who`: the key of a device.
async fn far(door: &Door, thread: Option<ThingId>, who: Option<&str>) -> Box<dyn Stream> {
    let (near, far) = tokio::io::duplex(1 << 16);
    let one = Accepted { stream: Box::new(far), thread, who: who.map(Into::into), active: Box::new(|| true) };
    assert!(door.send(one).await.is_ok());
    Box::new(near)
}

fn opens(stream: Box<dyn Stream>) -> (Ear, Line) {
    let (ear, line, send) = nova_link::open(stream);
    tokio::spawn(send);
    (ear, line)
}

struct Asks {
    ear: Ear,
    line: Line,
}

impl Asks {
    /// Another computer of the person.
    async fn of(door: &Door, begins: bool) -> Self {
        let (ear, line) = opens(far(door, None, Some("mine")).await);
        let it = Self { ear, line };
        it.say(begins, false);
        it
    }

    fn say(&self, begins: bool, now: bool) {
        self.line.send(Out::words(&Newest { begins, now }).unwrap());
    }

    async fn hears(&mut self) -> HowNew {
        let it: HowFar = timeout(LONG_ENOUGH, self.ear.next()).await.expect("no answer").expect("the engine is gone");
        assert_eq!(it.host.version, env!("CARGO_PKG_VERSION"));
        it.far
    }

    async fn until(&mut self, what: impl Fn(&HowNew) -> bool) -> HowNew {
        loop {
            let far = self.hears().await;
            if what(&far) {
                return far;
            }
        }
    }
}

/// An engine that has just started has no door yet.
async fn here(folder: &Path) -> (Ear, Line) {
    let stream = timeout(LONG_ENOUGH, async {
        loop {
            if let Ok(stream) = Local::of(folder).unwrap().dial().await {
                return stream;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    opens(stream.await.expect("no engine"))
}

fn says(folder: &Path, line: &str) {
    let mut to = fs::OpenOptions::new().create(true).append(true).open(folder.join("newest")).unwrap();
    writeln!(to, "{line}").unwrap();
}

/// The next program that starts reads from the beginning.
fn anew(folder: &Path) {
    fs::remove_file(folder.join("newest")).unwrap();
}

fn starts(folder: &Path) -> String {
    fs::read_to_string(folder.join("newest-asked")).unwrap_or_default()
}

async fn started(folder: &Path, all: &str) {
    let there = async {
        while starts(folder) != all {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    assert!(timeout(LONG_ENOUGH, there).await.is_ok(), "{:?} and not {all:?}", starts(folder));
}

async fn works(at: &Path) -> (Window, ThingId) {
    let mut w = Window::open(at);
    let thing = w.thread().await;
    w.say(thing, "wait").await;
    w.until("it works", |w| matches!(w.thing(thing).mark, Mark::Working { .. })).await;
    (w, thing)
}

/// A window on this computer that knows the word, and all it hears of it.
struct Knows(Ear, Line);

impl Knows {
    async fn at(folder: &Path) -> Self {
        let (ear, line) = here(folder).await;
        line.send(Out::words(&Up::Hello { protocol: PROTOCOL, window: "window".into() }).unwrap());
        line.send(Out::words(&Up::Watch { since: None }).unwrap());
        let mut it = Self(ear, line);
        while !matches!(it.hears().await, Down::Rows { .. }) {}
        it
    }

    async fn hears(&mut self) -> Down {
        timeout(LONG_ENOUGH, self.0.next()).await.expect("nothing came").expect("the engine is gone")
    }

    async fn wanted(&mut self) {
        while self.hears().await != Down::ComesNewest {}
    }

    fn says(&self, far: HowNew) {
        self.1.send(Out::words(&Up::Newest(far)).unwrap());
    }
}

impl Drop for Knows {
    fn drop(&mut self) {
        self.1.end(None);
    }
}

/// The program of another version, for which this engine makes room. It is only compared.
fn other() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_nova-host"))
}

const NEXT: &str = "0.9.0";

fn getting(percent: u8) -> HowNew {
    HowNew::Getting { version: NEXT.into(), percent }
}

#[tokio::test]
async fn a_press_brings_it_once_and_everybody_who_asks_sees_how_far_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut one = Asks::of(&door, true).await;
    one.until(|it| *it == HowNew::Looks).await;
    says(at, r#"{"is":"getting","version":"0.9.0","percent":40}"#);
    one.until(|it| *it == getting(40)).await;
    // The line broke, and it is said again.
    drop(one);
    let mut again = Asks::of(&door, true).await;
    assert_eq!(again.hears().await, getting(40));
    let mut looks = Asks::of(&door, false).await;
    assert_eq!(looks.hears().await, getting(40));
    assert_eq!(starts(at), "true\n", "one is enough");
    says(at, r#"{"is":"newest"}"#);
    says(at, "end");
    for it in [&mut again, &mut looks] {
        it.until(|it| *it == HowNew::Newest).await;
    }
}

#[tokio::test]
async fn a_press_while_it_only_looks_how_far_it_is_is_not_lost() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut looks = Asks::of(&door, false).await;
    // Else whoever follows it from elsewhere takes it for one that is away.
    assert_eq!(looks.hears().await, HowNew::Looks, "it answers before its program has said a word");
    started(at, "false\n").await;
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"rests"}"#);
    says(at, "end");
    assert_eq!(press.hears().await, HowNew::Looks);
    started(at, "false\ntrue\n").await;
}

#[tokio::test]
async fn work_is_named_and_waited_for_until_the_person_says_finish_now() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let (w, thing) = works(at).await;
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"waits","version":"0.9.0"}"#);
    let far = press.until(|it| matches!(it, HowNew::Waits { .. })).await;
    let name = w.thing(thing).name.clone();
    assert_eq!(far, HowNew::Waits { version: NEXT.into(), sessions: vec![name], terminals: 0 });
    // The new version asks for room, as it does on every computer.
    let mut room = crate::leave::Asks::of(at, other()).await;
    assert!(matches!(room.hears().await, Stays::Until { threads: 1, .. }));
    press.say(false, true);
    room.until(Stays::Leaves).await;
    assert_eq!(press.hears().await, HowNew::Changes { version: NEXT.into() }, "its last word");
}

#[tokio::test]
async fn a_late_finish_now_is_not_kept_for_the_next_update() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"newest"}"#);
    says(at, "end");
    press.until(|it| *it == HowNew::Newest).await;
    press.say(false, true);
    let _w = works(at).await;
    let mut asks = crate::leave::Asks::of(at, other()).await;
    let heard = asks.hears().await;
    assert!(matches!(heard, Stays::Until { threads: 1, .. }), "{heard:?}");
}

/// Its last word is said, and its program is still on its way out.
#[tokio::test]
async fn a_finish_now_after_the_last_word_cuts_nothing_off() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let _w = works(at).await;
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"newest"}"#);
    press.until(|it| *it == HowNew::Newest).await;
    press.say(false, true);
    // It is read in the order it was said, so this answer comes after it.
    press.say(true, false);
    press.until(|it| *it == HowNew::Looks).await;
    let mut asks = crate::leave::Asks::of(at, other()).await;
    let heard = asks.hears().await;
    assert!(matches!(heard, Stays::Until { threads: 1, .. }), "{heard:?}");
}

#[tokio::test]
async fn one_that_breaks_off_says_so_and_another_press_begins_anew() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"getting","version":"0.9.0","percent":40}"#);
    says(at, "end");
    press.until(|it| matches!(it, HowNew::Refused { .. })).await;
    anew(at);
    press.say(true, false);
    press.until(|it| *it == HowNew::Looks).await;
    started(at, "true\ntrue\n").await;
    says(at, r#"{"is":"no_room"}"#);
    press.until(|it| *it == HowNew::NoRoom).await;
    // Pressed again before the program of the last try has gone, and by somebody who heard nothing of it.
    assert_eq!(Asks::of(&door, true).await.hears().await, HowNew::Looks);
    assert_eq!(press.hears().await, HowNew::Looks);
    says(at, "end");
    started(at, "true\ntrue\ntrue\n").await;
}

/// The way to a computer whose engine can be gone.
#[derive(Clone, Default)]
struct To(Arc<Mutex<Option<Door>>>);

impl Road for To {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let door = self.0.lock().unwrap().clone().ok_or(io::ErrorKind::NotConnected)?;
            Ok(far(&door, None, Some("mine")).await)
        })
    }
}

/// The other side of it: the wish outlives the line and the engine that heard it.
#[tokio::test]
async fn who_asked_follows_it_through_the_change_to_the_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let to = To::default();
    let it = nova_link::follow(to.clone(), Newest::default());
    let mut stands = it.stands.clone();
    let mut until = async |what: &dyn Fn(&Stands) -> bool| {
        timeout(LONG_ENOUGH, stands.wait_for(what)).await.expect("in time").unwrap().clone()
    };
    until(&|it| *it == Stands::Away).await;
    // The program that only looks says how far it is, and ends.
    fs::write(at.join("newest"), "{\"is\":\"rests\"}\nend\n").unwrap();
    let (door, mut host) = start(at);
    *to.0.lock().unwrap() = Some(door);
    let is = |far: HowNew| move |it: &Stands| matches!(it, Stands::Says(it) if it.far == far);
    until(&is(HowNew::Rests)).await;
    anew(at);
    it.brings(false);
    until(&is(HowNew::Looks)).await;
    started(at, "false\ntrue\n").await;
    says(at, r#"{"is":"waits","version":"0.9.0"}"#);
    until(&|it| matches!(it, Stands::Says(it) if matches!(it.far, HowNew::Waits { .. }))).await;
    let mut room = crate::leave::Asks::of(at, other()).await;
    room.until(Stays::Leaves).await;
    says(at, "end");
    *to.0.lock().unwrap() = None;
    until(&is(HowNew::Changes { version: NEXT.into() })).await;
    host.end();
    anew(at);
    let (door, _host) = start(at);
    *to.0.lock().unwrap() = Some(door);
    until(&is(HowNew::Looks)).await;
    started(at, "false\ntrue\ntrue\n").await;
    says(at, r#"{"is":"newest"}"#);
    until(&is(HowNew::Newest)).await;
    says(at, "end");
}

/// The window that is open there does it, says how far it is, and the next one after a change goes on with it.
#[tokio::test]
async fn a_window_that_is_open_there_gets_it_and_says_how_far_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut window = Knows::at(at).await;
    window.says(HowNew::NoRoom);
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"opens","version":""}"#);
    says(at, "end");
    window.wanted().await;
    window.says(getting(7));
    assert_eq!(press.until(|it| *it != HowNew::Looks).await, getting(7), "nobody asked it before");
    window.says(HowNew::Opens { version: NEXT.into() });
    press.until(|it| matches!(it, HowNew::Opens { .. })).await;
    drop(window);
    let mut window = Knows::at(at).await;
    window.wanted().await;
    window.says(HowNew::Waits { version: NEXT.into(), sessions: vec![], terminals: 0 });
    press.until(|it| matches!(it, HowNew::Waits { .. })).await;
    window.says(HowNew::Newest);
    press.until(|it| *it == HowNew::Newest).await;
    // It is over, so the next window hears nothing of it, and what one says of it is no news.
    let mut last = Knows::at(at).await;
    last.says(HowNew::Away);
    last.1.send(Out::words(&Up::Get { id: 1, get: Get::Agents }).unwrap());
    loop {
        match last.hears().await {
            Down::ComesNewest => panic!("it was told again"),
            Down::Got { id: 1, .. } => break,
            _ => {}
        }
    }
    assert_eq!(starts(at), "true\n");
}

#[tokio::test]
async fn when_that_window_is_closed_it_goes_on_without_one() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let mut window = Knows::at(at).await;
    let mut press = Asks::of(&door, true).await;
    says(at, r#"{"is":"opens","version":""}"#);
    says(at, "end");
    window.wanted().await;
    window.says(getting(7));
    press.until(|it| *it == getting(7)).await;
    anew(at);
    drop(window);
    started(at, "true\ntrue\n").await;
    says(at, r#"{"is":"newest"}"#);
    says(at, "end");
    press.until(|it| *it == HowNew::Newest).await;
}

#[tokio::test]
async fn two_that_no_longer_understand_each_other_still_get_to_the_same_version() {
    let folder = tempfile::tempdir().unwrap();
    let (door, _host) = start(folder.path());
    let (mut ear, line) = opens(far(&door, None, Some("mine")).await);
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL + 1, window: "newer".into() }).unwrap());
    let heard = timeout(LONG_ENOUGH, ear.next::<Down>()).await.unwrap().unwrap();
    assert!(matches!(heard, Down::Bye { .. }));
    let mut press = Asks::of(&door, true).await;
    press.until(|it| *it == HowNew::Looks).await;
}

/// Another computer of the person may. A guest of one session, a phone and a program on this computer, as an agent is one,
/// get no answer, and nothing begins.
#[tokio::test]
async fn only_another_computer_of_the_person_is_heard() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let (door, _host) = start(at);
    let (mut ear, line) = opens(far(&door, None, Some("phone")).await);
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL, window: TAB.into() }).unwrap());
    assert!(matches!(timeout(LONG_ENOUGH, ear.next::<Down>()).await.unwrap().unwrap(), Down::Welcome { .. }));
    let all = [
        ("a guest", opens(far(&door, Some(ThingId::new()), Some("guest")).await)),
        ("a phone", opens(far(&door, None, Some("phone")).await)),
        ("one without a key", opens(far(&door, None, None).await)),
        ("a program here", here(at).await),
    ];
    for (who, (mut ear, line)) in all {
        line.send(Out::words(&Newest { begins: true, now: true }).unwrap());
        assert!(timeout(LONG_ENOUGH, ear.next::<HowFar>()).await.unwrap().is_err(), "{who} was heard");
    }
    assert_eq!(starts(at), "");
    let mut own = Asks::of(&door, true).await;
    assert_eq!(own.hears().await, HowNew::Looks);
    started(at, "true\n").await;
}

#[tokio::test]
async fn one_that_does_not_update_itself_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let (door, _host) = house::start(folder.path());
    let mut press = Asks::of(&door, true).await;
    assert_eq!(press.hears().await, HowNew::Cannot);
}
