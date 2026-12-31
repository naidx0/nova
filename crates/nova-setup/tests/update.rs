//! New versions from a server on this computer, with a key made for each test.

#![allow(clippy::unwrap_used)]

mod made;

use made::{hex, inside};
use nova_setup::{Entry, Home, List, No, PROGRAM, Places, Reply, SYSTEM, Source, Trial, Version, get, public, signed};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tempfile::TempDir;

/// What the server does wrong.
#[derive(Clone, Copy, Default, PartialEq)]
enum Wrong {
    #[default]
    Nothing,
    /// The list goes on and on.
    Endless,
    /// Every answer to a request for a file ends after this many bytes.
    Breaks(usize),
    /// Knows nothing of parts.
    Whole,
}

struct Try {
    home: Home,
    source: Source,
    key: [u8; 32],
    files: PathBuf,
    asked: Arc<Mutex<Vec<String>>>,
    _temp: TempDir,
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs()
}

/// A program of a few pieces.
fn program(says: &str) -> Vec<u8> {
    [(0..2_500_000u32).map(|i| (i % 251) as u8).collect(), Trial::note(says)].concat()
}

impl Try {
    /// Version 0.2 is installed.
    fn new(wrong: Wrong) -> Self {
        // SAFETY: every test of this file sets the same, and before it starts a thread.
        unsafe { std::env::set_var("NOVA_SETUP_TRY", std::env::temp_dir()) };
        let temp = TempDir::new().unwrap();
        let home = Home::new(Places::in_folder(temp.path().join("it")));
        let first = made::program(temp.path(), "first", &program("0.2.0"));
        home.bring(&first, Version(0, 2, 0)).unwrap();
        let files = temp.path().join("served");
        fs::create_dir(&files).unwrap();
        // New each time.
        let key: [u8; 32] = Sha256::digest(format!("{:?}{:?}", temp.path(), SystemTime::now())).into();
        let asked = Arc::default();
        let from = serve(files.clone(), wrong, Arc::clone(&asked));
        Self { home, source: Source { from, key: public(&key) }, key, files, asked, _temp: temp }
    }

    /// Gives what the server has of it.
    fn offer(&self, version: &str, change: impl FnOnce(&mut List)) -> Vec<u8> {
        self.offer_this(version, &program(version), change)
    }

    fn offer_this(&self, version: &str, program: &[u8], change: impl FnOnce(&mut List)) -> Vec<u8> {
        let bytes = made::served(self._temp.path(), program);
        let entry = Entry {
            system: SYSTEM.into(),
            name: format!("Nova-{version}.exe"),
            size: bytes.len() as u64,
            sha256: hex(&Sha256::digest(&bytes)),
        };
        fs::write(self.files.join(&entry.name), &bytes).unwrap();
        let mut list = List { version: version.into(), made: now(), files: vec![entry] };
        change(&mut list);
        let text = signed(&serde_json::to_vec(&list).unwrap(), &self.key);
        fs::write(self.files.join("latest.txt"), &text).unwrap();
        bytes
    }

    fn look(&self) -> Result<Option<Version>, No> {
        self.source.look(&self.home, &get, &|_| ())
    }

    fn unchanged(&self) {
        let now = self.home.now().unwrap();
        assert_eq!((now.now.unwrap().version, now.ready), (Version(0, 2, 0), None));
        assert_eq!(fs::read_dir(self.home.places.root.join("versions")).unwrap().count(), 1);
    }
}

fn serve(files: PathBuf, wrong: Wrong, asked: Arc<Mutex<Vec<String>>>) -> String {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let from = format!("http://{}/", door.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in door.incoming().flatten() {
            let mut to = stream.try_clone().unwrap();
            let lines: Vec<String> =
                BufReader::new(stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let Some(name) = lines.first().and_then(|l| l.split(' ').nth(1)) else { continue };
            asked.lock().unwrap().push(lines.join("\n"));
            if wrong == Wrong::Endless {
                let _ = to.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                while to.write_all(&[b'a'; 4096]).is_ok() {}
                continue;
            }
            let Ok(bytes) = fs::read(files.join(&name[1..])) else {
                let _ = to.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                continue;
            };
            let range = lines.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(String::from));
            let range = range.filter(|_| wrong != Wrong::Whole).and_then(|r| {
                let (a, b) = r.split_once('-')?;
                Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?.min(bytes.len() - 1)))
            });
            let (head, body) = match range {
                Some((a, b)) => {
                    (format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}", bytes.len()), &bytes[a..=b])
                }
                None => ("200 OK".into(), &bytes[..]),
            };
            let _ = write!(to, "HTTP/1.1 {head}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
            let most = if let Wrong::Breaks(most) = wrong
                && range.is_some()
            {
                most
            } else {
                usize::MAX
            };
            let _ = to.write_all(&body[..body.len().min(most)]);
        }
    });
    from
}

#[test]
fn switching_off_stops_even_the_next_piece_and_switching_back_resumes() {
    for after in [1, 3] {
        let t = Try::new(Wrong::Nothing);
        t.offer("0.3.0", |_| ());
        let count = Cell::new(0);
        let result = t.source.look(&t.home, &get, &|_| {
            count.set(count.get() + 1);
            if count.get() == after {
                t.home.look_or_not(false).unwrap()
            }
        });
        assert_eq!(result, Ok(None));
        assert!(t.home.now().unwrap().ready.is_none());
        assert_eq!(t.look(), Ok(None));
        assert_eq!(t.asked.lock().unwrap().len(), 1 + after);
        t.home.look_or_not(true).unwrap();
        assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
        assert_eq!(t.asked.lock().unwrap().len(), 5, "only the missing pieces");
    }
}

