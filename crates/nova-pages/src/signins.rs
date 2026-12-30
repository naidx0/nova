//! The sign-ins and the passwords that the person has in another browser of this Mac, for the one time that they press for
//! it. The browser's own files are only copied, the copy goes as soon as it is read, and no value is ever told: not in an
//! error, not in a log.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use aes::Aes128;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
pub use nova_keys::No;
use nova_keys::opens_theirs;
use rusqlite::Connection;
use sha2::Digest;
use zeroize::Zeroizing;

use crate::origin_of;
use crate::others::{Login, Other};
use crate::signs::Secret;

/// Below Nova's own folder. What a Nova that was ended in the middle left there goes with the next start: `clears`.
const COPIES: &str = "from-browser";
/// Nobody has more cookies or passwords than fit in this.
const LARGE: u64 = 256 << 20;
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
    /// The sites where the person is signed in here already. Nothing changed there.
    pub kept: Vec<String>,
    /// So many the engine did not take, also not at the second time.
    pub missing: usize,
}

type Key = Zeroizing<[u8; 16]>;

/// Takes away what a Nova that was ended in the middle left behind.
pub fn clears(data: &Path) {
    _ = fs::remove_dir_all(data.join(COPIES));
}

impl Other {
    /// Asks the system for the key of this browser, which asks the person, and brings what it opens. Waits for them, so never
    /// where the window draws. `data`: Nova's own folder.
    pub fn sign_ins(&self, person: &Person, data: &Path, asks: bool) -> Result<SignIns, Why> {
        let (name, of) = self.key_name();
        let key = opens_theirs(name, of, asks).map_err(Why::Key)?;
        self.opened(person, data, &key)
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

    fn opened(&self, person: &Person, data: &Path, secret: &[u8]) -> Result<SignIns, Why> {
        let person = &person.folder;
        let (key, mut all, mut opened, mut any) = (key(secret), SignIns::default(), 0, false);
        // Newer ones have them a folder deeper. There are two of passwords for who is signed in to the browser itself.
        let cookies = ["Network/Cookies", "Cookies"].map(|it| person.join(it));
        if let Some(from) = cookies.iter().find(|it| it.is_file()) {
            let copy = Copy::of(from, data).map_err(|_| Why::Strange)?;
            opened += cookies_in(&copy.open()?, &key, &mut all).map_err(|_| Why::Strange)?;
            any = true;
        }
        for from in ["Login Data", "Login Data For Account"].map(|it| person.join(it)).iter().filter(|it| it.is_file())
        {
            let copy = Copy::of(from, data).map_err(|_| Why::Strange)?;
            opened += logins_in(&copy.open()?, &key, &mut all).map_err(|_| Why::Strange)?;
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

/// A copy that only this person can read, and that goes with it.
struct Copy(PathBuf);

impl Copy {
    fn of(from: &Path, data: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let one = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = data.join(COPIES).join(one);
        DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        let copy = Self(folder);
        // What the browser wrote last can still stand beside the file.
        for end in ["", "-journal", "-wal"] {
            let mut its = from.as_os_str().to_owned();
            its.push(end);
            let mut its = match File::open(its) {
                Err(why) if why.kind() == io::ErrorKind::NotFound && !end.is_empty() => continue,
                its => its?,
            };
            if its.metadata()?.len() > LARGE {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            let to = copy.0.join(format!("all{end}"));
            io::copy(&mut its, &mut OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?)?;
        }
        Ok(copy)
    }

    /// The browser may write while it is copied, and what is torn is not read.
    fn open(&self) -> Result<Connection, Why> {
        let all = Connection::open(self.0.join("all")).map_err(|_| Why::Strange)?;
        let whole = all.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0));
        if whole.is_ok_and(|it| it == "ok") { Ok(all) } else { Err(Why::Strange) }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
        // Goes only when nothing else is in there.
        _ = self.0.parent().map(fs::remove_dir);
    }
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
        fn first(&self, data: &Path, secret: &[u8]) -> Result<SignIns, Why> {
            self.opened(&self.people()[0], data, secret)
        }
    }

    #[test]
    fn of_two_people_the_one_who_used_it_last_is_first_and_nothing_of_the_other_comes() {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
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
        let many = |at: usize| chrome.opened(&all[at], data.path(), SECRET).unwrap();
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
            let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let all = chrome(home.path(), form).first(data.path(), SECRET).unwrap();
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
            assert_eq!(fs::read_dir(data.path()).unwrap().count(), 0, "a copy stays behind");
        }
    }

    #[test]
    fn a_wrong_key_says_so_and_brings_nothing() {
        for form in [23, 24] {
            let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let chrome = chrome(home.path(), form);
            assert_eq!(chrome.first(data.path(), b"another").err(), Some(Why::WrongKey), "form {form}");
            assert_eq!(fs::read_dir(data.path()).unwrap().count(), 0, "a copy stays behind");
        }
    }

    /// A value that was moved to another host is not taken: it says for whom it is.
    #[test]
    fn one_that_is_broken_is_left_and_the_others_come() {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let chrome = chrome(home.path(), 24);
        let all = Connection::open(chrome.folder.join("Default/Cookies")).unwrap();
        all.execute("UPDATE cookies SET host_key = 'evil.example' WHERE name = 'sid'", []).unwrap();
        let all = chrome.first(data.path(), SECRET).unwrap();
        assert_eq!((all.cookies.len(), all.left), (3, 1));
        assert!(all.cookies.iter().all(|it| it.host != "evil.example"));
    }

    #[test]
    fn the_browser_goes_on_writing_and_its_files_stay_as_they_are() {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let chrome = chrome(home.path(), 24);
        let file = chrome.folder.join("Default/Cookies");
        let theirs = Connection::open(&file).unwrap();
        _ = theirs.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        // Open, and not yet in the file itself.
        theirs.execute("UPDATE cookies SET path = '/new' WHERE name = 'sid'", []).unwrap();
        let before = fs::read(&file).unwrap();
        let all = chrome.first(data.path(), SECRET).unwrap();
        assert_eq!(all.cookies[0].path, "/new");
        assert_eq!(fs::read(&file).unwrap(), before);
        theirs.execute("UPDATE cookies SET path = '/' WHERE name = 'sid'", []).unwrap();
    }

    #[test]
    fn what_an_ended_nova_left_goes_with_the_next_start() {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let chrome = chrome(home.path(), 24);
        std::mem::forget(Copy::of(&chrome.folder.join("Default/Cookies"), data.path()).unwrap());
        assert_eq!(fs::read_dir(data.path()).unwrap().count(), 1);
        clears(data.path());
        assert_eq!(fs::read_dir(data.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_file_that_is_no_store_brings_nothing() {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let chrome = chrome(home.path(), 24);
        fs::write(chrome.folder.join("Default/Cookies"), "nothing of that kind").unwrap();
        assert_eq!(chrome.first(data.path(), SECRET).err(), Some(Why::Strange));
    }
}
