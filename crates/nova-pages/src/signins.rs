//! The sign-ins and the passwords that the person has in another browser of this Mac, for the one time that they press for
//! it. The browser's own files are read into memory and nowhere else, and no value is ever told: not in an error, not in a
//! log.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aes::Aes128;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
pub use nova_keys::No;
use nova_keys::opens_theirs;
use rusqlite::{Connection, MAIN_DB};
use sha2::Digest;
use zeroize::Zeroizing;

use crate::origin_of;
use crate::others::{Login, Other};
use crate::signs::Secret;

/// Nobody has more cookies or passwords than fit in this.
const LARGE: u64 = 256 << 20;
/// So often a file is read again that its browser wrote in that moment. It is done with it in some thousandths of a second.
const TRIES: usize = 40;
const AGAIN: Duration = Duration::from_millis(25);
/// From the first day of their clock to the first of ours, in seconds.
const THEIRS: i64 = 11_644_473_600;
/// From this form of the file on each value says for which host it is.
const SAYS_HOST: i64 = 24;

/// Why nothing came. Nothing is ever half there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The key did not come: the person's no, or the system's.
    Key(No),
    /// The key is not the one that this was sealed with.
    WrongKey,
    /// There is nothing, or it is in a form that Nova does not know.
    Strange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    None,
    Lax,
    Strict,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cookie {
    /// With a dot at its beginning it is for everything below that name too.
    pub host: String,
    pub path: String,
    pub name: String,
    pub value: Secret,
    /// In seconds since 1970. Nothing for one that goes with the browser.
    pub ends: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
    /// Nothing when the site did not say.
    pub same_site: Option<SameSite>,
}

/// Of a host, or of all below it.
pub fn site_at(host: &str) -> Option<String> {
    crate::site_of(&format!("https://{}", host.trim_start_matches('.')))
}

impl Cookie {
    pub fn named(&self) -> Named {
        [&self.host, &self.path, &self.name].map(String::from)
    }
}

/// One of the people who share a browser, by the name that they have in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    folder: PathBuf,
}

/// What one person of a browser has there.
#[derive(Default)]
pub struct SignIns {
    pub cookies: Vec<Cookie>,
    pub logins: Vec<Login>,
    /// Cookies that count only inside of another site: the engine takes none of those from outside.
    pub inside: usize,
    /// What did not open, or is in a form of its own.
    pub left: usize,
}

/// Host, path and name of a cookie, and never what is in it.
pub type Named = [String; 3];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Came {
    pub site: String,
    /// Where the sign-in counts, and its marks as `News::Signed` has them. None: nothing there says that one is signed in.
    pub address: String,
    pub marks: Vec<String>,
}

/// What Nova's own engine has of them now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Took {
    /// The sites of which something came.
    pub sites: Vec<Came>,
    /// All that came, so that it can be taken out again.
    pub cookies: Vec<Named>,
    /// What stood in the place of some of them. It comes back when they go.
    pub before: Vec<Cookie>,
    /// The sites where the person is signed in here already. Nothing changed there.
    pub kept: Vec<String>,
    /// So many the engine did not take, also not at the second time.
    pub missing: usize,
}

type Key = Zeroizing<[u8; 16]>;

impl Other {
    /// Asks the system for the key of this browser, which asks the person, and brings what it opens. Waits for them, so never
    /// where the window draws.
    pub fn sign_ins(&self, person: &Person, asks: bool) -> Result<SignIns, Why> {
        let (name, of) = self.key_name();
        let key = opens_theirs(name, of, asks).map_err(Why::Key)?;
        self.opened(person, &key)
    }

    fn key_name(&self) -> (&'static str, &'static str) {
        match self.name {
            "Arc" => ("Arc Safe Storage", "Arc"),
            "Edge" => ("Microsoft Edge Safe Storage", "Microsoft Edge"),
            "Brave" => ("Brave Safe Storage", "Brave"),
            _ => ("Chrome Safe Storage", "Chrome"),
        }
    }