#[test]
fn switching_off_leaves_the_current_version_in_place_even_if_another_is_ready() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
    t.home.look_or_not(false).unwrap();
    let reopened = Home::new(t.home.places.clone());
    assert!(!reopened.take().unwrap());
    assert_eq!(reopened.now().unwrap().now.unwrap().version, Version(0, 2, 0));
    reopened.look_or_not(true).unwrap();
    assert!(reopened.take().unwrap());
    assert_eq!(reopened.now().unwrap().now.unwrap().version, Version(0, 3, 0));
}

#[test]
fn a_newer_one_is_fetched_in_pieces_and_waits_beside_the_one_that_runs() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    let pauses = Cell::new(0);
    let look = || t.source.look(&t.home, &get, &|_: Duration| pauses.set(pauses.get() + 1));
    assert_eq!(look(), Ok(Some(Version(0, 3, 0))));
    let it = t.home.now().unwrap();
    assert_eq!(it.now.unwrap().version, Version(0, 2, 0), "what runs stays");
    assert_eq!(fs::read(inside(&t.home.program(it.ready.unwrap()))).unwrap(), program("0.3.0"));
    assert_eq!(pauses.get(), 3, "slowly");
    assert_eq!(fs::read_dir(t.home.places.root.join("fetch")).unwrap().count(), 0);

    let asked = t.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 4);
    for request in &asked {
        let names: Vec<String> = request.lines().skip(1).map(|l| l.split(':').next().unwrap().to_lowercase()).collect();
        let known = ["host", "user-agent", "range", "connection", "accept", "accept-encoding"];
        assert!(names.iter().all(|n| known.contains(&&**n)), "nothing about the person: {request}");
    }
    // Asked again: it is there, and only the list is fetched.
    assert_eq!(look(), Ok(Some(Version(0, 3, 0))));
    assert_eq!(t.asked.lock().unwrap().len(), 5);

    assert!(t.home.take().unwrap());
    let it = t.home.now().unwrap();
    assert_eq!((it.now.unwrap().version, it.before.unwrap().version), (Version(0, 3, 0), Version(0, 2, 0)));
    assert_eq!(look(), Ok(None), "the newest is here");
}

/// It takes half a minute on Windows, so it happens while the old window is used, and stands in nobody's way.
#[test]
fn a_newer_one_gets_ready_before_it_is_offered_and_holds_up_nobody() {
    let t = Try::new(Wrong::Nothing);
    let (home, at) = (&t.home, t._temp.path());
    // SAFETY: only this test starts a program that reads it.
    unsafe { std::env::set_var("LITTLE_WAITS", at) };
    let little = fs::read(env!("CARGO_BIN_EXE_little-nova")).unwrap();
    t.offer_this("0.3.0", &[little, Trial::note("0.3.0")].concat(), |_| ());
    std::thread::scope(|s| {
        let look = s.spawn(|| t.look());
        while !at.join("began").exists() {
            assert!(!look.is_finished(), "it never got ready");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Whatever changes something here, as the start of a window does.
        let (say, taken) = std::sync::mpsc::channel();
        s.spawn(move || say.send(home.take().unwrap()));
        let taken = taken.recv_timeout(Duration::from_secs(20));
        // First this, or a fault would keep all of them waiting.
        fs::write(at.join("go"), "").unwrap();
        assert_eq!(taken, Ok(false), "a window had to wait, or it was offered before it was ready");
        assert_eq!(look.join().unwrap(), Ok(Some(Version(0, 3, 0))));
    });
    let it = t.home.now().unwrap().ready.unwrap();
    assert_eq!(fs::read_to_string(inside(&t.home.program(it)).with_extension("ready")).unwrap(), "all");
}

#[test]
fn after_a_break_it_goes_on_from_the_same_byte() {
    let t = Try::new(Wrong::Breaks(300_000));
    let bytes = t.offer("0.3.0", |_| ());
    let mut breaks = 0;
    let ready = loop {
        match t.look() {
            Err(No::Away(_)) => breaks += 1,
            done => break done,
        }
        assert!(breaks < 20);
    };
    assert_eq!(ready, Ok(Some(Version(0, 3, 0))));
    assert_eq!(breaks, bytes.len() / 300_000, "no byte came twice");
    assert_eq!(fs::read(inside(&t.home.program(t.home.now().unwrap().ready.unwrap()))).unwrap(), program("0.3.0"));
}

#[test]
fn a_server_that_knows_no_parts_works_too() {
    let t = Try::new(Wrong::Whole);
    t.offer("0.3.0", |_| ());
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
}

#[test]
fn what_is_not_right_is_refused_and_changes_nothing() {
    let refused = |t: &Try, no: No| {
        assert_eq!(t.look(), Err(no));
        t.unchanged();
    };
    // Another key.
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    let list = t.files.join("latest.txt");
    let good = fs::read(&list).unwrap();
    let end = good.iter().position(|b| *b == b'\n').unwrap();
    fs::write(&list, signed(&good[end + 1..], &[7; 32])).unwrap();
    refused(&t, No::Signature);
    // One other letter in a list that is signed.
    let mut other = good.clone();
    other[end + 15] ^= 1;
    fs::write(&list, other).unwrap();
    refused(&t, No::Signature);
    // None at all.
    fs::write(&list, &good[end + 1..]).unwrap();
    refused(&t, No::Signature);
    fs::write(&list, "").unwrap();
    refused(&t, No::Signature);
    // The control: the very same list, as it was.
    fs::write(&list, &good).unwrap();
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));

    // A file with one other byte, and one that is longer.
    let t = Try::new(Wrong::Nothing);
    let mut bytes = t.offer("0.3.0", |_| ());
    bytes[1_234_567] ^= 1;
    fs::write(t.files.join("Nova-0.3.0.exe"), &bytes).unwrap();
    refused(&t, No::Other);
    assert_eq!(fs::read_dir(t.home.places.root.join("fetch")).unwrap().count(), 0, "it is thrown away");

    t.offer("0.1.0", |_| ());
    refused(&t, No::Older(Version(0, 1, 0)));
    t.offer("0.3.0", |list| list.made = now() + 24 * 3600);
    refused(&t, No::Later);
    for name in ["../Nova.exe", "https://example.com/Nova.exe", "a/b", ""] {
        t.offer("0.3.0", |list| list.files[0].name = name.into());
        refused(&t, No::Garbled);
    }
    t.offer("0.3.0", |list| list.files[0].size = u64::MAX);
    refused(&t, No::Garbled);

    refused(&Try::new(Wrong::Endless), No::Endless);
}

