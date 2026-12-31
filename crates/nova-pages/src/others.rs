//! What the person has in another browser: the pages they marked and the sites they use most. Nothing in here
//! looks at its cookies, its passwords or its keys: that is `signins.rs`, on a Mac, when the person presses for it. Here
//! passwords come only out of a file that they saved there themselves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::origin_of;
use crate::signs::Secret;
use crate::zip;

/// The only files of another browser that are opened for its pages.
const FILES: [&str; 3] = ["Bookmarks", "History", "StorableSidebar.json"];
/// So many of the addresses that were used most.
const MOST: usize = 1_000;
/// Nobody marked or saved more than fits in this.
const LARGE: u64 = 64 << 20;
/// From the first day of their clock to the first of ours, in milliseconds.
const THEIRS: i64 = 11_644_473_600_000;

const STRANGE: &str = "That is no file of bookmarks, of visited pages or of passwords from a browser.";
const MIXED: &str = "This file names a column twice or mixes two programs, so Nova took nothing from it.";
const TOO_MUCH: &str = "This file holds more than a browser saves, so Nova did not open it.";

/// A page of another browser. `times` is 0 for one that was only marked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub address: String,
    pub title: String,
    /// The folder of the bookmark. Nothing for one that is no bookmark.
    pub folder: Option<String>,
    pub times: u32,
    /// In milliseconds since 1970.
    pub last: i64,
}

/// One line of a file with passwords.
pub struct Login {
    pub origin: String,
    pub name: String,
    pub secret: Secret,
}

/// What came out of a file, which can be an archive of several.
#[derive(Default)]
pub struct Brought {
    pub pages: Vec<Page>,
    /// And how many lines were for no site.
    pub logins: Option<(Vec<Login>, usize)>,
    /// What is in there too, and what Nova takes nothing of: cards, codes, notes, extensions. And how many.
    pub stays: Vec<(&'static str, usize)>,
}

/// Safari's own form. Of what is not taken nothing is even kept in memory but that it is there.
#[derive(Deserialize)]
struct Saved {
    #[serde(default)]
    history: Vec<Value>,
    #[serde(default)]
    payment_cards: Vec<IgnoredAny>,
    #[serde(default)]
    extensions: Vec<IgnoredAny>,
}

impl Brought {
    /// What a file is it says itself. `false`: nothing that a browser saves.
    fn takes(&mut self, bytes: &[u8]) -> bool {
        let Ok(words) = std::str::from_utf8(bytes) else { return false };
        let begin = words.trim_start_matches('\u{feff}').trim_start();
        let had = self.pages.len();
        if begin.starts_with('<') {
            self.pages.extend(in_html(begin));
            return self.pages.len() > had;
        }
        if begin.starts_with('{') {
            let Ok(saved) = serde_json::from_str::<Saved>(begin) else { return false };
            self.pages.extend(in_history(&saved.history));
            self.leaves("cards", saved.payment_cards.len());
            self.leaves("extensions", saved.extensions.len());
            return self.pages.len() > had || !saved.payment_cards.is_empty() || !saved.extensions.is_empty();
        }
        let Some(all) = logins(begin) else { return false };
        all.stays.into_iter().for_each(|(what, many)| self.leaves(what, many));
        let its = self.logins.get_or_insert_default();
        its.0.extend(all.logins);
        its.1 += all.left;
        true
    }

    fn leaves(&mut self, what: &'static str, many: usize) {
        leaves(&mut self.stays, what, many);
    }
}

fn leaves(stays: &mut Vec<(&'static str, usize)>, what: &'static str, many: usize) {
    match stays.iter_mut().find(|it| it.0 == what) {
        Some(it) => it.1 += many,
        None if many > 0 => {
            stays.push((what, many));
            stays.sort_unstable();
        }
        None => {}
    }
}

/// A browser that is on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub name: &'static str,
    pub(crate) folder: PathBuf,
}

/// Those of the person whose own folder this is, that keep what they know as Chrome does.
pub fn others(home: &Path) -> Vec<Other> {
    #[cfg(target_os = "macos")]
    let all = [
        ("Chrome", "Library/Application Support/Google/Chrome"),
        ("Arc", "Library/Application Support/Arc/User Data"),
        ("Edge", "Library/Application Support/Microsoft Edge"),
        ("Brave", "Library/Application Support/BraveSoftware/Brave-Browser"),
    ];
    #[cfg(not(target_os = "macos"))]
    let all = [
        ("Chrome", "AppData/Local/Google/Chrome/User Data"),
        ("Edge", "AppData/Local/Microsoft/Edge/User Data"),
        ("Brave", "AppData/Local/BraveSoftware/Brave-Browser/User Data"),
    ];
    let all = all.into_iter().map(|(name, folder)| Other { name, folder: home.join(folder) });
    all.filter(|it| !it.profiles().is_empty()).collect()
}

impl Other {
    /// A browser has a folder for each of its people.
    pub(crate) fn profiles(&self) -> Vec<PathBuf> {
        let all = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|it| it.path());
        let mut all: Vec<_> = all.filter(|it| FILES[..2].iter().any(|file| it.join(file).is_file())).collect();
        all.sort();
        all
    }

    /// And whether something of it could not be read now. Whoever has nothing there has lost nothing. Reads for a while, so
    /// never where the window draws.
    pub fn brings(&self) -> Result<(Vec<Page>, bool), String> {
        let denied = std::fs::read_dir(&self.folder).is_err_and(|why| why.kind() != std::io::ErrorKind::NotFound);
        let (mut all, mut missed) = (vec![], denied);
        for profile in self.profiles() {
            let marked = profile.join(FILES[0]);
            match reads(&marked).and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
                Some(it) => marks(&it, &mut all),
                // Who never marked anything has no such file.
                None => missed |= marked.try_exists().unwrap_or(true),
            }
            let (its, whole) = used(&profile.join(FILES[1]));
            all.extend(its);
            missed |= !whole;
        }
        // Arc keeps what one pinned beside its people.
        let pinned = self.folder.parent().map(|it| it.join(FILES[2])).filter(|_| self.name == "Arc");
        if let Some(it) = pinned.and_then(|it| reads(&it)).and_then(|bytes| serde_json::from_slice(&bytes).ok()) {
            pins(&it, &mut all);
        }
        let all = once(all);
        if all.is_empty() && missed {
            Err(format!("Nova could not read any bookmarks of {}.", self.name))
        } else {
            Ok((all, missed))
        }
    }
}

fn reads(file: &Path) -> Option<Vec<u8>> {
    std::fs::metadata(file).ok().filter(|it| it.len() <= LARGE)?;
    std::fs::read(file).ok()
}

