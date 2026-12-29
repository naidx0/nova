//! A file that lies on another computer. It is read over the line for as long as somebody looks at it, a piece after the
//! other, so that what has come stays when the line breaks. Nothing of it stays here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::{Duration, Instant};

use nova_desk::{Reach, View};
use nova_model::files::{self, FileKind};
use nova_model::{FilePiece, Get, Got as Answer, Ms, No, NoCode, ThingId, Up};

use super::read::{self, Got, Reading, SIDE};
use super::{Files, came, kind, path};
use crate::nova::{Nova, Post};

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 44;
/// How often it is asked whether somebody wrote it again.
const LOOKS: Duration = Duration::from_secs(2);
/// The largest file that comes from another computer.
const LARGE: u64 = 32 << 20;

#[derive(Default)]
pub struct Far {
    asked: u64,
    /// A press on a name in this talk, until its computer says which file that is.
    opens: Option<(u64, Opening)>,
    all: HashMap<ThingId, It>,
}

#[derive(Clone, Copy)]
struct Opening {
    from: ThingId,
    front: View,
    apart: Option<bool>,
}

#[derive(Default)]
struct It {
    /// The question that has no answer yet.
    waits: Option<u64>,
    is: (Ms, u64),
    bytes: Vec<u8>,
    /// As what it was shown last, or why it was not.
    shown: Option<(FileKind, (Ms, u64))>,
    no: Option<String>,
    lies: Option<Lies>,
}

/// The engine of the browser reads files only. It has this one until the tab goes.
struct Lies(PathBuf);

impl Drop for Lies {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap_or(&self.0));
    }
}

/// The name of the computer this lies on, when that is another one.
pub fn on(nova: &Nova, thing: ThingId) -> Option<&str> {
    nova.desk.computer_for(thing).filter(|_| !nova.desk.is_here(thing)).map(|it| it.name)
}

/// What a file needs of the disk while it is read. Each window has its own.
fn folder(data: &Path, small: bool, no: u32) -> PathBuf {
    data.join(match no {
        _ if small => "far-over".into(),
        ..=1 => "far".into(),
        _ => format!("far-{no}"),
    })
}

/// A window that was killed could not take away what lay there.
pub fn clear(data: &Path, small: bool, no: u32) {
    let _ = std::fs::remove_dir_all(folder(data, small, no));
}

/// Where the engine of the browser finds it.
pub fn lies(nova: &Nova, thing: ThingId) -> Option<String> {
    let it = nova.see::<Files>().far.all.get(&thing)?.lies.as_ref()?;
    Some(files::file_url(&it.0.to_string_lossy()))
}

fn ask(nova: &mut Nova, thing: ThingId, name: String, at: u64) -> Option<u64> {
    let road = nova.desk.road_of(thing)?;
    let computer = nova.desk.computer_at(road)?;
    if computer.room || computer.reach != Reach::Here || nova.desk.is_here(thing) {
        return None;
    }
    let road = road.to_owned();
    let far = &mut nova.my::<Files>().far;
    far.asked += 1;
    let id = MINE + far.asked;
    nova.ask_road(&road, Up::Get { id, get: Get::File { thing, name, at } });
    Some(id)
}

/// A press on a name in a talk. Only its computer knows which file that is, and whether it is there.
pub fn open(nova: &mut Nova, from: ThingId, name: String, alone: bool) {
    if nova.desk.computer_for(from).is_some_and(|it| it.room) {
        return nova.tell("Ask the owner to share this file in the room.");
    }
    match ask(nova, from, name, u64::MAX) {
        Some(id) => {
            let apart = nova.desk.in_a_tab().or(alone.then_some(true));
            let front = nova.desk.front();
            nova.my::<Files>().far.opens = Some((id, Opening { from, front, apart }));
        }
        None => {
            let name = on(nova, from).unwrap_or("The other computer").to_owned();
            nova.tell(format!("{name} is away, and this file lies there."));
        }
    }
}

/// Looks now and then for as long as somebody holds `alive`.
pub fn start(thing: ThingId, alive: Weak<()>, post: Post) {
    std::thread::spawn(move || {
        while alive.strong_count() > 0 {
            post.send(move |n| look(n, thing));
            std::thread::sleep(LOOKS);
        }
    });
}