/// An hour without a right list is nobody's news, and a day is.
#[test]
fn a_refusal_counts_from_the_first_one_and_a_right_list_ends_it() {
    let t = Try::new(Wrong::Nothing);
    fs::create_dir_all(&t.home.places.root).unwrap();
    let at = |hours: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(hours * 3600);
    assert_eq!([100, 101, 123, 124, 200].map(|it| t.home.refused(true, at(it))), [false, false, false, true, true]);
    assert!(!t.home.refused(false, at(201)));
    assert_eq!([202, 225, 226].map(|it| t.home.refused(true, at(it))), [false, false, true]);
    assert!(!t.home.refused(true, at(50)), "the clock was set back");
    assert!(t.home.refused(true, at(74)));
}

#[test]
fn it_says_which_version_comes_and_how_much_of_it_is_here() {
    let t = Try::new(Wrong::Nothing);
    let bytes = t.offer("0.3.0", |_| ());
    let heard = std::cell::RefCell::new(vec![]);
    let get = |url: &str, part: Option<(u64, u64)>| nova_setup::get(url, part);
    let came = t.source.watch(&t.home, &get, &|_| (), &|version, part| heard.borrow_mut().push((version, part)));
    assert_eq!(came, Ok(Some(Version(0, 3, 0))));
    let heard = heard.into_inner();
    assert_eq!(heard[0], (Version(0, 3, 0), 0));
    assert!(heard.is_sorted_by_key(|it| it.1) && heard.iter().all(|it| it.1 < 100), "{heard:?}");
    assert_eq!(heard.len() as u64, (bytes.len() as u64).div_ceil(1 << 20), "once for each piece");
}

#[test]
fn an_empty_place_answers_with_words() {
    let t = Try::new(Wrong::Nothing);
    let no = t.look().unwrap_err();
    assert_eq!(no.to_string(), "Could not look for a new Nova: the server says 404.");
    let gone = |_: &str, _: Option<(u64, u64)>| -> Result<Reply, String> { Err("nobody is there".into()) };
    assert_eq!(t.source.look(&t.home, &gone, &|_| ()).unwrap_err(), No::Away("nobody is there".into()));
}
<<<<<<< the-base

/// A program as large as real ones begin to be: twenty megabytes and a little.
fn large(says: &str) -> Vec<u8> {
    [(0..20_500_000u32).map(|i| (i % 251) as u8).collect(), Trial::note(says)].concat()
}

/// Each request costs three connections and a rest, whatever it brings. On a quick line that was nine tenths of the wait.
#[test]
fn on_a_quick_line_the_pieces_grow() {
    let t = Try::new(Wrong::Nothing);
    let bytes = t.offer_this("0.3.0", &large("0.3.0"), |_| ());
    let heard = std::cell::RefCell::new(vec![]);
    let came = t.source.watch(&t.home, &get, &|_| (), &|_, part| heard.borrow_mut().push(part));
    assert_eq!(came, Ok(Some(Version(0, 3, 0))));
    assert_eq!(fs::read(inside(&t.home.program(t.home.now().unwrap().ready.unwrap()))).unwrap(), large("0.3.0"));
    let asked = t.asked.lock().unwrap().len() - 1;
    assert!(asked <= 6, "{asked} requests for {} bytes", bytes.len());
    // How far it is is said as often as before.
    let heard = heard.into_inner();
    assert!(heard.is_sorted() && heard.iter().all(|it| *it < 100), "{heard:?}");
    assert_eq!(heard.len() as u64, (bytes.len() as u64).div_ceil(1 << 20));
}

/// A large piece is no reason to go on for long after the person said no, and nothing that came is lost.
#[test]
fn switching_off_stops_within_a_large_piece_too() {
    let t = Try::new(Wrong::Nothing);
    let bytes = t.offer_this("0.3.0", &large("0.3.0"), |_| ());
    let off = |_: Version, part: u8| {
        if part >= 40 {
            t.home.look_or_not(false).unwrap();
        }
    };
    assert_eq!(t.source.watch(&t.home, &get, &|_| (), &off), Ok(None));
    let part = fs::read_dir(t.home.places.root.join("fetch")).unwrap().next().unwrap().unwrap().path();
    let have = fs::read(part).unwrap();
    assert!(have.len() * 100 / bytes.len() < 50, "{} of {} came", have.len(), bytes.len());
    assert!(bytes.starts_with(&have));
    t.home.look_or_not(true).unwrap();
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
    assert!(t.asked.lock().unwrap().iter().any(|it| it.to_lowercase().contains(&format!("bytes={}-", have.len()))));
}