    /// The people who have something in this browser, the one who used it last first. Their sign-ins are never mixed: those of
    /// two would push each other out.
    pub fn people(&self) -> Vec<Person> {
        let said = fs::read(self.folder.join("Local State")).ok();
        let said = said.and_then(|it| serde_json::from_slice::<serde_json::Value>(&it).ok()).unwrap_or_default();
        let last = said["profile"]["last_used"].as_str().unwrap_or("Default");
        let of = |folder: PathBuf| {
            let own = folder.file_name()?.to_str()?;
            let name = said["profile"]["info_cache"][own]["name"].as_str().filter(|it| !it.trim().is_empty());
            Some((own != last, Person { name: name.unwrap_or(own).to_owned(), folder }))
        };
        let mut all: Vec<_> = self.profiles().into_iter().filter_map(of).collect();
        all.sort_by_key(|it| it.0);
        all.into_iter().map(|it| it.1).collect()
    }

    fn opened(&self, person: &Person, secret: &[u8]) -> Result<SignIns, Why> {
        let person = &person.folder;
        let (key, mut all, mut opened, mut any) = (key(secret), SignIns::default(), 0, false);
        // Newer ones have them a folder deeper. There are two of passwords for who is signed in to the browser itself.
        let cookies = ["Network/Cookies", "Cookies"].map(|it| person.join(it));
        if let Some(from) = cookies.iter().find(|it| it.is_file()) {
            opened += cookies_in(&reads(from)?, &key, &mut all).map_err(|_| Why::Strange)?;
            any = true;
        }
        for from in ["Login Data", "Login Data For Account"].map(|it| person.join(it)).iter().filter(|it| it.is_file())
        {
            opened += logins_in(&reads(from)?, &key, &mut all).map_err(|_| Why::Strange)?;
            any = true;
        }
        // One that is broken stays there. When most do not open it is the key, and what seems to open is chance.
        match any {
            false => Err(Why::Strange),
            true if all.left > opened => Err(Why::WrongKey),
            true => Ok(all),
        }
    }
}

/// What the browser has written, in memory alone: an old form of it has values that are not sealed, and a copy on the disk
/// would have them too.
fn reads(from: &Path) -> Result<Connection, Why> {
    for _ in 0..TRIES {
        if let Some(all) = whole(from).map_err(|_| Why::Strange)? {
            let mut store = Connection::open_in_memory().map_err(|_| Why::Strange)?;
            let there = store.deserialize_read_exact(MAIN_DB, &all[..], all.len(), true);
            let sound =
                there.and_then(|()| store.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0)));
            if sound.is_ok_and(|it| it == "ok") {
                return Ok(store);
            }
        }
        std::thread::sleep(AGAIN);
    }
    Err(Why::Strange)
}

/// The file with all that is done, also what stands only beside it. Nothing when its browser wrote just now or is in the
/// middle of it, for then it is torn.
fn whole(from: &Path) -> io::Result<Option<Vec<u8>>> {
    let beside = |end: &str| {
        let mut it = from.as_os_str().to_owned();
        it.push(end);
        PathBuf::from(it)
    };
    let (late, undo) = (beside("-wal"), beside("-journal"));
    let stands = || {
        let its = fs::metadata(from)?;
        io::Result::Ok((its.modified()?, its.len(), first(&late, HEAD)?))
    };
    // As long as this one begins with something, the file is not what it is meant to be.
    let is_done = || Ok::<_, io::Error>(first(&undo, 8)?.iter().all(|it| *it == 0));
    let before = stands()?;
    let mut all = first(from, LARGE)?;
    if !all.starts_with(b"SQLite format 3\0") || all.len() < 100 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let new = first(&late, LARGE)?;
    if [&all, &new].iter().any(|it| it.len() as u64 == LARGE) {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    if !is_done()? || stands()? != before {
        return Ok(None);
    }
    takes_up(&mut all, &new);
    // It is one file now, and says so. With a word of the other one SQLite would look for that.
    all[18..20].fill(1);
    Ok(Some(all))
}

/// So much of its beginning, and nothing of one that is not there.
fn first(from: &Path, most: u64) -> io::Result<Vec<u8>> {
    let from = match File::open(from) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        from => from?,
    };
    let mut all = vec![];
    from.take(most).read_to_end(&mut all)?;
    Ok(all)
}