fn look(nova: &mut Nova, thing: ThingId) {
    let there: Vec<_> = nova
        .see::<Files>()
        .far
        .all
        .keys()
        .copied()
        .filter(|it| nova.desk.thing(*it).is_some_and(|t| !t.settled))
        .collect();
    let far = &mut nova.my::<Files>().far;
    far.all.retain(|it, _| there.contains(it) || *it == thing);
    let it = far.all.entry(thing).or_default();
    if it.waits.is_none() {
        let at = it.bytes.len() as u64;
        goes_on(nova, thing, at);
    }
}

fn goes_on(nova: &mut Nova, thing: ThingId, at: u64) {
    let Some(name) = path(nova, thing).map(|it| it.to_string_lossy().into_owned()) else { return };
    let id = ask(nova, thing, name, at);
    if id.is_none() && nova.see::<Files>().far.all.get(&thing).is_some_and(|it| it.shown.is_none()) {
        let name = on(nova, thing).unwrap_or("The other computer").to_owned();
        not(nova, thing, format!("{name} is away. The file shows when that is back."));
    }
    if let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) {
        it.waits = id;
    }
}

/// Why there is no file. An engine from before this question calls it invalid.
fn why(nova: &Nova, thing: ThingId, got: Result<Answer, No>) -> String {
    match got {
        Err(no) if no.code != NoCode::Invalid => no.words,
        _ => format!("Update Nova on {} to open files from there.", on(nova, thing).unwrap_or("the other computer")),
    }
}

pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Answer, No>) {
    let far = &nova.see::<Files>().far;
    if let Some((_, Opening { from, front, apart })) = far.opens.filter(|it| it.0 == id) {
        if nova.desk.road_of(from) != Some(road) {
            return;
        }
        nova.my::<Files>().far.opens = None;
        return match got {
            Ok(Answer::File(it)) => {
                if nova.act(|d| d.file_arrived(from, &it.path, front, apart)) {
                    nova.focus_box();
                }
            }
            no if nova.desk.front() == front => nova.tell(why(nova, from, no)),
            _ => {}
        };
    }
    let Some((&thing, _)) = far.all.iter().find(|(_, it)| it.waits == Some(id)) else { return };
    if nova.desk.road_of(thing) != Some(road) {
        return;
    }
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    it.waits = None;
    match got {
        Ok(Answer::File(piece)) => takes(nova, thing, &piece),
        no => {
            it.shown = None;
            not(nova, thing, why(nova, thing, no));
        }
    }
}

fn takes(nova: &mut Nova, thing: ThingId, piece: &FilePiece) {
    // One that nobody looks at any more is not read to its end.
    let seen = nova.desk.tab().is_some_and(|tab| tab.panes().iter().any(|it| it.view.thing() == Some(thing)));
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    let is = (piece.written, piece.size);
    if piece.size > LARGE {
        return not(nova, thing, "This file has more than 32 MB. Open it on the computer it lies on.".into());
    }
    if it.is != is {
        // Somebody wrote it since the last piece.
        (it.is, it.bytes) = (is, vec![]);
    }
    let have = it.bytes.len() as u64;
    if piece.at == have {
        it.bytes.extend(nova_pages::bytes(&piece.piece));
    }
    let (now, all) = (it.bytes.len() as u64, piece.size);
    if now >= all {
        return show(nova, thing);
    }
    if seen && (now > have || piece.at != have) {
        if have == 0 && it.shown.is_none() && all > 1 << 20 {
            not(nova, thing, format!("{} MB on the way", (all >> 20).max(1)));
        }
        goes_on(nova, thing, now);
    }
}