/// Others on the line get a turn after a large piece. On a slow line all are small, and it takes no longer than it did.
#[test]
fn the_rest_grows_with_a_large_piece_and_not_on_a_slow_line() {
    let t = Try::new(Wrong::Nothing);
    t.offer_this("0.3.0", &large("0.3.0"), |_| ());
    let large = std::cell::RefCell::new(vec![]);
    let slow = |url: &str, part: Option<(u64, u64)>| {
        if let Some((first, last)) = part {
            large.borrow_mut().push(last + 1 - first > 1 << 20);
            if first == 0 || last + 1 - first > 1 << 20 {
                std::thread::sleep(Duration::from_millis(1200));
            }
        }
        get(url, part)
    };
    let rests = std::cell::RefCell::new(vec![]);
    assert_eq!(t.source.look(&t.home, &slow, &|it| rests.borrow_mut().push(it)), Ok(Some(Version(0, 3, 0))));
    let (large, rests) = (large.into_inner(), rests.into_inner());
    assert!(large.contains(&true), "{large:?}");
    for (large, rest) in large.into_iter().zip(&rests) {
        let ms = rest.as_millis();
        assert!(if large { ms >= 600 } else { ms == 400 }, "{rests:?}");
    }
}

/// A request has a minute. A line that becomes slow within a large piece needs longer for it, and then small ones go on.
#[test]
fn a_line_that_becomes_slow_within_a_large_piece_goes_on_with_a_small_one() {
    // A look ends the next time it is so: then nobody is there.
    for (often, wants) in [(1, Ok(Some(Version(0, 3, 0)))), (2, Err(No::Away("the time is over".into())))] {
        let t = Try::new(Wrong::Nothing);
        let bytes = t.offer_this("0.3.0", &large("0.3.0"), |_| ());
        let asked = std::cell::RefCell::new(vec![]);
        let slow = |url: &str, part: Option<(u64, u64)>| {
            let mut reply = get(url, part)?;
            if let Some((first, last)) = part {
                asked.borrow_mut().push((first, last + 1 - first));
                let broke = asked.borrow().iter().filter(|it| it.1 > 1 << 20).count();
                if last + 1 - first > 1 << 20 && broke <= often {
                    reply.body = Box::new(reply.body.take(1_500_000).chain(Ends));
                }
            }
            Ok(reply)
        };
        assert_eq!(t.source.look(&t.home, &slow, &|_| ()), wants);
        let asked = asked.into_inner();
        let at = asked.iter().position(|it| it.1 > 1 << 20).unwrap();
        assert_eq!(asked[at + 1], (asked[at].0 + 1_500_000, 1 << 20), "from the same byte, and small: {asked:?}");
        if wants.is_ok() {
            let ready = t.home.program(t.home.now().unwrap().ready.unwrap());
            assert_eq!(fs::read(inside(&ready)).unwrap(), large("0.3.0"));
        } else {
            let part = fs::read_dir(t.home.places.root.join("fetch")).unwrap().next().unwrap().unwrap().path();
            assert!(bytes.starts_with(&fs::read(part).unwrap()), "what came is kept");
        }
    }
    // Where nothing comes at all nobody asks again.
    let t = Try::new(Wrong::Nothing);
    t.offer_this("0.3.0", &large("0.3.0"), |_| ());
    let asked = Cell::new(0);
    let gone = |url: &str, part: Option<(u64, u64)>| {
        let mut reply = get(url, part)?;
        asked.set(asked.get() + usize::from(part.is_some()));
        if part.is_some_and(|(first, last)| last + 1 - first > 1 << 20) {
            reply.body = Box::new(Ends);
        }
        Ok(reply)
    };
    assert_eq!(t.source.look(&t.home, &gone, &|_| ()), Err(No::Away("the time is over".into())));
    assert_eq!(asked.get(), 4, "three small ones, and the large one");
}

/// A line on which nothing more comes in time.
struct Ends;

impl Read for Ends {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::TimedOut, "the time is over"))
    }
}

/// A line that was gone for a second cost an hour: then Nova looked again.
#[test]
fn after_a_break_it_asks_again_soon_and_gives_up_when_nothing_more_comes() {
    let t = Try::new(Wrong::Breaks(300_000));
    t.offer("0.3.0", |_| ());
    let waits = std::cell::RefCell::new(vec![]);
    let pause = |it: Duration| waits.borrow_mut().push(it.as_millis());
    assert_eq!(t.source.watch(&t.home, &get, &pause, &|_, _| ()), Ok(Some(Version(0, 3, 0))));
    let breaks: Vec<_> = waits.take().into_iter().filter(|it| *it != 400).collect();
    assert!(breaks.len() > 5 && breaks.iter().all(|it| *it == 1000), "each time some of it came: {breaks:?}");

    // Now nothing comes any more, and then it is said.
    let t = Try::new(Wrong::Breaks(0));
    t.offer("0.3.0", |_| ());
    assert!(matches!(t.source.watch(&t.home, &get, &pause, &|_, _| ()), Err(No::Away(_))));
    assert_eq!(waits.take(), [1000, 2000, 4000, 8000, 16000, 32000]);
    // Nobody was there from the start: that is said at once.
    let gone = |_: &str, _: Option<(u64, u64)>| -> Result<Reply, String> { Err("nobody is there".into()) };
    assert_eq!(t.source.watch(&t.home, &gone, &pause, &|_, _| ()), Err(No::Away("nobody is there".into())));
    assert_eq!(waits.take(), [0; 0]);
}