/// Of the file beside the store: about all of it, and before each page about that one.
const HEAD: u64 = 32;
const PAGE: usize = 24;

/// Puts each page into the store that was written beside it, up to the last change that is done. Its form is SQLite's own:
/// "WAL-Mode File Format" in https://sqlite.org/walformat.html.
fn takes_up(all: &mut Vec<u8>, late: &[u8]) -> Option<()> {
    let (head, late) = late.split_at_checked(HEAD as usize)?;
    let says = |it: &[u8], at: usize| Some(u32::from_be_bytes(*it.get(at..)?.first_chunk()?));
    let reads = match says(head, 0)? {
        0x377f_0682 => u32::from_le_bytes,
        0x377f_0683 => u32::from_be_bytes,
        _ => return None,
    };
    let size = says(head, 8).map(|it| it as usize).filter(|it| it.is_power_of_two() && (512..=65_536).contains(it))?;
    // Each says that all before it is as it was written. The first that does not is older, or half there.
    let adds = |sum: [u32; 2], of: &[u8]| {
        of.as_chunks::<4>().0.as_chunks::<2>().0.iter().fold(sum, |[a, b], [one, two]| {
            let a = a.wrapping_add(reads(*one)).wrapping_add(b);
            [a, b.wrapping_add(reads(*two)).wrapping_add(a)]
        })
    };
    let mut sum = adds([0; 2], &head[..24]);
    if [says(head, 24)?, says(head, 28)?] != sum {
        return None;
    }
    let mut open = vec![];
    for one in late.chunks_exact(PAGE + size) {
        let (its, page) = one.split_at(PAGE);
        sum = adds(adds(sum, &its[..8]), page);
        if its[8..16] != head[16..24] || [says(its, 16)?, says(its, 20)?] != sum {
            break;
        }
        open.push((says(its, 0)? as usize, page));
        // Only the last page of a change says how many there are now.
        let many = says(its, 4)? as usize;
        if many > 0 && many <= LARGE as usize / size {
            all.resize(many * size, 0);
            for (no, page) in open.drain(..) {
                // One behind the end was given up in the same change.
                if let Some(to) = no.checked_sub(1).and_then(|no| all.get_mut(no * size..(no + 1) * size)) {
                    to.copy_from_slice(page);
                }
            }
        }
    }
    Some(())
}

/// As the browsers make it from the words in the keychain. The numbers are theirs. One block of it is more than a key.
fn key(secret: &[u8]) -> Key {
    let mut key = Key::default();
    let Ok(mac) = Hmac::<sha1::Sha1>::new_from_slice(secret) else { return key };
    let signs = |what: &[u8]| Zeroizing::new(<[u8; 20]>::from(mac.clone().chain_update(what).finalize().into_bytes()));
    let mut last = signs(b"saltysalt\0\0\0\x01");
    let mut all = last.clone();
    for _ in 1..1003 {
        last = signs(&*last);
        all.iter_mut().zip(last.iter()).for_each(|(all, it)| *all ^= it);
    }
    key.copy_from_slice(&all[..16]);
    key
}

/// `host`: what the value has to say of itself before it begins.
fn opens(sealed: &[u8], key: &Key, host: Option<&str>) -> Option<Secret> {
    let mut all = Zeroizing::new(sealed.strip_prefix(b"v10")?.to_vec());
    let its = cbc::Decryptor::<Aes128>::new((&**key).into(), &[b' '; 16].into());
    let mut words = its.decrypt_padded::<Pkcs7>(&mut all).ok()?;
    if let Some(host) = host {
        words = words.strip_prefix(&sha2::Sha256::digest(host)[..])?;
    }
    std::str::from_utf8(words).ok().map(|it| Secret::new(it.to_owned()))
}