/// Once for each state of it, and again when it is to be shown as something else.
pub fn show(nova: &mut Nova, thing: ThingId) {
    let Some(at) = path(nova, thing) else { return };
    let (kind, folder) = (kind(nova, thing, &at), folder(&nova.data, nova.small, nova.no).join(thing.to_string()));
    let post = nova.post();
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    if it.bytes.len() as u64 != it.is.1 || it.is == Default::default() || it.shown == Some((kind, it.is)) {
        return;
    }
    (it.shown, it.no) = (Some((kind, it.is)), None);
    let (began, bytes) = (Instant::now(), it.bytes.clone());
    std::thread::spawn(move || {
        // Its ending says how it is read.
        let name = Path::new("file").with_extension(at.extension().unwrap_or_default());
        let lies = Lies(folder.join(name));
        let wrote = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&lies.0, bytes));
        let got = wrote
            .map_err(|why| format!("The file cannot be shown: {why}"))
            .and_then(|()| read::read(&lies.0, kind, LARGE, SIDE));
        let keeps = matches!(got, Ok(Got::Page)).then_some(lies);
        post.send(move |n| {
            if let Some(it) = n.my::<Files>().far.all.get_mut(&thing) {
                // The same file: the one that goes must not take the new one with it.
                match (&it.lies, keeps) {
                    (Some(_), Some(new)) => std::mem::forget(new),
                    (_, new) => it.lies = new,
                }
            }
            let got = got.unwrap_or_else(Got::Not);
            came(n, thing, &at, kind, Reading { began, known: HashMap::new(), got });
        });
    });
}

/// Why there is nothing to see, said once.
fn not(nova: &mut Nova, thing: ThingId, why: String) {
    let Some(at) = path(nova, thing) else { return };
    let kind = kind(nova, thing, &at);
    let Some(it) = nova.my::<Files>().far.all.get_mut(&thing) else { return };
    if it.no.as_ref() != Some(&why) {
        it.no = Some(why.clone());
        came(nova, thing, &at, kind, Reading { began: Instant::now(), known: HashMap::new(), got: Got::Not(why) });
    }
}

#[cfg(test)]
mod tests {
    use nova_model::{Down, Host, HostId, Kind, PROTOCOL, Row, StartId, Thing, Workspace, WorkspaceId};

    use super::*;
    use crate::press::in_a_tab;
    use crate::tests::Screen;

    const SIZE: u64 = 25;
    const AT: &str = "/home/ada/shop/notes.md";

    fn hear(nova: &mut Nova, id: u64, got: Result<Answer, No>) {
        super::hear(nova, "other", id, got);
    }

    fn piece(at: u64, size: u64, written: Ms, piece: &str) -> Result<Answer, No> {
        Ok(Answer::File(FilePiece { path: AT.into(), written, size, at, piece: piece.into() }))
    }

    /// A session of another computer, and nobody at the end of that road but the test.
    fn far() -> (Screen, ThingId) {
        there(ThingId::new(), ThingId::new())
    }