/// Another version that came out meanwhile changed what `latest` is: the rest of the file was from that one, and all of it
/// was thrown away.
#[test]
fn the_file_comes_from_the_folder_of_its_own_version() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    let from = "https://example.com/it/releases/latest/download/";
    let own = "https://example.com/it/releases/download/v0.3.0/Nova-0.3.0.exe";
    let (asked, named) = (std::cell::RefCell::new(vec![]), Cell::new(false));
    let gives = |url: &str, part: Option<(u64, u64)>| {
        asked.borrow_mut().push(url.to_owned());
        if url == own && !named.get() {
            return Err("the server says 404".into());
        }
        get(&format!("{}{}", t.source.from, url.rsplit('/').next().unwrap()), part)
    };
    let source = Source { from: from.into(), key: t.source.key };
    // A release with another name than its version: then where the newest one lies.
    let off = |_| t.home.look_or_not(false).unwrap();
    assert_eq!(source.look(&t.home, &gives, &off), Ok(None));
    assert_eq!(asked.take()[1..], [own.to_owned(), format!("{from}Nova-0.3.0.exe")]);
    t.home.look_or_not(true).unwrap();
    named.set(true);
    assert_eq!(source.look(&t.home, &gives, &|_| ()), Ok(Some(Version(0, 3, 0))));
    let asked = asked.into_inner();
    assert_eq!(asked[0], format!("{from}latest.txt"));
    assert!(asked.len() > 1 && asked[1..].iter().all(|it| it == own), "{asked:?}");
}

/// The version that is installed in the tests of small files: half of it cannot be packed.
fn before() -> Vec<u8> {
    [made::noise(1_200_000, 1), vec![7; 800_000], Trial::note("0.2.0")].concat()
}

/// The one after it: some of it is different, and some of it lies elsewhere.
fn after() -> Vec<u8> {
    let mut it = before();
    it[100_000..101_000].copy_from_slice(&made::noise(1000, 2));
    it.splice(900_000..900_000, made::noise(64, 3));
    it.truncate(it.len() - Trial::note("0.2.0").len());
    [it, Trial::note("0.3.0")].concat()
}

const CHANGED: &str = "Nova-0.3.0-changed";
const PACKED: &str = "Nova-0.3.0-packed";
const RAW: &str = "Nova-0.3.0.exe";

impl Try {
    /// 0.2 is installed, and 0.3 is offered with its small files: what changed since the one that runs, and all of it, packed.
    fn small(change: impl FnOnce(&Self, &mut Vec<serde_json::Value>)) -> Self {
        let t = Self::new(Wrong::Nothing);
        let first = made::program(t._temp.path(), "small-first", &before());
        // Of the same version, and made later.
        fs::remove_dir_all(t.home.places.root.join("versions")).unwrap();
        fs::remove_file(t.home.places.root.join("now")).unwrap();
        t.home.bring(&first, Version(0, 2, 0)).unwrap();
        let raw = t.offer_this("0.3.0", &after(), |_| ());
        let id = t.home.now().unwrap().now.unwrap();
        let (at, none) = (t._temp.path().join("new"), t._temp.path().join("none"));
        fs::create_dir(&none).unwrap();
        let new = made::folder(&at, &after());
        let whole = made::whole(&new.join(PROGRAM));
        let one = |name: &str, from: Option<serde_json::Value>, bytes: Vec<u8>| {
            fs::write(t.files.join(name), &bytes).unwrap();
            serde_json::json!({"system": SYSTEM, "name": name, "size": bytes.len(), "sha256": hex(&Sha256::digest(&bytes)),
                "whole": whole, "from": from})
        };
        let patch = |from| made::small(from, &new, &t._temp.path().join("patch"));
        // As whoever publishes has it: the program and nothing else. Beside the installed one lie other files.
        let old = made::folder(&t._temp.path().join("old"), &before());
        let from = serde_json::json!({"version": id.to_string(), "whole": made::whole(&old.join(PROGRAM))});
        let mut small = vec![one(PACKED, None, patch(&none)), one(CHANGED, Some(from), patch(&old))];
        change(&t, &mut small);
        t.signs(&raw, &serde_json::json!(small));
        t
    }

    /// The list by hand, with what stands beside the raw files.
    fn signs(&self, raw: &[u8], small: &serde_json::Value) {
        let list = serde_json::json!({"version": "0.3.0", "made": now(), "small": small, "files": [
            {"system": SYSTEM, "name": RAW, "size": raw.len(), "sha256": hex(&Sha256::digest(raw))}]});
        fs::write(self.files.join("latest.txt"), signed(&serde_json::to_vec(&list).unwrap(), &self.key)).unwrap();
    }

    /// The names of the files that were asked for since the last time, each once for a row of requests.
    fn asked_for(&self) -> Vec<String> {
        let all = std::mem::take(&mut *self.asked.lock().unwrap());
        let mut names: Vec<_> = all.iter().map(|it| it.split(' ').nth(1).unwrap()[1..].to_owned()).collect();
        names.retain(|it| it != "latest.txt");
        names.dedup();
        names
    }

    /// 0.3 lies there whole, and nothing else that could be started.
    fn has_it(&self, why: &str) {
        let ready = self.home.now().unwrap().ready.unwrap_or_else(|| panic!("{why}: nothing is ready"));
        assert_eq!(ready.version, Version(0, 3, 0), "{why}");
        assert!(fs::read(inside(&self.home.program(ready))).unwrap() == after(), "{why}: it is another program");
        assert_eq!(fs::read_dir(self.home.places.root.join("versions")).unwrap().count(), 2, "{why}");
        assert_eq!(fs::read_dir(self.home.places.root.join("fetch")).unwrap().count(), 0, "{why}: something is left");
    }
}

/// How many bytes came with the files, and `cuts`: each answer about this file ends before the byte with that number.
struct Line<'a> {
    came: std::rc::Rc<Cell<u64>>,
    cuts: Vec<(&'a str, u64)>,
}