/// Says how many opened with the key.
fn cookies_in(all: &Connection, key: &Key, into: &mut SignIns) -> rusqlite::Result<usize> {
    let form: i64 = all
        .query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'version'", [], |row| row.get(0))
        .unwrap_or_default();
    let has = |name: &str| all.prepare(&format!("SELECT {name} FROM cookies LIMIT 0")).is_ok();
    let inside = if has("top_frame_site_key") { "top_frame_site_key" } else { "''" };
    let mut rows = all.prepare(&format!(
        "SELECT host_key, path, name, value, encrypted_value, expires_utc, has_expires, is_secure, is_httponly, samesite,
            {inside} FROM cookies"
    ))?;
    let (mut rows, mut opened) = (rows.query([])?, 0);
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |it| it.as_secs() as i64);
    while let Some(row) = rows.next()? {
        let ends = if row.get(6)? { Some(row.get::<_, i64>(5)? / 1_000_000 - THEIRS) } else { None };
        if ends.is_some_and(|it| it <= now) {
            continue;
        }
        if !row.get::<_, String>(10)?.is_empty() {
            into.inside += 1;
            continue;
        }
        let (host, sealed): (String, Vec<u8>) = (row.get(0)?, row.get(4)?);
        let value = if sealed.is_empty() {
            Some(Secret::new(row.get(3)?))
        } else {
            let value = opens(&sealed, key, (form >= SAYS_HOST).then_some(&*host));
            opened += usize::from(value.is_some());
            value
        };
        let Some(value) = value else {
            into.left += 1;
            continue;
        };
        let same_site = match row.get(9)? {
            0 => Some(SameSite::None),
            1 => Some(SameSite::Lax),
            2 => Some(SameSite::Strict),
            _ => None,
        };
        let (path, name) = (row.get(1)?, row.get(2)?);
        let (secure, http_only) = (row.get(7)?, row.get(8)?);
        into.cookies.push(Cookie { host, path, name, value, ends, secure, http_only, same_site });
    }
    Ok(opened)
}