    fn there(id: ThingId, nova: ThingId) -> (Screen, ThingId) {
        let mut s = Screen::new();
        let space = WorkspaceId::new();
        let host = Host {
            id: HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            version: "1".into(),
        };
        let workspace = if id == nova { WorkspaceId(Default::default()) } else { space };
        let thread = Thing { rev: 1, ..Thing::new(id, workspace, Kind::Thread { pick: None }, "Review".into(), 1) };
        let project = Workspace { rev: 1, ..Workspace::new(space, "Shop".into(), None, 1) };
        s.window.nova.act(|d| {
            d.link("other");
            d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova });
            d.hear("other", Down::Rows { rev: 1, rows: vec![Row::Workspace(project), Row::Thing(thread)], anew: true });
            // Its list is whole once the question behind it has an answer.
            let no = || No { code: NoCode::Missing, words: String::new() };
            (1..99).for_each(|id| d.hear("other", Down::Got { id, got: Err(no()) }));
            d.go(nova_desk::View::Thing(id));
        });
        s.run(48.0);
        (s, id)
    }

    /// The question that waits now for this file.
    fn waits(s: &Screen) -> Option<u64> {
        s.window.nova.see::<Files>().far.all.values().find_map(|it| it.waits)
    }

    #[test]
    fn a_file_of_another_computer_opens_as_one_and_says_where_it_lies() {
        let (mut s, talk) = far();
        assert!(super::super::open(&mut s.window.nova, talk, "notes.md", false));
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        s.until("it asks for what is in it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(0, SIZE, 7, "IyBUZWEKCkdyZWVuIA=="));
        // Only the rest is asked for.
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(13, SIZE, 7, "c2VsbHMgYmVzdC4K"));
        s.until("its words", |s| s.says(".file-room").contains("Green sells best."));
        assert!(s.says(".file-line").contains("on Studio"), "{}", s.says(".file-line"));
        assert!(s.all("[aria-label=\"Show in its folder\"]").is_empty());
        let left = std::fs::read_dir(s.window.nova.data.join("far")).map_or(0, |it| it.count());
        assert_eq!(left, 0, "something of it stays here");
        // Somebody writes it there.
        s.until("it is looked at again", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(SIZE, 7, 8, ""));
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, piece(0, 7, 8, "IyBNaWxrCg=="));
        s.until("the new words", |s| s.says(".file-room").contains("Milk") && !s.says(".file-room").contains("Tea"));
    }

    #[test]
    fn a_remote_nova_workbook_does_not_open_the_local_copy() {
        let id = ThingId::new();
        let (mut s, talk) = there(id, id);
        let local = s.folder().join("May totals.xlsx");
        std::fs::write(&local, b"Local copy").unwrap();
        let path = local.to_string_lossy().replace('\\', "/");
        assert!(super::super::open(&mut s.window.nova, talk, &path, false));
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        let book = |at, piece: &str| {
            Ok(Answer::File(FilePiece { path: path.clone(), written: 7, size: 5, at, piece: piece.into() }))
        };
        hear(&mut s.window.nova, id, book(u64::MAX, ""));
        let file = s.window.nova.here().unwrap();
        assert_ne!(file, talk);
        assert_eq!(s.window.nova.desk.road_of(file), Some("other"));
        s.until("it asks Studio for the workbook", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, book(0, "UEsDBAA="));
        s.until("the workbook", |s| !s.all(".file-not").is_empty());
        assert!(s.says(".file-line").contains("on Studio"));
        assert!(!s.text().contains("Local copy"));
        assert!(!s.says(".file-not").contains(super::super::PROGRAM));
        assert!(s.all("[aria-label='Show in its folder']").is_empty());
        assert!(s.window.nova.went.is_empty());
        s.still("workbook-on-studio");
    }

    #[test]
    fn a_remote_file_url_asks_its_own_host_even_if_the_path_exists_here() {
        let (mut s, talk) = far();
        let local = s.folder().join("orders.md");
        std::fs::write(&local, "Local copy").unwrap();
        let url = files::file_url(&local.to_string_lossy());
        crate::talk::follow(&mut s.window.nova, talk, &url);
        assert!(s.window.nova.see::<Files>().far.opens.is_some(), "only the remote host may resolve this path");
        assert_eq!(s.window.nova.here(), Some(talk));
        assert!(super::super::find(&s.window.nova, talk, &url).is_none());
    }

    #[test]
    fn an_invited_guest_cannot_open_a_local_file_with_a_room_link() {
        let (mut s, talk) = there(ThingId::new(), ThingId(Default::default()));
        assert!(s.window.nova.desk.computer_for(talk).unwrap().room);
        let local = s.folder().join("orders.md");
        std::fs::write(&local, "Local copy").unwrap();
        crate::talk::follow(&mut s.window.nova, talk, &files::file_url(&local.to_string_lossy()));
        assert_eq!(s.window.nova.here(), Some(talk));
        assert!(s.window.nova.see::<Files>().far.opens.is_none());
        assert!(s.window.nova.note().is_some_and(|it| it.contains("room")));
        s.run(300.0);
        assert!(s.all(".file-line").is_empty());
        assert!(s.window.nova.went.is_empty());
    }

    #[test]
    fn open_as_a_tab_still_means_a_tab_when_studio_answers() {
        let (mut s, talk) = far();
        let tabs = s.window.nova.desk.tabs().len();
        super::super::open(&mut s.window.nova, talk, "notes.md", true);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        let d = &s.window.nova.desk;
        assert_eq!((d.tabs().len(), d.tab().unwrap().panes().len()), (tabs + 1, 1));
        assert_eq!(d.road_of(d.front().thing().unwrap()), Some("other"));
    }

    #[test]
    fn a_late_file_opens_beside_its_talk_without_taking_the_new_tab() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().unwrap().id;
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        s.press("#new-tab");
        let now = s.window.nova.desk.front();
        assert_ne!(now.thing(), Some(talk));
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(s.window.nova.desk.front(), now);
        s.types("keep writing");
        assert_eq!(s.window.nova.desk.paper(now.thing().unwrap()).text, "keep writing");
        s.window.nova.act(|d| d.go_tab(was));
        assert_eq!(s.window.nova.desk.tab().unwrap().panes().len(), 2);
        assert_eq!(s.window.nova.desk.road_of(s.window.nova.here().unwrap()), Some("other"));
    }

    fn in_library(s: &mut Screen, talk: ThingId, path: &str) {
        let tab = s.window.nova.desk.tab().unwrap().id;
        s.window.nova.act(|d| {
            d.close_tab(tab);
            d.ask_library();
            let id = d
                .take()
                .into_iter()
                .find_map(|out| match out {
                    nova_desk::Out::Say { road, up: Up::Get { id, get: Get::Library } } if road == "other" => Some(id),
                    _ => None,
                })
                .unwrap();
            let it = nova_model::Piece {
                id: Default::default(),
                at: 1,
                thing: talk,
                item: nova_model::ItemId::new(),
                from: "Review".into(),
                is: nova_model::Made::File(files::file_url(path)),
                name: "notes.md".into(),
                line: String::new(),
                topics: vec![],
                project: None,
                wish: None,
                outside: None,
                own: true,
                better: false,
                before: vec![],
                on: None,
                changed: 1,
                gone: false,
            };
            d.hear("other", Down::Got { id, got: Ok(Answer::Library(vec![it])) });
        });
    }

    #[test]
    fn a_file_in_novas_library_can_come_from_a_talk_that_was_already_closed() {
        let (mut s, talk) = far();
        in_library(&mut s, talk, AT);
        s.press("#nova-tile");
        s.until("Nova", |s| !s.all("#nova-library").is_empty());
        s.press("#nova-library");
        s.until("the file in the library", |s| s.says(".piece-one").contains("notes.md"));
        s.press(".piece-one");
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        let d = &s.window.nova.desk;
        let file = d.front().thing().unwrap();
        assert_eq!(d.thing(file).unwrap().kind.file().as_deref(), Some(AT));
        assert_eq!(d.road_of(file), Some("other"));
    }

    #[test]
    fn a_file_in_the_library_without_its_remote_talk_never_falls_back_to_this_computer() {
        use stencil_ui::{Key, Modifiers};
        let (mut s, _) = far();
        let local = s.folder().join("notes.md");
        std::fs::write(&local, "Local copy").unwrap();
        in_library(&mut s, ThingId::new(), &local.to_string_lossy());
        s.window.nova.act(|d| d.go(View::Control));
        s.run(300.0);
        s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
        s.until("the file in the Inbox", |s| s.says(".piece-one").contains("notes.md"));
        assert!(s.window.nova.desk.is_here(s.window.nova.desk.nova().unwrap()));
        s.press(".piece-one");
        assert_eq!(s.window.nova.desk.front(), View::Control);
        assert!(s.window.nova.note().is_some());
        assert!(!s.window.nova.desk.things().any(|it| it.kind.file().is_some()));
        assert!(s.window.nova.went.is_empty());
    }

    #[test]
    fn a_late_file_never_reopens_a_closed_talk() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().unwrap().id;
        super::super::open(&mut s.window.nova, talk, "notes.md", true);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        s.window.nova.act(|d| d.close_tab(was));
        let state = |s: &Screen| (s.window.nova.desk.front(), s.window.nova.desk.tabs().len());
        let before = state(&s);
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!(state(&s), before);
        assert!(!s.window.nova.desk.things().any(|it| it.kind.file().is_some()));
    }

    #[test]
    fn only_the_computer_that_was_asked_can_supply_the_path_or_bytes() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        let answer = || Down::Got { id, got: piece(u64::MAX, SIZE, 7, "") };
        s.window.nova.hear("here", vec![answer()]);
        assert_eq!(s.window.nova.here(), Some(talk));
        s.window.nova.hear("other", vec![answer()]);
        s.until("it asks for the bytes", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        let answer = || Down::Got { id, got: piece(0, 7, 8, "IyBNaWxrCg==") };
        s.window.nova.hear("here", vec![answer()]);
        assert_eq!(waits(&s), Some(id));
        s.window.nova.hear("other", vec![answer()]);
        s.until("the right answer", |s| s.says(".file-room").contains("Milk"));
    }

    /// Its computer answers after the press, and what was held then still counts.
    #[test]
    fn one_that_was_opened_with_cmd_comes_in_a_tab_behind_when_its_computer_answers() {
        let (mut s, talk) = far();
        let was = s.window.nova.desk.tab().map(|it| it.id);
        let tabs = s.window.nova.desk.tabs().len();
        in_a_tab(&mut s.window.nova, Some(false), |n| _ = super::super::open(n, talk, "notes.md", false));
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        assert_eq!((s.window.nova.desk.tabs().len(), s.window.nova.desk.tab().map(|it| it.id)), (tabs + 1, was));
    }

    #[test]
    fn a_press_on_a_session_dials_its_computer_that_is_away_at_once() {
        use std::sync::mpsc;
        // Nobody answers, and nobody says no: without a press the next dial would be half a minute away.
        struct Hole(mpsc::Sender<()>);
        impl nova_link::Road for Hole {
            fn dial(&self) -> nova_link::Later<'_, std::io::Result<Box<dyn nova_link::Stream>>> {
                let _ = self.0.send(());
                if std::mem::take(&mut *FIRST.lock().unwrap()) {
                    return Box::pin(async { Err(std::io::ErrorKind::NotConnected.into()) });
                }
                Box::pin(std::future::pending())
            }
        }
        static FIRST: std::sync::Mutex<bool> = std::sync::Mutex::new(true);
        let wait = std::time::Duration::from_secs(5);
        let (mut s, talk) = far();
        s.window.nova.act(|d| d.go(nova_desk::View::Control));
        s.run(48.0);
        let (tx, dials) = mpsc::channel();
        s.window.nova.link("other", |hear| crate::engine::Talk::start(Hole(tx), hear));
        // The first one fails, which says that it is away, and the second hangs.
        for _ in 0..2 {
            dials.recv_timeout(wait).expect("it dials by itself");
        }
        assert!(dials.recv_timeout(wait / 20).is_err());
        s.window.nova.act(|d| d.go(nova_desk::View::Thing(talk)));
        s.run(48.0);
        dials.recv_timeout(wait).expect("the press dials anew");
    }

    #[test]
    fn one_that_is_not_there_or_whose_computer_is_away_says_so_and_opens_nothing() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "gone.md", false);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        let no = No { code: NoCode::Missing, words: "The file is not there any more.".into() };
        hear(&mut s.window.nova, id, Err(no));
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains("not there any more")));
        s.window.nova.act(|d| d.hear("other", Down::Bye { words: String::new() }));
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains("Studio is away")));
        s.run(48.0);
        assert!(s.all(".file-line").is_empty());
    }

    const UPDATE: &str = "Update Nova on Studio to open files from there.";

    /// What the engines from before this question say to it, word for word (`Get::Unknown` in nova-host).
    fn old() -> Result<Answer, No> {
        Err(No {
            code: NoCode::Invalid,
            words: "The Nova that does the work is too old for this. Update Nova on that computer.".into(),
        })
    }

    #[test]
    fn an_older_nova_there_is_to_be_updated() {
        let (mut s, talk) = far();
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, old());
        assert!(s.window.nova.note().is_some_and(|it| format!("{it:?}").contains(UPDATE)));
        // One that was open here before stands in its tab.
        super::super::open(&mut s.window.nova, talk, "notes.md", false);
        let id = s.window.nova.see::<Files>().far.opens.unwrap().0;
        hear(&mut s.window.nova, id, piece(u64::MAX, SIZE, 7, ""));
        s.until("it asks for what is in it", |s| waits(s).is_some());
        let id = waits(&s).unwrap();
        hear(&mut s.window.nova, id, old());
        s.until("why there is nothing", |s| s.says(".file-not").contains(UPDATE));
    }

    /// The end of a program that was killed takes nothing with it.
    #[test]
    fn what_a_killed_window_left_is_gone_when_one_opens() {
        let room = tempfile::tempdir().unwrap();
        for small in [false, true] {
            let left = folder(room.path(), small, 1).join("one/file.pdf");
            std::fs::create_dir_all(left.parent().unwrap()).unwrap();
            std::fs::write(&left, "%PDF").unwrap();
        }
        let there = |small| folder(room.path(), small, 1).exists();
        drop(Nova::alone(room.path().into(), true).unwrap());
        assert!(there(false) && !there(true), "the small window takes nothing from the large one");
        drop(Nova::alone(room.path().into(), false).unwrap());
        assert!(!there(false));
    }
}