impl<'a> Line<'a> {
    fn new(cuts: &[(&'a str, u64)]) -> Self {
        Self { came: Default::default(), cuts: cuts.into() }
    }

    fn get(&self, url: &str, part: Option<(u64, u64)>) -> Result<Reply, String> {
        let mut reply = get(url, part)?;
        let name = url.rsplit('/').next().unwrap();
        if name == "latest.txt" {
            return Ok(reply);
        }
        if let Some((_, at)) = self.cuts.iter().find(|it| it.0 == name) {
            reply.body = Box::new(reply.body.take(at.saturating_sub(part.map_or(0, |it| it.0))));
        }
        struct Counts(Box<dyn Read>, std::rc::Rc<Cell<u64>>);
        impl Read for Counts {
            fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
                let n = self.0.read(to)?;
                self.1.set(self.1.get() + n as u64);
                Ok(n)
            }
        }
        reply.body = Box::new(Counts(reply.body, self.came.clone()));
        Ok(reply)
    }
}

/// A new version was 169 MB on Windows, each time, whatever had changed.
#[test]
fn only_what_changed_comes_when_the_list_has_it_for_the_version_that_is_here() {
    let t = Try::small(|_, _| ());
    let line = Line::new(&[]);
    assert_eq!(t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ()), Ok(Some(Version(0, 3, 0))));
    assert_eq!(t.asked_for(), [CHANGED]);
    assert!(line.came.get() < 20_000, "{} bytes came for some thousand that changed", line.came.get());
    t.has_it("what changed");
}

#[test]
fn who_has_another_version_gets_all_of_it_packed() {
    for other in ["0.1.9-01020304", "0.2.0-01020304"] {
        let t = Try::small(|_, small| small[1]["from"]["version"] = other.into());
        let line = Line::new(&[]);
        assert_eq!(t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ()), Ok(Some(Version(0, 3, 0))));
        assert_eq!(t.asked_for(), [PACKED], "{other}");
        assert!(line.came.get() < 1_300_000, "{} bytes came for what is 2 MB raw", line.came.get());
        t.has_it(other);
    }
}

/// One byte of it is another one.
fn rots(t: &Try, name: &str) {
    let file = t.files.join(name);
    let mut bytes = fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    fs::write(file, bytes).unwrap();
}

/// What breaks, and how.
type Breaks<'a> = &'a dyn Fn(&Try, &mut Vec<serde_json::Value>);

/// Each way in which a small file can fail, and what is asked for then. The person hears of none.
#[test]
fn when_a_small_file_fails_the_next_larger_one_brings_the_new_version() {
    let goes = |t: &Try, name: &str| fs::remove_file(t.files.join(name)).unwrap();
    // Signed as it is, and yet it makes nothing, or something else.
    fn instead(t: &Try, small: &mut serde_json::Value, bytes: &[u8]) {
        fs::write(t.files.join(small["name"].as_str().unwrap()), bytes).unwrap();
        small["size"] = bytes.len().into();
        small["sha256"] = hex(&Sha256::digest(bytes)).into();
    }
    #[allow(clippy::type_complexity)]
    let all: [(&str, &[(&str, u64)], Breaks, &[&str]); 10] = [
        ("no patch lies there", &[], &|t, _| goes(t, CHANGED), &[CHANGED, PACKED]),
        (
            "no small file lies there",
            &[],
            &|t, _| [CHANGED, PACKED].iter().for_each(|it| goes(t, it)),
            &[CHANGED, PACKED, RAW],
        ),
        ("the patch is not what was signed", &[], &|t, _| rots(t, CHANGED), &[CHANGED, PACKED]),
        // What it makes would be right. It is not opened to find that out.
        (
            "the patch is another than the list says",
            &[],
            &|_, small| small[1]["sha256"] = "00".repeat(32).into(),
            &[CHANGED, PACKED],
        ),
        ("both are not", &[], &|t, _| [CHANGED, PACKED].iter().for_each(|it| rots(t, it)), &[CHANGED, PACKED, RAW]),
        ("the patch never comes to its end", &[(CHANGED, 900)], &|_, _| (), &[CHANGED, PACKED]),
        ("no small file does", &[(CHANGED, 900), (PACKED, 700_000)], &|_, _| (), &[CHANGED, PACKED, RAW]),
        ("the patch is none", &[], &|t, small| instead(t, &mut small[1], b"nonsense"), &[CHANGED, PACKED]),
        (
            "the patch makes another program",
            &[],
            &|t, small| {
                let other = made::folder(&t._temp.path().join("other"), &before()[1000..]);
                let id = t.home.now().unwrap().now.unwrap();
                let bytes = made::small(t.home.program(id).parent().unwrap(), &other, &t._temp.path().join("wrong"));
                instead(t, &mut small[1], &bytes);
            },
            &[CHANGED, PACKED],
        ),
        ("a name that is an address", &[], &|_, small| small[1]["name"] = "../patch".into(), &[PACKED]),
    ];
    for (why, cuts, breaks, wants) in all {
        let t = Try::small(breaks);
        let line = Line::new(cuts);
        let waits = std::cell::RefCell::new(vec![]);
        let pause = |it: Duration| waits.borrow_mut().push(it.as_secs());
        let came = t.source.watch(&t.home, &|url, part| line.get(url, part), &pause, &|_, _| ());
        assert_eq!(came, Ok(Some(Version(0, 3, 0))), "{why}");
        assert_eq!(t.asked_for(), wants, "{why}");
        // Where a file does not come to its end all the waits are over first. Nothing else is waited for.
        let waited = 63 * cuts.len() as u64;
        assert_eq!(waits.take().iter().sum::<u64>(), waited, "{why}");
        t.has_it(why);
    }
}