/// Whether it is a page one can come back to, without a name or a password in it.
fn is_page(address: &str) -> bool {
    let Some(origin) = origin_of(address) else { return false };
    let host = address[..].split_once("://").and_then(|(_, rest)| rest.split(['/', '?', '#']).next());
    origin.len() > "https://".len() && !host.is_some_and(|it| it.contains('@'))
}

/// Each address once, with all that is known of it.
fn once(all: Vec<Page>) -> Vec<Page> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut each: Vec<Page> = vec![];
    for it in all.into_iter().filter(|it| is_page(&it.address)) {
        let Some(was) = at.get(&it.address).and_then(|at| each.get_mut(*at)) else {
            at.insert(it.address.clone(), each.len());
            each.push(it);
            continue;
        };
        (was.times, was.last) = (was.times.saturating_add(it.times), was.last.max(it.last));
        was.folder = was.folder.take().or(it.folder);
        if was.title.is_empty() {
            was.title = it.title;
        }
    }
    each
}

fn text(it: &Value, key: &str) -> String {
    it[key].as_str().unwrap_or_default().trim().to_owned()
}

/// `Bookmarks` of Chrome and of all that are made from it.
fn marks(all: &Value, into: &mut Vec<Page>) {
    fn walk(it: &Value, folder: &str, into: &mut Vec<Page>) {
        if it["type"] == "url" {
            let (address, title) = (text(it, "url"), text(it, "name"));
            return into.push(Page { address, title, folder: Some(folder.into()), ..Page::default() });
        }
        let folder = text(it, "name");
        it["children"].as_array().into_iter().flatten().for_each(|it| walk(it, &folder, into));
    }
    for root in all["roots"].as_object().into_iter().flat_map(|it| it.values()) {
        // "Bookmarks bar" says nothing about what is in it.
        root["children"].as_array().into_iter().flatten().for_each(|it| walk(it, "", into));
    }
}

/// What stays at the side of Arc. The tabs below that go by themselves are left out.
fn pins(all: &Value, into: &mut Vec<Page>) {
    let boxes = || all["sidebar"]["containers"].as_array().into_iter().flatten();
    let items: HashMap<&str, &Value> = boxes()
        .flat_map(|it| it["items"].as_array().into_iter().flatten())
        .filter_map(|it| Some((it["id"].as_str()?, it)))
        .collect();
    let spaces = boxes().flat_map(|it| it["spaces"].as_array().into_iter().flatten());
    let pinned = spaces.filter_map(|it| {
        let ids = it["containerIDs"].as_array()?;
        ids.get(ids.iter().position(|it| it == "pinned")? + 1)?.as_str()
    });
    let top =
        boxes().flat_map(|it| it["topAppsContainerIDs"].as_array().into_iter().flatten()).filter_map(Value::as_str);
    // Each is taken out once, so a file that goes round in a circle ends too.
    let mut left = items.clone();
    let mut next: Vec<(&str, String)> = pinned.chain(top).map(|id| (id, String::new())).collect();
    while let Some((id, folder)) = next.pop() {
        let Some(it) = left.remove(id) else { continue };
        let tab = &it["data"]["tab"];
        let named = text(it, "title");
        if tab.is_object() {
            let title = if named.is_empty() { text(tab, "savedTitle") } else { named };
            into.push(Page { address: text(tab, "savedURL"), title, folder: Some(folder), ..Page::default() });
        } else {
            let folder = if named.is_empty() { folder } else { named };
            let its = it["childrenIds"].as_array().into_iter().flatten().filter_map(Value::as_str);
            next.extend(its.map(|id| (id, folder.clone())));
        }
    }
}

/// The addresses that were gone to most. The browser may write there meanwhile: nothing is locked for it, and of a page that
/// is half written comes what was read before. And whether that is all of it.
fn used(file: &Path) -> (Vec<Page>, bool) {
    let mut all = vec![];
    let whole = !file.is_file() || uses(file, &mut all).is_ok();
    all.sort_by_key(|it| std::cmp::Reverse(it.times));
    all.truncate(MOST);
    (all, whole)
}

fn uses(file: &Path, into: &mut Vec<Page>) -> rusqlite::Result<()> {
    use rusqlite::{Connection, OpenFlags};
    // What stands for something else in such an address of a file.
    let path = file.to_string_lossy().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let path = if cfg!(windows) { format!("/{}", path.replace('\\', "/")) } else { path };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let all = Connection::open_with_flags(format!("file:{path}?immutable=1"), flags)?;
    // Not in an order: for that all of it would have to be read before the first one came.
    let mut all =
        all.prepare("SELECT url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 AND visit_count > 1")?;
    let mut rows = all.query([])?;
    while let Some(row) = rows.next()? {
        // One that says nonsense is one less.
        let one = || -> rusqlite::Result<Page> {
            let last: i64 = row.get(3)?;
            Ok(Page {
                address: row.get(0)?,
                title: row.get(1)?,
                folder: None,
                times: row.get(2)?,
                last: (last / 1000 - THEIRS).max(0),
            })
        };
        into.extend(one());
    }
    Ok(())
}

/// Where the system keeps what a person throws away, and can take out again.
pub fn throw_away(file: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSFileManager, NSString, NSURL};
        let at = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&at, None)
            .map_err(|why| why.localizedDescription().to_string())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NO_UI, SHFILEOPSTRUCTW, SHFileOperationW};
        // It takes a list, which ends with nothing.
        let from: Vec<u16> = file.as_os_str().encode_wide().chain([0, 0]).collect();
        let mut what = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: windows::core::PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NO_UI).0 as u16,
            ..Default::default()
        };
        // SAFETY: the list lives until the call is over.
        let no = unsafe { SHFileOperationW(&mut what) };
        if no == 0 { Ok(()) } else { Err(format!("Windows says {no}")) }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err(format!("{} stays where it is", file.display()))
}

/// A file that the person saved from a browser and chose: one of bookmarks, of visited pages or of passwords, or the archive
/// with all of them that Safari makes.
pub fn from_file(file: &Path) -> Result<Brought, String> {
    if std::fs::metadata(file).is_ok_and(|it| it.len() > LARGE) {
        return Err(TOO_MUCH.into());
    }
    let bytes = reads(file).map(Zeroizing::new).ok_or(STRANGE)?;
    let (mut all, mut any, mut mixed) = (Brought::default(), false, false);
    let mut takes = |it: &[u8]| {
        mixed |= is_mixed(&it[..it.len().min(HEAD)]);
        any |= all.takes(it);
    };
    if zip::is_one(&bytes) {
        zip::each(&bytes, &mut takes).map_err(|why| match why {
            zip::Why::TooMuch => TOO_MUCH,
            zip::Why::Broken => STRANGE,
        })?;
    } else {
        takes(&bytes);
    }
    if mixed {
        return Err(MIXED.into());
    }
    all.pages = once(all.pages);
    let nothing = all.pages.is_empty() && all.logins.is_none() && all.stays.is_empty();
    if any && !nothing { Ok(all) } else { Err(STRANGE.into()) }
}

