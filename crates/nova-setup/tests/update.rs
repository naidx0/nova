//! New versions from a server on this computer, with a key made for each test.

#![allow(clippy::unwrap_used)]

mod made;

use made::inside;
use nova_setup::{Entry, Home, List, No, Places, Reply, SYSTEM, Source, Trial, Version, get, public, signed};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
    // SAFETY: only this test starts a program that reads it.
    unsafe { std::env::set_var("LITTLE_TAKES", "1500") };
    let little = fs::read(env!("CARGO_BIN_EXE_little-nova")).unwrap();
    t.offer_this("0.3.0", &[little, Trial::note("0.3.0")].concat(), |_| ());
    std::thread::scope(|s| {
        let look = s.spawn(|| t.look());
        let until = Instant::now() + Duration::from_secs(10);
        while fs::read_dir(t.home.places.root.join("versions")).unwrap().count() < 2 {
            assert!(Instant::now() < until, "it never came");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(300));
        // Whatever changes something here, as the start of a window does.
        let before = Instant::now();
        assert!(!t.home.take().unwrap(), "it was offered before it was ready");
        assert!(before.elapsed() < Duration::from_millis(700), "a window had to wait: {:?}", before.elapsed());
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
