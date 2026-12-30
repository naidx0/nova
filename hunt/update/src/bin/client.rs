//! Looks for a new version once, as the window does, and says what it took: `client <way> <address> <key> <folder>`.
//!   today    Nova's own code as it is
//!   norest   the same without the rest between two pieces
//!   polite   the same with a rest as long as the piece before it took, as the background could have
//!   again    the same, and where the line broke it asks again at once, at most every second
//!   stream   one request for all that is missing, not written twice, nothing held in memory
//!   gz       the same with the file `<name>.gz`, taken apart by Nova, both sums checked
//!   place    only what comes after the last byte: today's code with the file in place
//!   placed   the same, by the way of `stream`
//! The last ways are to learn the ceiling. They are not a fix.
use flate2::read::MultiGzDecoder;
use nova_setup::{Entry, Home, List, No, Places, SYSTEM, Source, Version, bytes, get};
use rune_update::transport::{HttpRequest, Transport, UreqTransport};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant, SystemTime},
};

fn status(key: &str) -> u64 {
    let all = fs::read_to_string("/proc/self/status").unwrap() + &fs::read_to_string("/proc/self/io").unwrap();
    all.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse().ok()).unwrap()
}

struct Hashes<R>(R, Sha256);
impl<R: Read> Read for Hashes<R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(to)?;
        self.1.update(&to[..n]);
        Ok(n)
    }
}

/// One request from the first byte that is missing, and again after a break.
fn stream(url: &str, file: &Entry, part: &Path, breaks: &Cell<u32>) {
    let web = UreqTransport::new();
    loop {
        let have = fs::metadata(part).map_or(0, |m| m.len());
        if have >= file.size {
            return;
        }
        let headers = vec![("user-agent".into(), "nova".into()), ("range".into(), format!("bytes={have}-"))];
        let request = HttpRequest { url: url.into(), headers, timeout: Some(Duration::from_secs(3000)) };
        let mut to = OpenOptions::new().create(true).append(true).open(part).unwrap();
        if let Ok(reply) = web.get(&request) {
            assert_eq!(reply.status, 206);
            let _ = std::io::copy(&mut reply.body.take(file.size - have), &mut to);
        }
        if fs::metadata(part).unwrap().len() < file.size {
            breaks.set(breaks.get() + 1);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

/// Reads it once: what is written is what was counted.
fn placed(file: &Entry, whole: Option<&str>, part: &Path, to: &Path) {
    let comes = to.with_extension("comes");
    let mut from = Hashes(File::open(part).unwrap(), Sha256::new());
    let mut into = File::create(&comes).unwrap();
    let mut some = vec![0; 1 << 16];
    let mut sum = Sha256::new();
    {
        let mut read: Box<dyn Read> =
            if whole.is_some() { Box::new(MultiGzDecoder::new(&mut from)) } else { Box::new(&mut from) };
        loop {
            let n = read.read(&mut some).unwrap();
            if n == 0 {
                break;
            }
            sum.update(&some[..n]);
            into.write_all(&some[..n]).unwrap();
        }
    }
    std::io::copy(&mut from, &mut std::io::sink()).unwrap();
    assert_eq!(from.1.finalize()[..], bytes::<32>(&file.sha256).unwrap());
    if let Some(whole) = whole {
        assert_eq!(sum.finalize()[..], bytes::<32>(whole).unwrap());
    }
    into.sync_all().unwrap();
    fs::rename(comes, to).unwrap();
    fs::remove_file(part).unwrap();
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [way, from, key, folder] = &words[..] else { panic!("way, address, key, folder") };
    let folder = Path::new(folder);
    fs::create_dir_all(folder).unwrap();
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("NOVA_SETUP_TRY", folder) };
    let home = Home::new(Places::in_folder(folder.join("it")));
    let first = folder.join("first");
    fs::write(&first, "a Nova").unwrap();
    home.bring(&first, Version(0, 0, 1)).unwrap();
    let source = Source { from: from.clone(), key: bytes(key).unwrap() };
    let (tells, breaks, first_told) = (Cell::new(0), Cell::new(0), Cell::new(0.));
    let list = || -> List {
        let mut text = vec![];
        get(&format!("{from}latest.txt"), None).unwrap().body.read_to_end(&mut text).unwrap();
        source.list(&text, SystemTime::now()).unwrap()
    };
    let fetch = home.places.root.join("fetch");
    if way.starts_with("place") {
        // The very file, already there.
        let name = &list().files[0];
        fs::create_dir_all(&fetch).unwrap();
        fs::copy(std::env::var("FILE").unwrap(), fetch.join(&name.sha256)).unwrap();
    }
    let wrote = status("wchar:");
    let began = Instant::now();
    match &**way {
        "today" | "norest" | "polite" | "again" | "place" => loop {
            let ended = Cell::new(Instant::now());
            let pause = |it| {
                match &**way {
                    "norest" => {}
                    "polite" => std::thread::sleep(ended.get().elapsed()),
                    _ => std::thread::sleep(it),
                }
                ended.set(Instant::now());
            };
            let comes = |_, _| {
                if tells.replace(tells.get() + 1) == 1 {
                    first_told.set(began.elapsed().as_secs_f64());
                }
            };
            match source.watch(&home, &get, &pause, &comes) {
                Ok(it) => break assert!(it.is_some()),
                Err(No::Away(_)) if way == "again" => {
                    breaks.set(breaks.get() + 1);
                    std::thread::sleep(Duration::from_secs(1));
                }
                Err(no) => {
                    println!(r#"{{"no":"{no}","s":{:.2}}}"#, began.elapsed().as_secs_f64());
                    std::process::exit(3);
                }
            }
        },
        _ => {
            let mut list = list();
            let raw = list.files.iter().position(|it| it.system == SYSTEM).unwrap();
            let raw = list.files.swap_remove(raw);
            let packed = list.files.into_iter().find(|it| it.system == format!("{SYSTEM}-gz"));
            let (file, whole) =
                if way == "gz" { (packed.unwrap(), Some(&*raw.sha256)) } else { (raw_entry(&raw), None) };
            fs::create_dir_all(&fetch).unwrap();
            let part = fetch.join(&file.sha256);
            stream(&format!("{from}{}", file.name), &file, &part, &breaks);
            placed(&file, whole, &part, &home.places.root.join("versions/new"));
        }
    }
    println!(
        r#"{{"s":{:.2},"peak_mb":{:.1},"written_mb":{:.1},"tells":{},"breaks":{}}}"#,
        began.elapsed().as_secs_f64(),
        status("VmHWM:") as f64 / 1024.,
        (status("wchar:") - wrote) as f64 / 1e6,
        tells.get(),
        breaks.get(),
    );
}

fn raw_entry(it: &Entry) -> Entry {
    Entry { system: it.system.clone(), name: it.name.clone(), size: it.size, sha256: it.sha256.clone() }
}