/// The bookmarks as every browser saves them, in the way of Netscape.
fn in_html(words: &str) -> Vec<Page> {
    let (mut all, mut folders) = (vec![], vec![]);
    let mut named = String::new();
    let mut rest = words;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let kind = tag.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        let says = || plain(rest.split('<').next().unwrap_or_default());
        match &*kind {
            "h3" => named = says(),
            "dl" => folders.push(std::mem::take(&mut named)),
            "/dl" => _ = folders.pop(),
            "a" => {
                let low = tag.to_ascii_lowercase();
                let address = low.find("href=\"").map(|at| &tag[at + 6..]).and_then(|it| it.split('"').next());
                let folder = folders.last().cloned().unwrap_or_default();
                let address = plain(address.unwrap_or_default());
                all.push(Page { address, title: says(), folder: Some(folder), ..Page::default() });
            }
            _ => {}
        }
    }
    all
}

fn plain(words: &str) -> String {
    let all = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")];
    all.iter().fold(words.trim().to_owned(), |words, (from, to)| words.replace(from, to))
}

/// What Safari saves of where one was.
fn in_history(all: &[Value]) -> Vec<Page> {
    let mut all: Vec<_> = all
        .iter()
        .map(|it| Page {
            address: text(it, "url"),
            title: text(it, "title"),
            folder: None,
            times: it["visits_count"].as_u64().unwrap_or(1).min(u32::MAX.into()) as u32,
            last: it["time_usec"].as_i64().unwrap_or(0) / 1000,
        })
        .collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.times));
    all.truncate(MOST);
    all
}

/// What a file of passwords holds.
#[derive(Default)]
struct Kept {
    logins: Vec<Login>,
    /// So many lines were for no site, or without a password.
    left: usize,
    /// What is no sign-in, and the codes of a second step.
    stays: Vec<(&'static str, usize)>,
}

fn logins(words: &str) -> Option<Kept> {
    let mut lines = Lines { rest: words, slashed: false };
    let at = columns(&lines.next()?).filter(|it| !it.mixed)?;
    lines.slashed = at.slashed;
    let mut all = Kept::default();
    for mut line in lines.filter(|line| line.iter().any(|it| !it.is_empty())) {
        let says = |at: Option<usize>| at.and_then(|at| line.get(at)).map_or("", |it| it.trim());
        if let Some(what) = other_than_login(says(Some(at.site)), says(at.kind)) {
            leaves(&mut all.stays, what, 1);
            continue;
        }
        leaves(&mut all.stays, "codes", usize::from(!says(at.code).is_empty()));
        let (origins, unusable) = origins(says(Some(at.site)), says(at.more));
        let name = at.names.iter().map(|at| says(Some(*at))).find(|it| !it.is_empty()).unwrap_or_default().to_owned();
        let Some(secret) = line.get_mut(at.secret).filter(|it| !it.is_empty()) else {
            leaves(&mut all.stays, "empty passwords", 1);
            continue;
        };
        if origins.is_empty() {
            all.left += 1;
            continue;
        }
        leaves(&mut all.stays, "unusable links", unusable);
        let secret = std::mem::take(secret);
        // One that is good for several sites is kept for each.
        all.logins.extend(origins.into_iter().map(|origin| Login {
            origin,
            name: name.clone(),
            secret: Secret::new(secret.to_string()),
        }));
    }
    Some(all)
}

/// What a line of a password manager is for when it is for no sign-in. Most say the kind, LastPass has an address for notes.
fn other_than_login(site: &str, kind: &str) -> Option<&'static str> {
    let kind = kind.to_ascii_lowercase();
    match &*kind {
        _ if site == "http://sn" || kind.contains("note") => Some("notes"),
        "" | "login" | "password" => None,
        _ if kind.contains("card") => Some("cards"),
        _ => site.is_empty().then_some("other things"),
    }
}

/// The sites of one line, each once, and how many cannot be one. Several stand there with a comma between them, or as a
/// list in a column of their own.
fn origins(site: &str, more: &str) -> (Vec<String>, usize) {
    let more: Vec<String> = serde_json::from_str(more).unwrap_or_default();
    let (mut all, mut unusable, mut page) = (vec![], 0, false);
    let every = site.split(',').chain(more.iter().map(String::as_str)).map(str::trim);
    for one in every.filter(|it| !it.is_empty()) {
        let whole = one.contains("://");
        // Behind a page the comma can belong to its address: not guessed.
        if page && !whole {
            unusable += usize::from(is_host(one));
            continue;
        }
        let rest = one.split_once("://").map_or(one, |it| it.1);
        page = rest.trim_end_matches('/').contains(['/', '?', '#']);
        // What says no scheme is filled in only where there is a lock.
        let origin = if whole {
            origin_of(one)
        } else {
            is_host(one).then(|| format!("https://{one}")).and_then(|it| origin_of(&it))
        };
        match origin {
            Some(it) if all.contains(&it) => {}
            Some(it) => all.push(it),
            None => unusable += 1,
        }
    }
    (all, unusable)
}

/// Whether it begins as the name of a site: what people type, and what most of these programs keep as it was typed.
fn is_host(words: &str) -> bool {
    let host = words.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    let last = host.rsplit_once('.').map_or("", |(_, last)| last);
    last.len() > 1
        && last.chars().all(char::is_alphabetic)
        && host.split('.').all(|it| !it.is_empty() && it.chars().all(|c| c.is_alphanumeric() || c == '-'))
}

const SITES: [&str; 4] = ["url", "website", "login_uri", "web site"];
const SECRETS: [&str; 2] = ["password", "login_password"];
const NAMES: [&str; 4] = ["username", "login_username", "login", "login name"];
/// Beside a name, for the lines where that is empty.
const ELSE: [&str; 2] = ["username2", "email"];
const CODES: [&str; 5] = ["otpauth", "login_totp", "totp", "otpsecret", "one-time password"];
/// Names that only one of them writes: Bitwarden, KeePass, LastPass, Dashlane, Proton Pass, NordPass, Firefox.
const OWN: [&[&str]; 7] = [
    &["login_uri", "login_username", "login_password", "login_totp"],
    &["login name", "web site"],
    &["extra", "grouping"],
    &["username2", "username3", "otpsecret"],
    &["autofillurls"],
    &["additional_urls", "cardholdername"],
    &["httprealm", "formactionorigin"],
];