/// A helper that signs it again, a file put into the app: what changed since the version that was published makes nothing of that
/// one, so nobody waits for it first.
#[test]
fn a_program_that_somebody_changed_takes_all_of_the_next_one_packed_at_once() {
    let another = |program: PathBuf| {
        let file = inside(&program);
        let mut bytes = fs::read(&file).unwrap();
        bytes[1_000_000] ^= 1;
        fs::write(file, bytes).unwrap();
    };
    let beside = |program: PathBuf| fs::write(program.join("Contents/more"), "of somebody else").unwrap();
    let all: &[(&str, &dyn Fn(PathBuf))] = &[("another byte", &another), ("one more file", &beside)];
    // Only on a Mac is it a folder.
    for (why, changes) in &all[..if cfg!(target_os = "macos") { 2 } else { 1 }] {
        let t = Try::small(|t, _| changes(t.home.program(t.home.now().unwrap().now.unwrap())));
        assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))), "{why}");
        assert_eq!(t.asked_for(), [PACKED], "{why}");
        t.has_it(why);
    }
}

/// What a start clears away: all that an update left behind when it broke off, but for the start of a file that goes on.
#[test]
fn what_broke_off_is_gone_after_the_next_start() {
    let t = Try::small(|_, _| ());
    let fetch = t.home.places.root.join("fetch");
    let left = || {
        let all = fs::read_dir(&fetch).map(|it| it.map(|it| it.unwrap().file_name().into_string().unwrap()).collect());
        all.unwrap_or_else(|_| vec![])
    };
    let starts = || t.home.shown(&inside(&t.home.program(t.home.now().unwrap().now.unwrap()))).unwrap();
    let line = Line::new(&[(CHANGED, 900)]);
    assert!(matches!(t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ()), Err(No::Away(_))));
    let begun: Vec<String> = left();
    assert_eq!(begun.len(), 1);
    // It ended while it made the program.
    let half = fetch.join(&begun[0]).with_extension("open");
    fs::create_dir(&half).unwrap();
    fs::write(half.join("half"), "of it").unwrap();
    let mut folder = fs::OpenOptions::new();
    #[cfg(unix)]
    folder.read(true);
    // The right to write its times, and that it may be a folder.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        std::os::windows::fs::OpenOptionsExt::access_mode(&mut folder, 0x100),
        0x0200_0000,
    );
    folder.open(&half).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
    fs::write(t.home.places.root.join("versions/comes"), "half").unwrap();
    starts();
    assert_eq!(left(), begun, "only what goes on");
    assert!(!t.home.places.root.join("versions/comes").exists());
    // Nobody wants the rest of it.
    t.home.look_or_not(false).unwrap();
    starts();
    assert_eq!(left(), [""; 0]);
    t.home.look_or_not(true).unwrap();
    // The person brought the new one by hand meanwhile.
    let _ = t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ());
    assert_eq!(left().len(), 1);
    let new = made::program(t._temp.path(), "by-hand", &after());
    t.home.bring(&new, Version(0, 3, 0)).unwrap();
    assert_eq!(t.look(), Ok(None));
    assert_eq!(left(), [""; 0]);
}

/// A line that breaks says nothing against the small file: it goes on from the same byte, also an hour later.
#[test]
fn a_break_in_a_small_file_is_no_reason_for_a_larger_one() {
    let t = Try::small(|_, _| ());
    let gone = Cell::new(false);
    let line = Line::new(&[(CHANGED, 900)]);
    let breaks = |url: &str, part: Option<(u64, u64)>| {
        if gone.get() {
            return Err("nobody is there".into());
        }
        gone.set(url.ends_with(CHANGED));
        line.get(url, part)
    };
    assert!(matches!(t.source.watch(&t.home, &breaks, &|_| (), &|_, _| ()), Err(No::Away(_))));
    assert_eq!((t.asked_for(), line.came.get()), (vec![CHANGED.into()], 900));
    let line = Line::new(&[]);
    assert_eq!(t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ()), Ok(Some(Version(0, 3, 0))));
    let size = fs::metadata(t.files.join(CHANGED)).unwrap().len();
    assert_eq!((t.asked_for(), line.came.get()), (vec![CHANGED.into()], size - 900), "no byte came twice");
    t.has_it("after a break");
}

/// Else each look would begin with the small file that does not work, and throw away what came of the larger one.
#[test]
fn what_is_begun_of_a_larger_file_goes_on_there() {
    let t = Try::small(|t, _| rots(t, CHANGED));
    let line = Line::new(&[(PACKED, 700_000)]);
    let once = |line: &Line| t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ());
    assert!(matches!(once(&line), Err(No::Away(_))));
    assert_eq!(t.asked_for(), [CHANGED, PACKED]);
    let line = Line::new(&[]);
    assert_eq!(once(&line), Ok(Some(Version(0, 3, 0))));
    let size = fs::metadata(t.files.join(PACKED)).unwrap().len();
    assert_eq!((t.asked_for(), line.came.get()), (vec![PACKED.into()], size - 700_000));
    t.has_it("the packed one");
}

/// A list of a later Nova may say more of its small files than this one understands.
#[test]
fn small_files_that_it_does_not_understand_are_passed_over() {
    let whole = |t: &Try| fs::read(t.files.join(RAW)).unwrap();
    for small in
        [serde_json::json!({"in": "another way"}), serde_json::json!([7, {"system": SYSTEM}]), serde_json::Value::Null]
    {
        let t = Try::small(|_, _| ());
        t.signs(&whole(&t), &small);
        assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))), "{small}");
        assert_eq!(t.asked_for(), [RAW], "{small}");
        t.has_it("the raw one");
    }
}