/// The same key opens the passwords, so the system asks only once for both.
fn logins_in(all: &Connection, key: &Key, into: &mut SignIns) -> rusqlite::Result<usize> {
    let mut rows = all.prepare(
        "SELECT origin_url, username_value, password_value FROM logins
            WHERE blacklisted_by_user = 0 AND length(password_value) > 0",
    )?;
    let (mut rows, mut opened) = (rows.query([])?, 0);
    while let Some(row) = rows.next()? {
        let (address, name): (String, String) = (row.get(0)?, row.get(1)?);
        // One of a program on a phone is for no site.
        let Some(origin) = origin_of(&address) else { continue };
        match opens(&row.get::<_, Vec<u8>>(2)?, key, None) {
            Some(secret) => {
                opened += 1;
                if !into.logins.iter().any(|it| it.origin == origin && it.name == name) {
                    into.logins.push(Login { origin, name, secret });
                }
            }
            None => into.left += 1,
        }
    }
    Ok(opened)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use cbc::cipher::BlockModeEncrypt;

    /// As a browser seals it. `host`: from the form on that says it.
    fn seals(words: &str, secret: &[u8], host: Option<&str>) -> Vec<u8> {
        let mut plain = host.map(|it| sha2::Sha256::digest(it).to_vec()).unwrap_or_default();
        plain.extend(words.as_bytes());
        let (its, many) = (cbc::Encryptor::<Aes128>::new((&*key(secret)).into(), &[b' '; 16].into()), plain.len());
        plain.resize(many + 16, 0);
        [b"v10", its.encrypt_padded::<Pkcs7>(&mut plain, many).unwrap()].concat()
    }

    const SECRET: &[u8] = b"bWFkZSB1cCBrZXk=";
    /// 2100, in their clock and in ours.
    const LATE: (i64, i64) = (15_746_918_400_000_000, 4_102_444_800);

    /// A made-up Chrome with one person in it.
    fn chrome(home: &Path, form: i64) -> Other {
        let folder = home.join("Library/Application Support/Google/Chrome");
        fs::create_dir_all(folder.join("Default")).unwrap();
        fs::write(folder.join("Default/Bookmarks"), "{}").unwrap();
        let all = Connection::open(folder.join("Default/Cookies")).unwrap();
        all.execute_batch(
            "CREATE TABLE meta (key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
             CREATE TABLE cookies (creation_utc INTEGER, host_key TEXT, top_frame_site_key TEXT, name TEXT, value TEXT,
                encrypted_value BLOB, path TEXT, expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER,
                has_expires INTEGER, is_persistent INTEGER, samesite INTEGER);",
        )
        .unwrap();
        all.execute("INSERT INTO meta VALUES ('version', ?1)", [form.to_string()]).unwrap();
        let puts = |site: &str, top: &str, name: &str, words: &str, path: &str, ends: i64, flags: [i64; 3]| {
            let sealed = seals(words, SECRET, (form >= SAYS_HOST).then_some(site));
            all.execute(
                "INSERT INTO cookies VALUES (0, ?1, ?2, ?3, '', ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
                rusqlite::params![
                    site,
                    top,
                    name,
                    sealed,
                    path,
                    ends,
                    flags[0],
                    flags[1],
                    i64::from(ends > 0),
                    flags[2]
                ],
            )
            .unwrap();
        };
        puts(".bread.example", "", "sid", "warm and round", "/", LATE.0, [1, 1, 1]);
        puts("shop.example", "", "room", "drei \u{e4}", "/in", 0, [0, 0, -1]);
        puts("wide.example", "", "all", "", "/", LATE.0, [1, 0, 0]);
        puts("wide.example", "", "own", "one block is 16.", "/", LATE.0, [1, 1, 2]);
        puts("frame.example", "https://bread.example", "within", "x", "/", LATE.0, [1, 1, 0]);
        puts("old.example", "", "gone", "x", "/", 13_000_000_000_000_000, [1, 1, 0]);
        let all = Connection::open(folder.join("Default/Login Data")).unwrap();
        all.execute_batch(
            "CREATE TABLE logins (origin_url VARCHAR, username_value VARCHAR, password_value BLOB, signon_realm VARCHAR,
                blacklisted_by_user INTEGER);",
        )
        .unwrap();
        for (site, name, words, never) in [
            ("https://bread.example/login", "ada", "made up one", 0),
            ("android://x@app/", "ada", "made up two", 0),
            ("https://never.example/", "", "", 1),
        ] {
            let sealed = seals(words, SECRET, None);
            all.execute("INSERT INTO logins VALUES (?1, ?2, ?3, ?1, ?4)", rusqlite::params![site, name, sealed, never])
                .unwrap();
        }
        let all = crate::others::others(home);
        all.into_iter().find(|it| it.name == "Chrome").unwrap()
    }

    impl Other {
        fn first(&self, secret: &[u8]) -> Result<SignIns, Why> {
            self.opened(&self.people()[0], secret)
        }
    }

    #[test]
    fn of_two_people_the_one_who_used_it_last_is_first_and_nothing_of_the_other_comes() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let names = || chrome.people().into_iter().map(|it| it.name).collect::<Vec<_>>();
        assert_eq!(names(), ["Default"], "nobody gave them a name");
        let second = chrome.folder.join("Profile 1");
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("Bookmarks"), "{}").unwrap();
        fs::copy(chrome.folder.join("Default/Cookies"), second.join("Cookies")).unwrap();
        let its = Connection::open(second.join("Cookies")).unwrap();
        its.execute("DELETE FROM cookies WHERE name <> 'room'", []).unwrap();
        let state = serde_json::json!({ "profile": { "last_used": "Profile 1",
            "info_cache": { "Default": { "name": "Ada" }, "Profile 1": { "name": "Work" } } } });
        fs::write(chrome.folder.join("Local State"), state.to_string()).unwrap();
        assert_eq!(names(), ["Work", "Ada"]);
        let all = chrome.people();
        let many = |at: usize| chrome.opened(&all[at], SECRET).unwrap();
        assert_eq!((many(0).cookies.len(), many(0).logins.len()), (1, 0));
        assert_eq!((many(1).cookies.len(), many(1).logins.len()), (4, 1));
    }

    /// Counted once by a program that is not ours, from the words "peanuts".
    #[test]
    fn the_key_is_made_as_the_browsers_make_it() {
        let known = [0xd9, 0xa0, 0x9d, 0x49, 0x9b, 0x4e, 0x1b, 0x74, 0x61, 0xf2, 0x8e, 0x67, 0x97, 0x2c, 0x6d, 0xbd];
        assert_eq!(*key(b"peanuts"), known);
    }

    #[test]
    fn all_cookies_come_with_all_that_belongs_to_them() {
        for form in [23, 24] {
            let home = tempfile::tempdir().unwrap();
            let all = chrome(home.path(), form).first(SECRET).unwrap();
            let one =
                |host: &str, path: &str, name: &str, value: &str, ends, [secure, http_only]: [bool; 2], same_site| {
                    Cookie {
                        host: host.into(),
                        path: path.into(),
                        name: name.into(),
                        value: Secret::new(value.into()),
                        ends,
                        secure,
                        http_only,
                        same_site,
                    }
                };
            let late = Some(LATE.1);
            assert_eq!(
                all.cookies,
                [
                    one(".bread.example", "/", "sid", "warm and round", late, [true, true], Some(SameSite::Lax)),
                    one("shop.example", "/in", "room", "drei \u{e4}", None, [false, false], None),
                    one("wide.example", "/", "all", "", late, [true, false], Some(SameSite::None)),
                    one("wide.example", "/", "own", "one block is 16.", late, [true, true], Some(SameSite::Strict)),
                ],
                "form {form}"
            );
            assert_eq!((all.inside, all.left), (1, 0));
            let logins: Vec<_> = all.logins.iter().map(|it| (&*it.origin, &*it.name, it.secret.words())).collect();
            assert_eq!(logins, [("https://bread.example", "ada", "made up one")]);
            assert!(!format!("{:?}", all.cookies).contains("warm"));
        }
    }

    #[test]
    fn a_wrong_key_says_so_and_brings_nothing() {
        for form in [23, 24] {
            let home = tempfile::tempdir().unwrap();
            let chrome = chrome(home.path(), form);
            assert_eq!(chrome.first(b"another").err(), Some(Why::WrongKey), "form {form}");
        }
    }

    /// A value that was moved to another host is not taken: it says for whom it is.
    #[test]
    fn one_that_is_broken_is_left_and_the_others_come() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let all = Connection::open(chrome.folder.join("Default/Cookies")).unwrap();
        all.execute("UPDATE cookies SET host_key = 'evil.example' WHERE name = 'sid'", []).unwrap();
        let all = chrome.first(SECRET).unwrap();
        assert_eq!((all.cookies.len(), all.left), (3, 1));
        assert!(all.cookies.iter().all(|it| it.host != "evil.example"));
    }

    #[test]
    fn the_browser_goes_on_writing_and_its_files_stay_as_they_are() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let file = chrome.folder.join("Default/Cookies");
        let theirs = Connection::open(&file).unwrap();
        _ = theirs.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        // Open, and not yet in the file itself.
        theirs.execute("UPDATE cookies SET path = '/new' WHERE name = 'sid'", []).unwrap();
        let before = fs::read(&file).unwrap();
        let all = chrome.first(SECRET).unwrap();
        assert_eq!(all.cookies[0].path, "/new");
        assert_eq!(fs::read(&file).unwrap(), before);
        theirs.execute("UPDATE cookies SET path = '/' WHERE name = 'sid'", []).unwrap();
    }

    /// Also what the browser did not end, and what lies half written behind it. Each page is of the store as it was once.
    #[test]
    fn what_is_not_done_yet_is_not_read() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let file = chrome.folder.join("Default/Cookies");
        let theirs = Connection::open(&file).unwrap();
        _ = theirs.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        let sid = |chrome: &Other| {
            let all = chrome.first(SECRET).unwrap().cookies;
            all.iter().find(|it| it.name == "sid").map(|it| it.path.clone()).unwrap()
        };
        theirs.execute("UPDATE cookies SET path = '/one' WHERE name = 'sid'", []).unwrap();
        let late = chrome.folder.join("Default/Cookies-wal");
        let whole = fs::metadata(&late).unwrap().len();
        // More than fits into its memory, so it is in the file long before it is done.
        theirs.execute_batch("PRAGMA cache_size = 2; BEGIN; UPDATE cookies SET path = '/two';").unwrap();
        for n in 0..200 {
            let row = rusqlite::params![format!("many{n}.example"), "x".repeat(900)];
            theirs.execute("INSERT INTO cookies (host_key, value) VALUES (?1, ?2)", row).unwrap();
        }
        assert!(fs::metadata(&late).unwrap().len() > whole + 50_000, "none of it is in the file");
        assert_eq!(sid(&chrome), "/one");
        theirs.execute_batch("ROLLBACK; UPDATE cookies SET path = '/three' WHERE name = 'sid';").unwrap();
        assert_eq!(sid(&chrome), "/three", "the pages that were given up lie before it");
        // The same files after the light went out in the middle of the last page.
        let cut = tempfile::tempdir().unwrap();
        for it in ["", "-wal"] {
            fs::copy(format!("{}{it}", file.display()), cut.path().join(format!("Cookies{it}"))).unwrap();
        }
        let torn = File::options().write(true).open(cut.path().join("Cookies-wal")).unwrap();
        torn.set_len(whole - 10).unwrap();
        let there = reads(&cut.path().join("Cookies")).unwrap();
        let path: String =
            there.query_row("SELECT path FROM cookies WHERE name = 'sid'", [], |row| row.get(0)).unwrap();
        assert_eq!(path, "/", "half a page is none");
    }

    /// It has the length of a page and says that the change is done, and what is in it is not what was written.
    #[test]
    fn a_whole_page_with_a_wrong_sum_is_not_read() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let file = chrome.folder.join("Default/Cookies");
        let theirs = Connection::open(&file).unwrap();
        _ = theirs.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        for path in ["/one", "/two"] {
            theirs.execute("UPDATE cookies SET path = ?1 WHERE name = 'sid'", [path]).unwrap();
        }
        let there = tempfile::tempdir().unwrap();
        for it in ["", "-wal"] {
            fs::copy(format!("{}{it}", file.display()), there.path().join(format!("Cookies{it}"))).unwrap();
        }
        let says = || -> String {
            let all = reads(&there.path().join("Cookies")).unwrap();
            all.query_row("SELECT path FROM cookies WHERE name = 'sid'", [], |row| row.get(0)).unwrap()
        };
        assert_eq!(says(), "/two");
        let late = there.path().join("Cookies-wal");
        let mut bytes = fs::read(&late).unwrap();
        // The last page is all there. One letter in it is another one.
        let at = bytes.windows(4).rposition(|it| it == b"/two").unwrap();
        assert!(at > bytes.len() - 4096, "not in the last page");
        bytes[at + 1] = b'x';
        fs::write(&late, bytes).unwrap();
        assert_eq!(says(), "/one");
    }

    /// The other form: what it was lies beside the file until the change is done.
    #[test]
    fn it_waits_until_the_browser_is_done() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let undo = chrome.folder.join("Default/Cookies-journal");
        fs::write(&undo, [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7, 0, 0]).unwrap();
        let (sees, its) = std::sync::mpsc::channel();
        std::thread::scope(|all| {
            all.spawn(|| sees.send(chrome.first(SECRET).map(|it| it.cookies.len())).unwrap());
            assert!(its.recv_timeout(Duration::from_millis(150)).is_err(), "it read half a change");
            // As the browsers end it: they write nothing over its beginning.
            fs::write(&undo, [0; 28]).unwrap();
            assert_eq!(its.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(4));
        });
    }

    /// Two values that change together, a few hundred times a second, and each look sees them alike.
    #[test]
    fn whenever_one_looks_it_is_whole() {
        for form in ["WAL", "TRUNCATE", "PERSIST", "DELETE"] {
            let home = tempfile::tempdir().unwrap();
            let file = home.path().join("Cookies");
            let theirs = Connection::open(&file).unwrap();
            _ = theirs.query_row(&format!("PRAGMA journal_mode = {form}"), [], |_| Ok(()));
            // So that it begins the file beside it anew again and again.
            _ = theirs.query_row("PRAGMA wal_autocheckpoint = 20", [], |_| Ok(()));
            // Far apart, so that they are never on one page.
            theirs.execute_batch("CREATE TABLE all_of_it (no INTEGER PRIMARY KEY, much TEXT);").unwrap();
            for no in 0..40 {
                let row = rusqlite::params![no, format!("0 {}", "x".repeat(2000))];
                theirs.execute("INSERT INTO all_of_it VALUES (?1, ?2)", row).unwrap();
            }
            let ends = std::sync::atomic::AtomicBool::new(false);
            std::thread::scope(|all| {
                let ends = &ends;
                all.spawn(move || {
                    let mut n = 0;
                    while !ends.load(std::sync::atomic::Ordering::Relaxed) {
                        n += 1;
                        let sets =
                            "UPDATE all_of_it SET much = ?1 || substr(much, instr(much, ' ')) WHERE no IN (0, 39)";
                        theirs.execute(sets, [n.to_string()]).unwrap();
                        std::thread::sleep(Duration::from_millis(3));
                    }
                });
                let look = || {
                    let it = reads(&file).unwrap();
                    let says = |no: i64| -> String {
                        let its = "SELECT substr(much, 1, instr(much, ' ') - 1) FROM all_of_it WHERE no = ?1";
                        it.query_row(its, [no], |row| row.get(0)).unwrap()
                    };
                    (says(0), says(39))
                };
                // On a busy computer the other one writes when it is its turn.
                let (from, mut looks) = (std::time::Instant::now(), vec![look()]);
                while looks.len() < 60 || looks.iter().all(|it| *it == looks[0]) && from.elapsed().as_secs() < 20 {
                    looks.push(look());
                }
                ends.store(true, std::sync::atomic::Ordering::Relaxed);
                assert!(looks.iter().all(|(one, two)| one == two), "{form}: {looks:?}");
                assert!(looks.iter().any(|it| *it != looks[0]), "{form}: it wrote nothing meanwhile");
            });
        }
    }

    /// From before browsers sealed them. It comes too, and lies in no other file afterwards or meanwhile.
    #[test]
    fn one_that_was_never_sealed_comes_and_no_file_is_made() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        let all = Connection::open(chrome.folder.join("Default/Cookies")).unwrap();
        all.execute("UPDATE cookies SET value = 'as it is', encrypted_value = x'' WHERE name = 'sid'", []).unwrap();
        drop(all);
        let files = || {
            let its = fs::read_dir(chrome.folder.join("Default")).unwrap();
            let mut all: Vec<_> = its
                .map(|it| it.unwrap())
                .map(|it| (it.file_name(), it.metadata().unwrap().modified().unwrap()))
                .collect();
            all.sort();
            all
        };
        let before = files();
        let its = chrome.first(SECRET).unwrap().cookies;
        assert_eq!(its[0].value.words(), "as it is");
        assert_eq!(files(), before);
    }

    #[test]
    fn a_file_that_is_no_store_brings_nothing() {
        let home = tempfile::tempdir().unwrap();
        let chrome = chrome(home.path(), 24);
        fs::write(chrome.folder.join("Default/Cookies"), "nothing of that kind").unwrap();
        assert_eq!(chrome.first(SECRET).err(), Some(Why::Strange));
    }
}