/// Where a file of passwords has what Nova takes.
struct Columns {
    site: usize,
    more: Option<usize>,
    /// The first of them that is filled in counts.
    names: Vec<usize>,
    secret: usize,
    code: Option<usize>,
    kind: Option<usize>,
    /// Two makers in one, or a column twice. One cannot say which of them is right.
    mixed: bool,
    /// KeePass writes a quote as `\"` and a backslash as `\\`, where all others write a quote twice.
    slashed: bool,
}

/// They go by their names, for every browser and every password manager has them in another order.
fn columns(head: &[Zeroizing<String>]) -> Option<Columns> {
    let head: Vec<_> = head.iter().map(|it| it.trim().to_ascii_lowercase()).collect();
    let column = |names: &[&str]| head.iter().position(|it| names.contains(&it.as_str()));
    let many = |names: &[&str]| head.iter().filter(|it| names.contains(&it.as_str())).count();
    let names: Vec<_> = NAMES.iter().chain(&ELSE).filter_map(|it| column(&[it])).collect();
    (!names.is_empty()).then_some(())?;
    // These two have words of their own for them, Bitwarden for the password too.
    let plain = many(&["url", "website", "username", "login", "email", "totp", "otpauth"]) > 0;
    Some(Columns {
        site: column(&SITES)?,
        more: column(&["additional_urls"]),
        names,
        secret: column(&SECRETS)?,
        code: column(&CODES),
        kind: column(&["type"]),
        mixed: [&SITES[..], &SECRETS, &NAMES, &CODES].iter().any(|it| many(it) > 1)
            || head.iter().any(|it| !it.is_empty() && many(&[it]) > 1)
            || OWN.iter().filter(|it| many(it) > 0).count() > 1
            || (plain && many(OWN[0]) + many(OWN[1]) > 0)
            || (many(OWN[0]) > 0 && many(&["password"]) > 0),
        slashed: many(OWN[1]) > 0,
    })
}

/// So much of a file says what it is.
const HEAD: usize = 4096;

/// Whether the passwords of a browser are in a file. By what stands at its beginning, never by its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holds {
    Nothing,
    Passwords,
    /// To look into one takes a while: `archive_holds`, and not where the window draws.
    Archive,
}

pub fn holds(file: &Path) -> Holds {
    use std::io::Read as _;
    let mut head = Zeroizing::new(Vec::with_capacity(HEAD));
    let is_file = std::fs::metadata(file).is_ok_and(|it| it.is_file());
    if !is_file || std::fs::File::open(file).and_then(|it| it.take(HEAD as u64).read_to_end(&mut head)).is_err() {
        return Holds::Nothing;
    }
    match () {
        () if zip::is_one(&head) => Holds::Archive,
        () if is_logins(&head) => Holds::Passwords,
        () => Holds::Nothing,
    }
}

/// Only the beginning of each file in it is unpacked, so it may be as large as it likes.
pub fn archive_holds(file: &Path) -> bool {
    let mut any = false;
    let looked = std::fs::File::open(file).map(|mut it| zip::heads(&mut it, HEAD, |head| any |= is_logins(head)));
    looked.is_ok() && any
}

fn is_logins(head: &[u8]) -> bool {
    first_line(head).is_some()
}

/// Whether nobody can say which column is the right one.
fn is_mixed(head: &[u8]) -> bool {
    first_line(head).is_some_and(|it| it.mixed)
}

fn first_line(head: &[u8]) -> Option<Columns> {
    let words = Zeroizing::new(String::from_utf8_lossy(head).into_owned());
    let rest = words.trim_start_matches('\u{feff}').trim_start();
    Lines { rest, slashed: false }.next().and_then(|it| columns(&it))
}

/// The lines of such a file. What stands between quotes may hold a comma, a quote or a new line.
struct Lines<'a> {
    rest: &'a str,
    /// A backslash takes the next sign as it is.
    slashed: bool,
}