/// Something on the way takes the range away, and each request ends before all of the file came. Another length each time is no
/// step forward: 300 requests brought 299 MB of a file of 2.5 MB.
#[test]
fn a_server_without_parts_that_breaks_is_not_asked_for_ever() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    let (asked, came) = (Cell::new(0u64), Cell::new(0u64));
    let breaks = |url: &str, part: Option<(u64, u64)>| {
        if part.is_none() {
            return get(url, None);
        }
        asked.set(asked.get() + 1);
        assert!(asked.get() < 300, "asked 300 times, {} bytes came for a file of 2.5 MB", came.get());
        let long = 1_000_000 + asked.get() * 7919 % 1000;
        came.set(came.get() + long);
        Ok(Reply { part: false, body: Box::new(get(url, None)?.body.take(long)) })
    };
    assert!(matches!(t.source.watch(&t.home, &breaks, &|_| (), &|_, _| ()), Err(No::Away(_))));
}

/// The engine starts while a look of another program makes the new version.
#[test]
fn a_start_leaves_alone_what_is_being_made() {
    let t = Try::small(|_, _| ());
    let me = inside(&t.home.program(t.home.now().unwrap().now.unwrap()));
    let fetch = t.home.places.root.join("fetch");
    let home = t.home.clone();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                let open = fs::read_dir(&fetch).into_iter().flatten().flatten().any(|it| it.path().is_dir());
                if open {
                    home.shown(&me).unwrap();
                    return;
                }
            }
        });
        let came = t.look();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!((came, t.asked_for()), (Ok(Some(Version(0, 3, 0))), vec![CHANGED.to_owned()]));
    });
}

/// The files are away and the list is not: that is no reason for a larger one before all the waits are over.
#[test]
fn twenty_bad_seconds_do_not_cost_the_small_file() {
    let t = Try::small(|_, _| ());
    let clock = Cell::new(Duration::ZERO);
    let gets = |url: &str, part: Option<(u64, u64)>| {
        if part.is_some() && clock.get() < Duration::from_secs(20) {
            return Err("the server says 503".into());
        }
        get(url, part)
    };
    let pause = |it| clock.set(clock.get() + it);
    assert_eq!(t.source.watch(&t.home, &gets, &pause, &|_, _| ()), Ok(Some(Version(0, 3, 0))));
    assert_eq!(t.asked_for(), [CHANGED]);
}

/// Nothing came of any file, so none of them is begun.
#[test]
fn an_hour_after_a_bad_minute_the_small_file_is_asked_for() {
    let t = Try::small(|_, _| ());
    let gone = |url: &str, part: Option<(u64, u64)>| {
        if part.is_some() { Err("the server says 503".into()) } else { get(url, part) }
    };
    assert!(t.source.watch(&t.home, &gone, &|_| (), &|_, _| ()).is_err());
    t.asked_for();
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
    assert_eq!(t.asked_for(), [CHANGED]);
}

/// Nothing new, and no room for a folder that nobody needs.
#[test]
fn the_newest_needs_no_folder() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.2.0", |_| ());
    fs::write(t.home.places.root.join("fetch"), "").unwrap();
    assert_eq!(t.look(), Ok(None));
}

/// The power went after the program had its name and before anything said so.
#[test]
fn a_program_that_lies_in_its_place_already_is_not_fetched_again() {
    let t = Try::small(|_, _| ());
    let now = t.home.places.root.join("now");
    let before = fs::read(&now).unwrap();
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
    t.asked_for();
    fs::write(&now, &before).unwrap();
    assert!(t.home.now().unwrap().ready.is_none());
    assert_eq!(t.look(), Ok(Some(Version(0, 3, 0))));
    assert_eq!(t.asked_for(), [""; 0]);
    t.has_it("it was there");
}

/// Most of the small file is here, and then nobody answers for longer than all the waits. An hour later it goes on there.
#[test]
fn a_long_break_does_not_cost_what_came_of_a_small_file() {
    let t = Try::small(|_, _| ());
    let (gone, line) = (Cell::new(false), Line::new(&[(CHANGED, 900)]));
    let gets = |url: &str, part: Option<(u64, u64)>| {
        if part.is_some() && gone.replace(true) { Err("the server says 503".into()) } else { line.get(url, part) }
    };
    assert!(matches!(t.source.watch(&t.home, &gets, &|_| (), &|_, _| ()), Err(No::Away(_))));
    t.asked_for();
    let line = Line::new(&[]);
    assert_eq!(t.source.look(&t.home, &|url, part| line.get(url, part), &|_| ()), Ok(Some(Version(0, 3, 0))));
    let size = fs::metadata(t.files.join(CHANGED)).unwrap().len();
    assert_eq!((t.asked_for(), line.came.get()), (vec![CHANGED.into()], size - 900));
}
||||||| b5c282f18e
=======

#[test]
fn a_press_gets_it_where_updates_are_off_and_also_one_that_did_not_open() {
    let t = Try::new(Wrong::Nothing);
    t.offer("0.3.0", |_| ());
    t.home.look_or_not(false).unwrap();
    assert!(matches!(t.look(), Ok(None)));
    // It showed no window here once.
    let file = t.home.places.root.join("now");
    fs::write(&file, fs::read_to_string(&file).unwrap() + "bad 0.3.0-00000003\n").unwrap();
    t.home.look_or_not(true).unwrap();
    assert!(matches!(t.look(), Ok(None)), "it is not fetched again and again");
    t.home.look_or_not(false).unwrap();
    let pressed = t.home.clone().asked();
    assert!(matches!(t.source.look(&pressed, &get, &|_| ()), Ok(Some(Version(0, 3, 0)))));
    assert_eq!(t.home.now().unwrap().ready.unwrap().version, Version(0, 3, 0));
    assert!(!t.home.looks(), "the switch stays as it was");
}
>>>>>>> as-it-was