impl Iterator for Lines<'_> {
    type Item = Vec<Zeroizing<String>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        // Room enough from the first, so that no half of a password is left behind where it grew out of.
        let room = || Zeroizing::new(String::with_capacity(self.rest.len().min(4096)));
        let (mut line, mut one, mut quoted) = (vec![], room(), false);
        let mut all = self.rest.char_indices().peekable();
        let mut end = self.rest.len();
        while let Some((at, c)) = all.next() {
            match c {
                '\\' if self.slashed && quoted => one.extend(all.next().map(|it| it.1)),
                '"' if quoted && all.peek().is_some_and(|it| it.1 == '"') => {
                    all.next();
                    one.push('"');
                }
                '"' if quoted || one.is_empty() => quoted = !quoted,
                ',' if !quoted => line.push(std::mem::replace(&mut one, room())),
                '\n' if !quoted => {
                    end = at + 1;
                    break;
                }
                '\r' if !quoted => {}
                c => one.push(c),
            }
        }
        line.push(one);
        self.rest = &self.rest[end..];
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn page(address: &str, title: &str, folder: Option<&str>, times: u32, last: i64) -> Page {
        Page { address: address.into(), title: title.into(), folder: folder.map(Into::into), times, last }
    }

    /// A Chrome with two people in it, as it lies on the disk.
    fn chrome(home: &Path) -> PathBuf {
        let at = if cfg!(target_os = "macos") {
            "Library/Application Support/Google/Chrome"
        } else {
            "AppData/Local/Google/Chrome/User Data"
        };
        let folder = home.join(at);
        for (who, address) in [("Default", "https://bread.example/"), ("Profile 1", "https://work.example/")] {
            let its = folder.join(who);
            std::fs::create_dir_all(&its).unwrap();
            let marks = serde_json::json!({"roots": {
                "bookmark_bar": {"type": "folder", "name": "Bookmarks bar", "children": [
                    {"type": "url", "name": "Start", "url": address},
                    {"type": "folder", "name": "Recipes", "children": [
                        {"type": "url", "name": "Loaf", "url": "https://bread.example/loaf"},
                        {"type": "url", "name": "A trick", "url": "javascript:alert(1)"}]}]},
                "other": {"type": "folder", "name": "Other", "children": []}, "version": 1}});
            std::fs::write(its.join("Bookmarks"), marks.to_string()).unwrap();
        }
        let all = rusqlite::Connection::open(folder.join("Default/History")).unwrap();
        all.execute_batch(
            "CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
             INSERT INTO urls VALUES ('https://bread.example/', 'Bread', 40, 13350000000000000, 0),
                ('https://news.example/', 'News', 9, 13350000000000000, 0),
                ('https://once.example/', 'Once', 1, 13350000000000000, 0),
                ('https://me:word@bank.example/', 'Bank', 9, 13350000000000000, 0);",
        )
        .unwrap();
        folder
    }

    #[test]
    fn bookmarks_and_the_sites_used_most_come_out_of_a_browser_with_two_people() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(others(home.path()), []);
        chrome(home.path());
        let all = others(home.path());
        assert_eq!(all.iter().map(|it| it.name).collect::<Vec<_>>(), ["Chrome"]);
        let last = 13_350_000_000_000 - THEIRS;
        assert_eq!(
            all[0].brings().unwrap().0,
            [
                page("https://bread.example/", "Start", Some(""), 40, last),
                page("https://bread.example/loaf", "Loaf", Some("Recipes"), 0, 0),
                page("https://news.example/", "News", None, 9, last),
                page("https://work.example/", "Start", Some(""), 0, 0),
            ]
        );
    }

    /// Chrome writes while it is read, and what comes is half of a page.
    #[test]
    fn a_history_that_is_half_written_takes_no_bookmark_away() {
        let home = tempfile::tempdir().unwrap();
        let file = chrome(home.path()).join("Default/History");
        let all = rusqlite::Connection::open(&file).unwrap();
        for n in 0..4_000 {
            all.execute(
                "INSERT INTO urls VALUES (?1, 'Many', 2, 13350000000000000, 0)",
                [format!("https://many.example/{n}")],
            )
            .unwrap();
        }
        drop(all);
        let whole = std::fs::read(&file).unwrap();
        let torn = |from: usize, to: usize| {
            let mut bytes = whole.clone();
            bytes[from..to].fill(0xa5);
            std::fs::write(&file, bytes).unwrap();
            others(home.path())[0].brings().unwrap().0
        };
        let marked = |all: &[Page]| all.iter().filter(|it| it.folder.is_some()).count();
        for (from, to) in [(0, 100), (4096, 8192), (whole.len() / 2, whole.len() / 2 + 4096), (0, whole.len())] {
            assert_eq!(marked(&torn(from, to)), 3, "{from} to {to}");
        }
        assert!(torn(whole.len() / 2, whole.len() / 2 + 4096).len() > 100, "what came before the tear is there");
        std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
        assert_eq!(marked(&others(home.path())[0].brings().unwrap().0), 3);
    }

    /// On Windows another program can shut a file for all others. What is whole comes, and one hears that it is not all.
    #[test]
    fn what_cannot_be_read_now_is_said_and_the_rest_comes() {
        let home = tempfile::tempdir().unwrap();
        let its = chrome(home.path()).join("Default");
        let brings = || others(home.path())[0].brings().unwrap();
        assert!(!brings().1, "all of it was read");
        // Whoever has it open as Chrome does shuts nobody out.
        let open = rusqlite::Connection::open(its.join("History")).unwrap();
        open.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;").unwrap();
        assert_eq!((brings().0.len(), brings().1), (4, false));
        drop(open);
        #[cfg(windows)]
        let shut = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::File::options().read(true).share_mode(0).open(its.join("History")).unwrap()
        };
        #[cfg(not(windows))]
        std::fs::write(its.join("History"), "not one of these").unwrap();
        assert_eq!((brings().0.len(), brings().1), (3, true), "the bookmarks are there");
        #[cfg(windows)]
        drop(shut);
        std::fs::write(its.join("Bookmarks"), "{\"roots\": ").unwrap();
        assert!(brings().1, "half of the bookmarks is none");
        // Somebody who never went anywhere has no such file, and nothing is missing.
        for who in ["Default", "Profile 1"] {
            _ = std::fs::remove_file(its.with_file_name(who).join("History"));
            std::fs::write(its.with_file_name(who).join("Bookmarks"), r#"{"roots": {"other": {"children": [{"type": "url", "name": "Bread", "url": "https://bread.example/"}]}}}"#).unwrap();
        }
        assert_eq!((brings().0.len(), brings().1), (1, false));
    }

    /// Its sign-ins lie beside what is read. They cannot even be opened here, and nobody notices.
    #[cfg(unix)]
    #[test]
    fn no_cookie_and_no_password_of_another_browser_is_opened() {
        use std::os::unix::fs::MetadataExt;
        let home = tempfile::tempdir().unwrap();
        let its = chrome(home.path()).join("Default");
        let closed = ["Cookies", "Login Data", "Web Data"].map(|name| its.join(name));
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        // The disk notes a reading only where it is the first since the last change.
        let changed = old + std::time::Duration::from_secs(9);
        for file in &closed {
            std::fs::write(file, "secret").unwrap();
            let times = std::fs::FileTimes::new().set_accessed(old).set_modified(changed);
            std::fs::File::options().write(true).open(file).unwrap().set_times(times).unwrap();
        }
        let before = std::fs::read_dir(&its).unwrap().count();
        assert!(!others(home.path())[0].brings().unwrap().0.is_empty());
        for file in &closed {
            assert_eq!(std::fs::metadata(file).unwrap().atime(), 1_000_000, "{file:?} was read");
        }
        assert_eq!(std::fs::read_dir(&its).unwrap().count(), before, "and nothing is written there");
        // Reading one is seen here, or this would say nothing.
        std::fs::read(&closed[0]).unwrap();
        assert_ne!(std::fs::metadata(&closed[0]).unwrap().atime(), 1_000_000);
        assert_eq!(FILES, ["Bookmarks", "History", "StorableSidebar.json"]);
    }

    #[test]
    fn what_is_pinned_in_arc_comes_and_its_passing_tabs_do_not() {
        let tab = |id: &str, address: &str| serde_json::json!({"id": id, "title": null, "data": {"tab": {"savedURL": address, "savedTitle": id}}});
        let all = serde_json::json!({"sidebar": {"containers": [{"global": {}}, {
            "topAppsContainerIDs": ["default", "top"],
            "spaces": ["s", {"containerIDs": ["unpinned", "u", "pinned", "p"]}],
            "items": ["p", {"id": "p", "childrenIds": ["a", "f"], "data": {"itemContainer": {}}},
                "f", {"id": "f", "title": "Recipes", "childrenIds": ["b", "p"], "data": {"list": {}}},
                "u", {"id": "u", "childrenIds": ["c"], "data": {"itemContainer": {}}},
                "top", {"id": "top", "childrenIds": ["d"], "data": {"itemContainer": {}}},
                tab("a", "https://a.example/"), tab("b", "https://b.example/"),
                tab("c", "https://c.example/"), tab("d", "https://d.example/")]}]}});
        let mut its = vec![];
        pins(&all, &mut its);
        its.sort_by(|a, b| a.address.cmp(&b.address));
        let its: Vec<_> = its.iter().map(|it| (&*it.address, &*it.title, it.folder.as_deref())).collect();
        assert_eq!(
            its,
            [
                ("https://a.example/", "a", Some("")),
                ("https://b.example/", "b", Some("Recipes")),
                ("https://d.example/", "d", Some("")),
            ]
        );
    }

    #[test]
    fn a_file_says_itself_what_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let read = |words: &str| {
            let file = folder.path().join("it");
            std::fs::write(&file, words).unwrap();
            from_file(&file)
        };
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<H1>Bookmarks</H1>\n<DL><p>\n\
            <DT><H3 ADD_DATE=\"1\">Salt &amp; bread</H3>\n<DL><p>\n\
            <DT><A HREF=\"https://bread.example/?a=1&amp;b=2\" ADD_DATE=\"1\">A &lt;loaf&gt;</A>\n</DL><p>\n\
            <DT><A HREF=\"https://last.example/\">Last</A>\n</DL><p>";
        let all = read(html).unwrap().pages;
        assert_eq!(
            all,
            [
                page("https://bread.example/?a=1&b=2", "A <loaf>", Some("Salt & bread"), 0, 0),
                page("https://last.example/", "Last", Some(""), 0, 0),
            ]
        );
        let was = r#"{"metadata": {}, "history": [{"url": "https://a.example/", "title": "A", "visits_count": 3, "time_usec": 5000}]}"#;
        let all = read(was).unwrap().pages;
        assert_eq!(all, [page("https://a.example/", "A", None, 3, 5)]);
        for strange in ["", "a letter, to you", "name,url\nx,https://a.example", "{}", "<p>Hello</p>"] {
            assert_eq!(read(strange).err().as_deref(), Some(STRANGE), "{strange:?}");
        }
    }

    /// The keys of its history and the columns of its passwords as Apple writes them down, names in another language, and what
    /// a Mac puts beside each file. All of it made up.
    #[test]
    fn the_archive_of_safari_gives_bookmarks_pages_and_passwords_and_leaves_the_rest() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p><DT><H3>Brot</H3>\n<DL><p>\n\
            <DT><A HREF=\"https://bread.example/\">Loaf</A>\n</DL><p></DL><p>";
        let visits = |address: &str, times: u32| {
            serde_json::json!({"metadata": {"browser_name": "Safari", "data_type": "history", "schema_version": 1},
                "history": [{"url": address, "title": "Once", "time_usec": 5000, "visits_count": 1},
                    {"url": "https://bread.example/", "title": "Bread", "time_usec": 9000, "visits_count": times}]})
            .to_string()
        };
        let (mine, work) = (visits("https://mine.example/", 40), visits("https://work.example/", 2));
        let cards =
            r#"{"metadata": {"data_type": "payment_cards"}, "payment_cards": [{"card_number": "0000111122223333"}]}"#;
        let more = r#"{"metadata": {"data_type": "extensions"}, "extensions": [{"display_name": "Dark"}]}"#;
        let words = "Title,URL,Username,Password,Notes,OTPAuth\nBread,https://bread.example/,ada,made-up,,otpauth://totp?secret=AAAA\n";
        let files: [(&str, &[u8]); 8] = [
            ("Lesezeichen.html", html.as_bytes()),
            ("__MACOSX/._Lesezeichen.html", b"\0\x05\x16\x07\0\xff"),
            ("Passwörter.csv", words.as_bytes()),
            ("Verlauf.json", mine.as_bytes()),
            ("Verlauf Arbeit.json", work.as_bytes()),
            ("Zahlungskarten.json", cards.as_bytes()),
            ("Erweiterungen.json", more.as_bytes()),
            ("Ordner/", b""),
        ];
        let folder = tempfile::tempdir().unwrap();
        let read = |bytes: &[u8]| {
            let file = folder.path().join("Safari.zip");
            std::fs::write(&file, bytes).unwrap();
            from_file(&file)
        };
        let all = read(&zip::packs(&files, None)).unwrap();
        assert_eq!(
            all.pages,
            [
                page("https://bread.example/", "Loaf", Some("Brot"), 42, 9),
                page("https://mine.example/", "Once", None, 1, 5),
                page("https://work.example/", "Once", None, 1, 5),
            ]
        );
        let (logins, left) = all.logins.unwrap();
        let its: Vec<_> =
            logins.into_iter().map(|it| (it.origin, it.name, it.secret.into_words().to_string())).collect();
        assert_eq!(its, [("https://bread.example".to_owned(), "ada".to_owned(), "made-up".to_owned())]);
        assert_eq!((left, all.stays), (0, vec![("cards", 1), ("codes", 1), ("extensions", 1)]));
        // Nothing of it is written anywhere.
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        let says = |bytes: &[u8]| read(bytes).err();
        let rest = read(&zip::packs(&files[5..], None)).unwrap();
        assert!(rest.pages.is_empty() && rest.logins.is_none());
        assert_eq!(rest.stays, [("cards", 1), ("extensions", 1)]);
        assert_eq!(says(&zip::packs(&[("a letter", b"to you")], None)).as_deref(), Some(STRANGE));
        assert_eq!(says(&zip::packs(&[("a", &vec![0; 8 << 20])], Some(9))).as_deref(), Some(TOO_MUCH));
    }

    /// Whoever saved it and however it is called. Else a file with passwords would go to an agent.
    #[test]
    fn that_a_file_holds_passwords_is_known_by_its_first_line_and_not_by_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let write = |bytes: &[u8]| {
            let file = folder.path().join("holiday.txt");
            std::fs::write(&file, bytes).unwrap();
            file
        };
        let holds = |words: &str| holds(&write(words.as_bytes()));
        for browser in [
            "name,url,username,password,note\nshop,https://a.example/,ada,made-up,",
            "\u{feff}name,url,username,password\r\n",
            "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\"\n",
            "Title,URL,Username,Password,Notes,OTPAuth\n",
            "password,username,url",
        ] {
            assert_eq!(holds(browser), Holds::Passwords, "{browser}");
        }
        for (who, words) in MANAGERS {
            assert_eq!(holds(words), Holds::Passwords, "{who}");
        }
        for other in [
            "",
            "url,visits\nhttps://a.example/,3",
            "How to keep a password, a username and a url",
            "a,b\nurl,username,password",
        ] {
            assert_eq!(holds(other), Holds::Nothing, "{other}");
        }
        assert_eq!(super::holds(folder.path()), Holds::Nothing);
        // In an archive the same, however much lies in it: more than Nova would ever read as a whole.
        let words =
            format!("Title,URL,Username,Password\n{}", "Bread,https://bread.example/,ada,made-up\n".repeat(900));
        let site: (&str, &[u8]) = ("index.html", b"<a href=\"https://bread.example/\">Bread</a>");
        let mut files = vec![site; 400];
        files.push(("a.txt", words.as_bytes()));
        for (files, is) in [(&files[..], true), (&files[..400], false), (&[], false)] {
            let file = write(&zip::packs(files, None));
            if !files.is_empty() {
                assert_eq!(super::holds(&file), Holds::Archive);
            }
            assert_eq!(archive_holds(&file), is, "{} files", files.len());
        }
        let whole = zip::packs(&files[395..], None);
        (0..whole.len()).step_by(7).for_each(|at| assert!(!archive_holds(&write(&whole[..at])), "cut at {at}"));
    }

    /// What was used most has to come first, or it falls out when there is more than Nova takes.
    #[test]
    fn of_a_long_history_of_safari_the_pages_come_that_were_used_most() {
        let all =
            (0..MOST + 5).map(|n| serde_json::json!({"url": format!("https://a.example/{n}"), "visits_count": n + 1}));
        let all = in_history(&all.collect::<Vec<_>>());
        assert_eq!(
            (all.len(), all[0].times as usize, all[0].address.as_str()),
            (MOST, MOST + 5, "https://a.example/1004")
        );
    }

    /// As Firefox writes it, with its own marks at each line, and a page for its own use.
    #[test]
    fn the_bookmarks_that_firefox_saves_come_with_their_folders() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<!-- This is an automatically generated file.\n     DO NOT EDIT! -->\n\
            <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
            <meta http-equiv=\"Content-Security-Policy\"\n      content=\"default-src 'self'; img-src data: *; object-src 'none'\"></meta>\n\
            <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks Menu</H1>\n\n<DL><p>\n\
            <DT><H3 ADD_DATE=\"1\" LAST_MODIFIED=\"2\" PERSONAL_TOOLBAR_FOLDER=\"true\">Bookmarks Toolbar</H3>\n<DL><p>\n\
            <DT><A HREF=\"https://bread.example/\" ADD_DATE=\"1\" LAST_MODIFIED=\"2\" ICON_URI=\"https://bread.example/i.ico\" ICON=\"data:image/png;base64,AA==\" TAGS=\"a,b\">Bread</A>\n\
            <DT><A HREF=\"place:sort=8&maxResults=10\" ADD_DATE=\"1\">Most Visited</A>\n</DL><p>\n<HR>\
            <DT><A HREF=\"https://salt.example/\" ADD_DATE=\"1\">Salt</A>\n</DL>\n";
        let mut all = Brought::default();
        assert!(all.takes(html.as_bytes()));
        assert_eq!(
            once(all.pages),
            [
                page("https://bread.example/", "Bread", Some("Bookmarks Toolbar"), 0, 0),
                page("https://salt.example/", "Salt", Some(""), 0, 0),
            ]
        );
    }

    /// The first lines as each of them writes it today, and entries that are all made up.
    const MANAGERS: [(&str, &str); 10] = [
        (
            "KeePass",
            "\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\r\n\"Shop\",\"ada\",\"word-1\",\"shop.example\",\"a \\\"note\\\"\"\r\n",
        ),
        (
            "Bitwarden",
            "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
            ,1,login,Shop,,,0,\"https://shop.example/in,https://mail.shop.example\",ada,word-1,AAAA\n\
            ,,note,Door,the code is 1,,0,,,,\n",
        ),
        (
            "1Password",
            "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
            Shop,shop.example,ada,word-1,otpauth://totp/x?secret=AAAA,false,false,,\n",
        ),
        (
            "LastPass",
            "url,username,password,totp,extra,name,grouping,fav\n\
            https://shop.example/in,ada,word-1,AAAA,,Shop,,0\nhttp://sn,,,,the code is 1,Door,,0\n",
        ),
        (
            "Dashlane",
            "username,username2,username3,title,password,note,url,category,otpSecret\n\
            ada,,,Shop,word-1,,https://shop.example,,AAAA\n",
        ),
        (
            "Proton Pass",
            "type,name,url,autofillUrls,email,username,password,note,totp,createTime,modifyTime,vault\r\n\
            login,Shop,\"https://shop.example/, https://mail.shop.example/\",,ada,,word-1,,AAAA,1,1,Mine\r\n\
            note,Door,,,,,,the code is 1,,1,1,Mine\r\ncreditCard,Card,,,,,,{},,1,1,Mine\r\nalias,Post,,,x@post.example,,,,,1,1,Mine",
        ),
        (
            "KeePassXC",
            "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\"\n\
            \"Root\",\"Shop\",\"ada\",\"word-1\",\"https://shop.example\",\"\",\"AAAA\",\"0\",\"\",\"\"\n",
        ),
        (
            "NordPass",
            "name,url,additional_urls,username,password,note,cardholdername,cardnumber,cvc,expirydate,zipcode,folder,full_name,phone_number,email,address1,address2,city,country,state,type,custom_fields\n\
            Shop,https://shop.example,\"[\"\"https://mail.shop.example\"\"]\",ada,word-1,,,,,,,,,,,,,,,,password,\n\
            Card,,,,,,Ada,0000,1,1/30,,,,,,,,,,,credit_card,\nDoor,,,,,the code is 1,,,,,,,,,,,,,,,note,\n",
        ),
        (
            "Firefox",
            "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
            \"https://shop.example\",\"ada\",\"word-1\",,\"https://shop.example\",\"{1}\",\"1\",\"1\",\"1\"",
        ),
        (
            "Apple",
            "Title,URL,Username,Password,Notes,OTPAuth\nShop,https://shop.example/,ada,word-1,,otpauth://totp/x?secret=AAAA\n",
        ),
    ];

    #[test]
    fn the_file_of_every_password_manager_is_read() {
        for (who, words) in MANAGERS {
            let mut it = Brought::default();
            assert!(it.takes(words.as_bytes()), "{who}");
            let (all, left) = it.logins.unwrap();
            let all: Vec<_> =
                all.into_iter().map(|it| (it.origin, it.name, it.secret.into_words().to_string())).collect();
            let at = |origin: &str| (origin.to_owned(), "ada".to_owned(), "word-1".to_owned());
            let mut its = vec![at("https://shop.example")];
            if ["Bitwarden", "Proton Pass", "NordPass"].contains(&who) {
                its.push(at("https://mail.shop.example"));
            }
            let mut stays = if ["Firefox", "KeePass"].contains(&who) { vec![] } else { vec![("codes", 1)] };
            match who {
                "Bitwarden" | "LastPass" => stays.push(("notes", 1)),
                "Proton Pass" => stays.extend([("cards", 1), ("notes", 1), ("other things", 1)]),
                "NordPass" => stays = vec![("cards", 1), ("notes", 1)],
                _ => {}
            }
            stays.sort_unstable();
            assert_eq!((all, left, it.stays), (its, 0, stays), "{who}");
        }
    }

    fn brought(words: &str) -> Brought {
        let mut all = Brought::default();
        assert!(all.takes(words.as_bytes()), "{words}");
        all
    }

    fn origins_of(site: &str) -> (Vec<String>, usize, Vec<(&'static str, usize)>) {
        let it = brought(&format!("url,username,password\n\"{site}\",ada,w\n"));
        let (all, left) = it.logins.unwrap();
        (all.into_iter().map(|it| it.origin).collect(), left, it.stays)
    }

    #[test]
    fn line_by_line_the_name_that_is_there_counts() {
        let names = "url,email,username,password\nhttps://a.example,ada@post.example,,w\nhttps://b.example,ada@post.example,ada,w\nhttps://c.example,,,w\n";
        let all: Vec<_> = brought(names).logins.unwrap().0.into_iter().map(|it| it.name).collect();
        assert_eq!(all, ["ada@post.example", "ada", ""]);
    }

    /// Filled in only where there is a lock.
    #[test]
    fn an_address_without_a_scheme_counts_as_https_and_never_as_http() {
        for (site, all) in [
            ("Shop.example", &["https://shop.example"][..]),
            ("shop.example:8443/in", &["https://shop.example:8443"]),
            ("a.example, b.example, a.example/in", &["https://a.example", "https://b.example"]),
        ] {
            assert_eq!(origins_of(site), (all.iter().map(|it| it.to_string()).collect(), 0, vec![]), "{site}");
        }
    }

    #[test]
    fn an_address_that_says_http_itself_stays_as_it_is() {
        let both = vec!["http://shop.example".into(), "http://intranet".into()];
        assert_eq!(origins_of("http://shop.example/in, http://intranet/"), (both, 0, vec![]));
    }

    #[test]
    fn what_cannot_be_an_address_is_left_out_and_said() {
        for site in ["androidapp://com.shop", "intranet", "intranet:8080/in", "ada@post.example", "version 1.5", "1.5"]
        {
            assert_eq!(origins_of(site), (vec![], 1, vec![]), "{site}");
        }
        // Beside one that is good. A comma behind a page may belong to its address: not guessed, and said.
        let shop = vec!["https://shop.example".to_owned()];
        for site in
            ["androidapp://com.shop,https://shop.example", "intranet,shop.example", "https://shop.example/a,b.example"]
        {
            assert_eq!(origins_of(site), (shop.clone(), 0, vec![("unusable links", 1)]), "{site}");
        }
        assert_eq!(origins_of("https://shop.example/a?x=1,2"), (shop, 0, vec![]));
    }

    /// KeePass writes a quote as `\"`, all others write it twice. Read the other way it would be another password.
    #[test]
    fn a_backslash_means_something_only_in_the_file_of_keepass() {
        let secret = |words: &str| {
            let all = brought(words).logins.unwrap().0;
            all.into_iter().map(|it| it.secret.into_words().to_string()).collect::<Vec<_>>()
        };
        let site = "https://a.example";
        let keepass = format!(
            r#""Account","Login Name","Password","Web Site","Comments"
"A","ada","a\"b\\c,","{site}",""
"B","ada","end\\","{site}",""
"#
        );
        assert_eq!(secret(&keepass), [r#"a"b\c,"#, r"end\"]);
        let other = format!("url,username,password\n{site},ada,\"a\\\\b\\\"\n{site},ada,end\\\n");
        assert_eq!(secret(&other), [r"a\\b\", r"end\"]);
    }

    /// Never half of it, and never to an agent either.
    #[test]
    fn a_file_of_two_makers_or_with_a_column_twice_is_refused_and_still_kept_from_agents() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("it");
        let mixed = "This file names a column twice or mixes two programs, so Nova took nothing from it.";
        for head in [
            "url,username,password,password",
            "url,URL,username,password",
            "url,website,username,password",
            "url,username,password,note,note",
            "url,username,password,login_password",
            "login_uri,login_username,login_password,username",
            "url,login_username,password",
            "url,username,login,password",
            "url,login name,password",
            "web site,username,password",
            "url,additional_urls,username,password,otpsecret",
        ] {
            let words = format!("{head}\n{}\n", "https://a.example,".repeat(head.split(',').count() - 1) + "made-up");
            let html = ("a", &b"<DL><DT><A HREF=\"https://a.example/\">A</A></DL>"[..]);
            let packed = zip::packs(&[html, ("b", words.as_bytes())], None);
            for bytes in [words.as_bytes(), &packed] {
                std::fs::write(&file, bytes).unwrap();
                assert_eq!(from_file(&file).err().as_deref(), Some(mixed), "{head}");
                assert!(holds(&file) == Holds::Passwords || archive_holds(&file), "{head}");
            }
        }
    }

    #[test]
    fn passwords_of_every_browser_are_read_by_the_names_of_their_columns() {
        let read = |words: &str| {
            let Kept { logins: all, left, .. } = logins(words).unwrap();
            let all = all.into_iter().map(|it| (it.origin, it.name, it.secret.into_words().to_string()));
            (all.collect::<Vec<_>>(), left)
        };
        let one = |origin: &str, name: &str, word: &str| (origin.to_owned(), name.to_owned(), word.to_owned());
        let chrome = "name,url,username,password,note\r\n\
            shop,https://Shop.example/login?x=1,ada,\"a,\"\"b\"\"\nc\",\r\n\
            app,android://abc@com.app/,ada,x,\r\n\
            shop,https://shop.example/,bob,\" two \",\r\n";
        let all = vec![one("https://shop.example", "ada", "a,\"b\"\nc"), one("https://shop.example", "bob", " two ")];
        assert_eq!(read(chrome), (all, 1));
        let safari = "Title,URL,Username,Password,Notes,OTPAuth\nShop,http://localhost:3000/,,word,,\nNone,https://a.example/,ada,,,";
        assert_eq!(read(safari), (vec![one("http://localhost:3000", "", "word")], 0));
        assert_eq!(brought(safari).stays, [("empty passwords", 1)]);
    }
}
