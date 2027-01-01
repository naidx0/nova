//! Where the person was: the addresses they went to, how often and when, and the icons of the sites. It stays in the
//! window's own folder on this computer, and pages of agents are not in it.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, Local, Timelike};
use nova_model::Ms;
use nova_pages::others::Page;
use serde::{Deserialize, Serialize};

use super::{Pixels, pixels};

pub const PIECE: &str = "sites";
/// What came since all of them were written: a visit writes these few and not ten thousand.
const LATELY: &str = "sites-lately";
const FEW: usize = 200;
const ICON: &str = "icon-";
/// So many addresses are kept, the ones of least worth go first.
const MOST: usize = 10_000;
/// A longer one is made by a site for itself.
const LONG: usize = 200;
/// What the person marked is worth a little, also when they were never there.
const MARKED: f64 = 0.1;
/// A visit is worth half after so long.
const HALF: f64 = 7.0 * 24.0 * 3_600_000.0;
/// The day has so many parts, and a visit counts for the one it was in and half for the two beside it.
const PARTS: usize = 8;
/// Of an even day so much is near any hour.
const EVEN: f64 = 2.0 / PARTS as f64;
/// So many visits have to be there before the hour says as much as they do, and with more than these a new habit counts.
const SURE: f64 = 3.0;
const HABIT: u16 = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    pub address: String,
    pub title: String,
    pub times: u32,
    pub last: Ms,
    /// How many of them were in which part of the day, where the person was then.
    #[serde(default, skip_serializing_if = "is_none")]
    parts: [u16; PARTS],
    /// The person marked it, in this folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<String>,
    /// They did so in Nova, whatever another browser knew of it before or after.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    starred: bool,
    /// On which days before the last one they were there in Nova: one bit for each day, the lowest for the last one itself.
    #[serde(default, skip_serializing_if = "none_of")]
    days: u16,
    /// Something of it came over from another browser, and so much is the person's own in Nova.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<Own>,
    /// Its picture, by the name of what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// Its address and its title in small letters, for whoever types: that is looked through with each letter.
    #[serde(skip)]
    low: String,
}

/// How often the person was there in Nova, and when last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Own {
    times: u32,
    last: Ms,
}

fn is_none(parts: &[u16; PARTS]) -> bool {
    parts.iter().all(|it| *it == 0)
}

fn none_of(days: &u16) -> bool {
    *days == 0
}

/// The day at the wall, counted through.
fn day(at: Ms) -> i64 {
    DateTime::from_timestamp_millis(at).map_or(0, |it| i64::from(it.with_timezone(&Local).num_days_from_ce()))
}

/// So many days ago, as the bits of `Visit::days` move for it.
fn later(days: u16, by: i64) -> u16 {
    u32::try_from(by).ok().and_then(|by| days.checked_shl(by)).unwrap_or(0)
}

/// Which part of the day this is.
fn part(at: Ms) -> usize {
    let hour = DateTime::from_timestamp_millis(at).map_or(0, |it| it.with_timezone(&Local).hour());
    hour as usize * PARTS / 24
}

/// The files to be written, by their names.
pub type Files = Vec<(&'static str, Vec<u8>)>;

impl Visit {
    fn lowers(&mut self) {
        let folder = self.mark.as_deref().unwrap_or_default();
        self.low = format!("{}\n{} {folder}", bare(&self.address), self.title).to_lowercase();
    }

    fn own(&self) -> Own {
        self.own.unwrap_or(Own { times: self.times, last: self.last })
    }

    /// Often and lately.
    fn worth(&self, now: Ms) -> f64 {
        let used = f64::from(self.times) * 0.5_f64.powf((now - self.last).max(0) as f64 / HALF);
        used + if self.mark.is_some() { MARKED } else { 0.0 }
    }

    /// The same, and more at the hour at which one goes there. What was never seen at any hour is worth what it is.
    fn worth_in(&self, now: Ms, part: usize) -> f64 {
        let count = |at: usize| f64::from(self.parts[at % PARTS]);
        let near = count(part) + (count(part + 1) + count(part + PARTS - 1)) / 2.0;
        let all: f64 = (0..PARTS).map(count).sum();
        let share = (near + EVEN * SURE) / (all + SURE);
        self.worth(now) * (1.0 + 2.0 * (share - EVEN))
    }

    fn was_there(&mut self, part: usize) {
        if self.parts.iter().sum::<u16>() >= HABIT {
            self.parts.iter_mut().for_each(|it| *it /= 2);
        }
        self.parts[part] += 1;
    }

    pub fn site(&self) -> &str {
        site(&self.address)
    }
}

#[derive(Default)]
pub struct Known {
    /// By their addresses.
    all: HashMap<String, Visit>,
    /// Those that were not written with all the others yet.
    lately: HashSet<String>,
    /// Each once, however many pages have it. Those of before stand under the name of their site.
    icons: HashMap<String, Pixels>,
    /// The picture that came last at a site, and in each part of it, for its pages where nobody was yet.
    around: HashMap<String, String>,
    /// The addresses of the bookmarks by their folders, and in each by their names. Whoever changes a mark takes it away, for
    /// it is asked for with every picture of a page.
    folders: OnceCell<BTreeMap<String, Vec<String>>>,
    /// An address of each site where the person was in Nova, the last one first. It is kept as the folders are.
    recent: OnceCell<Vec<String>>,
    /// How many another browser brought. The settings ask it with every picture.
    imported: OnceCell<usize>,
    /// What came over and was taken away, as it was.
    gone: Vec<Visit>,
}

#[cfg(test)]
thread_local! { pub static SORTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// `example.com` or `localhost:3000`.
pub fn site(address: &str) -> &str {
    let host = nova_model::files::parts(address).1;
    host.strip_prefix("www.").unwrap_or(host)
}

/// An address without what is the same for all.
pub fn bare(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    if rest.matches('/').count() == 1 { rest.trim_end_matches('/') } else { rest }
}

/// Under which it is kept, whichever part of the page one is at.
fn key(address: &str) -> &str {
    let address = address.split('#').next().unwrap_or(address);
    if address.len() > LONG || names_a_password(address) {
        address.split('?').next().unwrap_or(address)
    } else {
        address
    }
}

/// The site, and the first part of the way in it: papers and tables of one site have two pictures.
fn around(address: &str) -> [String; 2] {
    let part = nova_model::files::parts(address).2.trim_start_matches('/').split(['/', '?', '#']).next().unwrap_or("");
    [format!("{}/{part}", site(address)), site(address).to_owned()]
}

/// `%5B` is `[`.
fn decoded(text: &str) -> String {
    let (mut rest, mut out) = (text.as_bytes(), vec![]);
    while let [first, more @ ..] = rest {
        let code = more.get(..2).filter(|_| *first == b'%').and_then(|it| str::from_utf8(it).ok());
        let code = code.and_then(|it| u8::from_str_radix(it, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// By the names behind it, also those of an address that stands in this one. A site can call its field anything, so this
/// finds the usual ones.
fn names_a_password(address: &str) -> bool {
    let end = address.find(['?', '#']).map_or("", |at| &address[at..]);
    // Nearly none has one, and a start looks through ten thousand. A letter can only hide behind `%4` to `%7`.
    let has = |word: &str| end.as_bytes().windows(word.len()).any(|it| it.eq_ignore_ascii_case(word.as_bytes()));
    let hides = end.as_bytes().windows(2).any(|it| it[0] == b'%' && matches!(it[1], b'4'..=b'7'));
    if !hides && !["pass", "pw", "kennwort"].into_iter().any(has) {
        return false;
    }
    let end = decoded(end).to_lowercase();
    // What stands behind the last `=` is a value, and all before it can be a name.
    let values = end.split(['?', '#', '&', ';', '/']).filter_map(|it| it.rsplit_once('='));
    let mut names = values.flat_map(|(names, _)| names.split('='));
    names.any(|name| {
        let has = ["passw", "passphrase", "passcode", "kennwort", "pwd"].iter().any(|it| name.contains(it));
        has || name.split(|c: char| !c.is_alphanumeric()).any(|it| ["pass", "pw"].contains(&it))
    })
}

fn old_name(site: &str) -> String {
    site.replace(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c)), "_")
}

impl Known {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let read = |piece: &str| -> Vec<Visit> {
            let all = kept.iter().find(|(name, _)| name == piece);
            all.and_then(|(_, bytes)| serde_json::from_slice(bytes).ok()).unwrap_or_default()
        };
        let mut all: HashMap<_, _> = read(PIECE).into_iter().map(|it| (it.address.clone(), it)).collect();
        let lately = read(LATELY);
        let names = lately.iter().map(|it| it.address.clone()).collect();
        for it in lately {
            // Nova may have ended between the two files.
            if all.get(&it.address).is_none_or(|was| was.last <= it.last) {
                all.insert(it.address.clone(), it);
            }
        }
        // What came over before this was written down: nobody was there at any hour, and it has no picture.
        let brought = kept.iter().any(|(name, _)| name == super::brings::DONE);
        for it in all.values_mut() {
            if brought && it.own.is_none() && it.times > 0 && is_none(&it.parts) && it.icon.is_none() {
                it.own = Some(Own::default());
            }
            // So stood a bookmark whose history was removed. Those of Nova itself were in no folder at first, and were opened.
            let in_folder = it.mark.as_ref().is_some_and(|it| !it.is_empty());
            if brought && it.own.is_none() && it.times == 0 && in_folder && !it.starred {
                it.own = Some(Own::default());
            }
            it.lowers();
        }
        let icons = kept.iter().filter_map(|(name, png)| Some((name.strip_prefix(ICON)?.to_owned(), pixels(png)?)));
        let mut with: Vec<_> = all.values().filter_map(|it: &Visit| Some((it.last, it, it.icon.clone()?))).collect();
        with.sort_by_key(|it| (it.0, &it.1.address));
        let around = with.into_iter().flat_map(|(_, it, icon)| around(&it.address).map(|at| (at, icon.clone())));
        let around = around.collect();
        Self {
            all,
            lately: names,
            icons: icons.collect(),
            around,
            folders: OnceCell::new(),
            recent: OnceCell::new(),
            imported: OnceCell::new(),
            gone: vec![],
        }
    }

    /// Before 0.0.9 a careless site could bring a password into here: it goes, with all that stands behind the address. What
    /// the person marked stays as they marked it.
    pub fn cuts_passwords(&mut self) -> Option<Files> {
        self.cuts().then(|| self.whole()).flatten()
    }

    fn cuts(&mut self) -> bool {
        let cut = |it: &Visit| it.mark.is_none() && names_a_password(&it.address);
        let all: Vec<_> = self.all.extract_if(|_, it| cut(it)).map(|(_, it)| it).collect();
        let any = !all.is_empty();
        for mut it in all {
            it.address.truncate(it.address.find(['?', '#']).unwrap_or(it.address.len()));
            // It can stand there as well, and the next visit brings one.
            it.title.clear();
            if let Some(there) = self.all.get_mut(&it.address) {
                let (one, two) = (there.own(), it.own());
                if there.own.is_some() || it.own.is_some() {
                    there.own = Some(Own { times: one.times + two.times, last: one.last.max(two.last) });
                }
                (there.times, there.last) = (there.times + it.times, there.last.max(it.last));
                there.parts.iter_mut().zip(it.parts).for_each(|(there, it)| *there = there.saturating_add(it));
            } else {
                it.lowers();
                self.all.insert(it.address.clone(), it);
            }
        }
        any
    }

    /// The person came there. Gives what is to be kept, or nothing when it is no address to come back to.
    pub fn came(&mut self, address: &str, title: &str, now: Ms) -> Option<Files> {
        let title = if names_a_password(address) { "" } else { title };
        let address = address.split('#').next()?;
        // What is signed in with is nobody's business.
        let (_, rest) = address.split_once("://").filter(|(scheme, _)| scheme.starts_with("http"))?;
        if rest.split('/').next()?.contains('@') {
            return None;
        }
        let address = key(address);
        let visit =
            self.all.entry(address.into()).or_insert_with(|| Visit { address: address.into(), ..Visit::default() });
        visit.days =
            if visit.own().times == 0 { 1 } else { later(visit.days | 1, day(now) - day(visit.own().last)) | 1 };
        (visit.times, visit.last) = (visit.times + 1, now);
        if let Some(own) = &mut visit.own {
            *own = Own { times: own.times + 1, last: now };
        }
        visit.was_there(part(now));
        if !title.is_empty() && visit.title != title {
            visit.title = title.into();
            if visit.mark.is_some() {
                self.folders.take();
            }
        }
        visit.lowers();
        self.fits(now);
        self.files(address)
    }

    /// The least of too many go, and what the person marked goes last.
    fn fits(&mut self, now: Ms) {
        let many = self.all.len().saturating_sub(MOST);
        if many > 0 {
            let all = self.all.values();
            let mut all: Vec<_> = all.map(|it| (it.mark.is_some(), it.worth(now), it.address.clone())).collect();
            all.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
            all.truncate(many);
            if all.iter().any(|it| it.0) {
                self.folders.take();
            }
            all.into_iter().for_each(|(.., least)| _ = self.all.remove(&least));
        }
    }

    /// What another browser knew. The same once more changes nothing. Gives how many are marked, and how many are not.
    pub fn brought(&mut self, all: Vec<Page>, now: Ms) -> (Option<Files>, usize, usize) {
        let marked = all.iter().filter(|it| it.folder.is_some()).count();
        let other = all.len() - marked;
        for mut page in all {
            // It is looked for under the address that it has here, so that the same once more finds it.
            if page.folder.is_none() && names_a_password(&page.address) && !self.is_marked(&page.address) {
                (page.address, page.title) = (key(&page.address).to_owned(), String::new());
            }
            let address = || page.address.clone();
            let it = self.all.entry(address()).or_insert_with(|| Visit { address: address(), ..Visit::default() });
            // Until this was written down one could tell it only as long as nothing came over.
            it.starred |= it.mark.is_some() && it.own.is_none();
            it.own = Some(it.own());
            (it.times, it.last) = (it.times.max(page.times), it.last.max(page.last));
            it.mark = it.mark.take().or(page.folder);
            if it.title.is_empty() {
                it.title = page.title;
            }
            it.lowers();
        }
        self.folders.take();
        self.fits(now);
        (self.whole(), marked, other)
    }

    /// So many pages are there only, or came to be worth more, because another browser knew them.
    pub fn imported(&self) -> usize {
        *self.imported.get_or_init(|| {
            #[cfg(test)]
            SORTS.set(SORTS.get() + 1);
            let brought = |it: &&Visit| it.own.is_some_and(|own| own != Own { times: it.times, last: it.last });
            self.all.values().filter(brought).count()
        })
    }

    /// What came over goes again. What the person did in Nova stays, and so does every bookmark. Until Nova closes it can come
    /// back: which of the oldest ones came over is only guessed.
    pub fn forgets_imported(&mut self) -> Option<Files> {
        let gone = &mut self.gone;
        self.all.retain(|_, it| {
            let Some(own) = it.own else { return true };
            gone.push(it.clone());
            // A bookmark that was never opened here still came from there.
            (it.times, it.last, it.own) = (own.times, own.last, (own.times == 0).then_some(own));
            it.times > 0 || it.mark.is_some()
        });
        self.folders.take();
        self.whole()
    }

    pub fn has_forgotten(&self) -> bool {
        !self.gone.is_empty()
    }

    /// All of it is back, with what happened since.
    pub fn remembers(&mut self) -> Option<Files> {
        for was in std::mem::take(&mut self.gone) {
            let own = was.own();
            let Some(it) = self.all.get_mut(&was.address) else {
                self.all.insert(was.address.clone(), was);
                continue;
            };
            let mine = it.own();
            it.own = Some(mine);
            it.times = it.times.max(mine.times + was.times.saturating_sub(own.times));
            it.last = it.last.max(was.last);
        }
        self.folders.take();
        self.whole()
    }

    /// When the person was in Nova last, at each site.
    pub fn lasts(&self) -> HashMap<String, Ms> {
        let mut hosts: HashMap<&str, Ms> = HashMap::new();
        for it in self.all.values().filter(|it| it.own().times > 0) {
            let last = hosts.entry(it.site()).or_default();
            *last = (*last).max(it.own().last);
        }
        let mut all: HashMap<String, Ms> = HashMap::new();
        for (host, at) in hosts {
            if let Some(site) = nova_model::site_of(&format!("https://{host}/")) {
                let last = all.entry(site).or_default();
                *last = (*last).max(at);
            }
        }
        all
    }

    /// The sites where the person was in Nova, the last one first, each with the page of it that they were on most.
    pub fn recent(&self) -> impl Iterator<Item = &Visit> {
        let all = self.recent.get_or_init(|| {
            let mut sites: HashMap<&str, (Ms, &Visit)> = HashMap::new();
            for it in self.all.values().filter(|it| it.own().times > 0) {
                let (last, best) = sites.entry(it.site()).or_insert((it.own().last, it));
                *last = (*last).max(it.own().last);
                let key = |v: &Visit| (Reverse(v.own().times), v.address.len(), v.address.clone());
                if key(it) < key(best) {
                    *best = it;
                }
            }
            let mut sites: Vec<_> = sites.into_values().collect();
            sites.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.address.cmp(&b.1.address)));
            sites.into_iter().map(|it| it.1.address.clone()).collect()
        });
        all.iter().filter_map(|it| self.all.get(it))
    }

    /// A bookmark that the person made in Nova, or opened there since it came over. The visit may stand under a shorter
    /// address, or under the safe one that the site led to.
    pub fn is_theirs(&self, it: &Visit) -> bool {
        let safe = it.address.replacen("http://", "https://", 1);
        let been = |at: &str| self.all.get(key(at)).is_some_and(|it| it.own().times > 0);
        it.starred || it.own.is_none() || it.own().times > 0 || been(&it.address) || been(&safe)
    }

    pub fn is_marked(&self, address: &str) -> bool {
        self.all.get(address).is_some_and(|it| it.mark.is_some())
    }

    /// The folder of a bookmark. One in no folder has an empty one, and what is not marked has none.
    pub fn folder(&self, address: &str) -> Option<&str> {
        self.all.get(address)?.mark.as_deref()
    }

    /// Nobody has settled in here yet: no bookmark, and hardly a page they were on.
    pub fn is_new(&self) -> bool {
        self.all.len() < 20 && !self.has_marks()
    }

    pub fn has_marks(&self) -> bool {
        !self.folders().is_empty()
    }

    /// The addresses of all bookmarks by their folders, and in each by their names. Those in no folder stand under an empty
    /// name.
    fn folders(&self) -> &BTreeMap<String, Vec<String>> {
        self.folders.get_or_init(|| {
            #[cfg(test)]
            SORTS.set(SORTS.get() + 1);
            let mut all: BTreeMap<String, Vec<&Visit>> = BTreeMap::new();
            for it in self.all.values() {
                if let Some(folder) = &it.mark {
                    all.entry(folder.clone()).or_default().push(it);
                }
            }
            let sorted = |mut its: Vec<&Visit>| {
                its.sort_by_cached_key(|it| (it.title.to_lowercase(), &it.address));
                its.into_iter().map(|it| it.address.clone()).collect()
            };
            all.into_iter().map(|(folder, its)| (folder, sorted(its))).collect()
        })
    }

    /// The names of the folders, and how many are in each.
    pub fn marked(&self) -> impl Iterator<Item = (&str, usize)> {
        self.folders().iter().filter(|it| !it.0.is_empty()).map(|(name, its)| (&**name, its.len()))
    }

    /// The bookmarks in this folder. Those in none are under an empty name.
    pub fn within(&self, folder: &str) -> impl Iterator<Item = &Visit> {
        self.folders().get(folder).into_iter().flatten().filter_map(|it| self.all.get(it))
    }

    /// The bookmarks that have all these words, all of them when there are none.
    pub fn marked_like(&self, words: &str, now: Ms, most: usize) -> Vec<&Visit> {
        let words = words.to_lowercase();
        let has = |it: &&Visit| it.mark.is_some() && words.split_whitespace().all(|word| it.low.contains(word));
        let mut all: Vec<_> = self.all.values().filter(has).collect();
        all.sort_by(|a, b| b.worth(now).total_cmp(&a.worth(now)).then_with(|| a.address.cmp(&b.address)));
        all.truncate(most);
        all
    }

    /// Puts a bookmark into this folder, or with an empty name into none.
    pub fn puts(&mut self, address: &str, folder: &str) -> Option<Files> {
        let it = self.all.get_mut(address).filter(|it| it.mark.as_deref().is_some_and(|was| was != folder))?;
        it.mark = Some(folder.into());
        it.lowers();
        self.folders.take();
        self.files(address)
    }

    /// The person marks this page, or does not any more.
    pub fn marks(&mut self, address: &str, title: &str, on: bool) -> Option<Files> {
        let new = || Visit { address: address.into(), title: title.into(), ..Visit::default() };
        let it = self.all.entry(address.into()).or_insert_with(new);
        it.mark = on.then(String::new);
        it.starred = on;
        it.lowers();
        self.folders.take();
        if !on && it.times == 0 {
            self.all.remove(address);
        }
        self.whole()
    }

    /// The name came later than the page.
    pub fn called(&mut self, address: &str, title: &str) -> Option<Files> {
        if names_a_password(address) {
            return None;
        }
        let address = address.split('#').next()?;
        let visit = self.all.get_mut(address).filter(|v| v.title != title)?;
        visit.title = title.into();
        visit.lowers();
        if visit.mark.is_some() {
            self.folders.take();
        }
        self.files(address)
    }

    /// What was counted of them is counted again when somebody asks. Every change ends in what is written.
    fn changed(&mut self) {
        self.recent.take();
        self.imported.take();
    }

    /// What is written when this one changed.
    fn files(&mut self, address: &str) -> Option<Files> {
        self.changed();
        self.lately.insert(address.into());
        if self.lately.len() <= FEW {
            let lately: Vec<_> = self.lately.iter().filter_map(|it| self.all.get(it)).collect();
            return Some(vec![(LATELY, serde_json::to_vec(&lately).ok()?)]);
        }
        self.whole()
    }

    /// All of them. What is gone is gone from the file too.
    fn whole(&mut self) -> Option<Files> {
        self.cuts();
        self.changed();
        self.lately.clear();
        Some(vec![(PIECE, serde_json::to_vec(&self.all.values().collect::<Vec<_>>()).ok()?), (LATELY, b"[]".to_vec())])
    }

    /// The picture of a page where the person was, when it is another one than before. Gives the files that come and go.
    pub fn has_icon(&mut self, address: &str, png: &[u8]) -> Option<Vec<(String, Option<Vec<u8>>)>> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut of = DefaultHasher::new();
        png.hash(&mut of);
        let name = format!("{:016x}", of.finish());
        let address = key(address);
        let visit = self.all.get(address).filter(|it| it.icon.as_ref() != Some(&name))?;
        let mut files = vec![];
        if !self.icons.contains_key(&name) {
            self.icons.insert(name.clone(), pixels(png)?);
            files.push((format!("{ICON}{name}"), Some(png.to_vec())));
        }
        let mut gone = vec![old_name(visit.site())];
        gone.extend(self.all.get_mut(address)?.icon.replace(name.clone()));
        around(address).into_iter().for_each(|at| _ = self.around.insert(at, name.clone()));
        for name in gone {
            if !self.all.values().any(|it| it.icon.as_ref() == Some(&name)) && self.icons.remove(&name).is_some() {
                self.around.retain(|_, it| *it != name);
                files.push((format!("{ICON}{name}"), None));
            }
        }
        files.extend(self.files(address)?.into_iter().map(|(name, bytes)| (name.to_owned(), Some(bytes))));
        Some(files)
    }

    /// Whether the person was at this `site`.
    pub fn was_at(&self, name: &str) -> bool {
        self.all.values().any(|v| v.site() == name)
    }

    /// Its own, else the one of the pages around it.
    pub fn icon(&self, address: &str) -> Option<&Pixels> {
        let own = self.all.get(key(address)).and_then(|it| it.icon.as_ref());
        let near = || around(address).into_iter().find_map(|at| self.around.get(&at));
        self.icons.get(own.or_else(near).map_or_else(|| old_name(site(address)), String::clone).as_str())
    }

    /// On how many of the last fourteen days the person was in Nova at a page that is one of these.
    pub fn days(&self, now: Ms, is: impl Fn(&str) -> bool) -> u32 {
        let today = day(now);
        let of = |it: &Visit| later(it.days | 1, today - day(it.own().last));
        let all = self.all.values().filter(|it| it.own().times > 0 && is(&it.address)).map(of);
        (all.fold(0, |all, it| all | it) & 0x3fff).count_ones()
    }

    /// The sites used most and last in Nova, each with the address in it that is used most. What another browser knew helps
    /// only whoever types.
    pub fn sites(&self, now: Ms, most: usize) -> Vec<&Visit> {
        let part = part(now);
        let mut sites: HashMap<&str, (f64, &Visit)> = HashMap::new();
        for visit in self.all.values().filter(|it| it.own().times > 0) {
            let worth = visit.worth_in(now, part);
            let (all, best) = sites.entry(visit.site()).or_insert((0.0, visit));
            *all += worth;
            let key = |v: &Visit| (v.address.len(), v.address.clone());
            if worth > best.worth_in(now, part) || worth == best.worth_in(now, part) && key(visit) < key(*best) {
                *best = visit;
            }
        }
        let mut sites: Vec<_> = sites.into_values().collect();
        sites.sort_by(|(a, one), (b, other)| b.total_cmp(a).then_with(|| one.address.cmp(&other.address)));
        sites.into_iter().take(most).map(|(_, visit)| visit).collect()
    }

    /// What has all these words in its address or name. First where the address begins so.
    pub fn like(&self, words: &str, now: Ms, most: usize) -> Vec<&Visit> {
        let words = bare(words).to_lowercase();
        let parts: Vec<_> = words.split_whitespace().collect();
        if parts.is_empty() {
            return vec![];
        }
        let part = part(now);
        let has = self.all.values().filter(|v| parts.iter().all(|word| v.low.contains(word)));
        let mut all: Vec<_> = has.map(|v| (v.low.starts_with(&words), v.worth_in(now, part), v)).collect();
        type Found<'a> = (bool, f64, &'a Visit);
        let first = |a: &Found, b: &Found| {
            b.0.cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)).then_with(|| a.2.address.cmp(&b.2.address))
        };
        // Nobody sees the order of the thousands behind them.
        if all.len() > most {
            all.select_nth_unstable_by(most, first);
            all.truncate(most);
        }
        all.sort_by(first);
        all.into_iter().map(|it| it.2).collect()
    }

    /// The one that half an address means: a site by its beginning, and behind its name a page of it. None for a whole one.
    pub fn meant(&self, typed: &str, now: Ms) -> Option<&Visit> {
        let (low, part) = (bare(typed).to_lowercase(), part(now));
        let begin: Vec<_> = self.all.values().filter(|v| v.low.starts_with(&low)).collect();
        // Behind the address stands its title, on another line.
        if begin.iter().any(|v| v.low[low.len()..].starts_with('\n')) {
            return None;
        }
        let fits: Vec<_> = begin.into_iter().filter(|v| rest(typed, &v.address).is_some()).collect();
        let better = |a: &&Visit, b: &&Visit| {
            a.worth_in(now, part).total_cmp(&b.worth_in(now, part)).then_with(|| b.address.cmp(&a.address))
        };
        if bare(typed).contains('/') {
            return fits.into_iter().max_by(better);
        }
        let mut sites: HashMap<&str, f64> = HashMap::new();
        fits.iter().for_each(|v| *sites.entry(v.site()).or_default() += v.worth_in(now, part));
        let site = sites.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))?.0;
        let its = fits.into_iter().filter(|v| v.site() == site);
        // The site itself, where the person was at it.
        its.clone().find(|v| bare(&v.address) == site).or_else(|| its.max_by(better))
    }
}

/// What is still to be typed of this address. A site that is written out whole is meant itself, and not a page of it.
pub fn rest<'a>(typed: &str, address: &'a str) -> Option<&'a str> {
    let (typed, address) = (bare(typed.trim_start()), bare(address));
    let begins = !typed.is_empty() && !typed.ends_with('/') && !typed.contains(char::is_whitespace);
    let (begin, rest) = address.split_at_checked(typed.len()).filter(|_| begins)?;
    let whole = rest.is_empty() || rest.starts_with(['/', '?']);
    (!whole && begin.eq_ignore_ascii_case(typed)).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Ms = 24 * 3_600_000;

    fn known(all: &[(&str, &str, u32, Ms)]) -> Known {
        let mut known = Known::default();
        for (address, title, times, last) in all {
            (0..*times).for_each(|_| drop(known.came(address, title, *last)));
        }
        known
    }

    #[test]
    fn the_days_on_which_one_was_somewhere_are_counted_and_not_the_visits() {
        const DAY: Ms = 24 * 3_600_000;
        let now = 1_790_000_000_000;
        let mut known = Known::default();
        for (ago, page) in [(40, "a"), (9, "a"), (9, "b"), (3, "a"), (0, "b"), (0, "b")] {
            known.came(&format!("https://linear.app/{page}"), "", now - ago * DAY);
        }
        known.came("https://elsewhere.test/", "", now);
        let linear = |it: &str| it.contains("linear.app");
        assert_eq!(known.days(now, linear), 3, "9, 3 and 0 days ago");
        assert_eq!(known.days(now + 5 * DAY, linear), 2, "the first is fourteen days ago by then");
        assert_eq!(known.days(now + 30 * DAY, linear), 0);
        assert_eq!(known.days(now, |it| it.contains("nowhere")), 0);
    }

    #[test]
    fn a_site_stands_once_and_the_ones_used_most_and_last_come_first() {
        let now = 100 * DAY;
        let known = known(&[
            ("https://www.old.example/", "Old", 9, now - 60 * DAY),
            ("https://news.example/", "News", 3, now),
            ("https://news.example/today", "Today", 1, now),
            ("http://localhost:3000/", "Shop", 2, now),
        ]);
        let sites: Vec<_> = known.sites(now, 9).into_iter().map(|v| &*v.address).collect();
        assert_eq!(sites, ["https://news.example/", "http://localhost:3000/", "https://www.old.example/"]);
    }

    #[test]
    fn words_find_what_begins_so_first_and_then_what_holds_them() {
        let known =
            known(&[("https://docs.example/python", "The manual", 9, 0), ("https://python.example/", "Python", 1, 0)]);
        let like = |words| known.like(words, 0, 9).into_iter().map(|v| v.site()).collect::<Vec<_>>();
        assert_eq!(like("pyth"), ["python.example", "docs.example"]);
        assert_eq!(like("manual docs"), ["docs.example"]);
        assert_eq!(like("https://www.python.ex"), ["python.example"]);
        assert!(like("ruby").is_empty() && like(" ").is_empty());
    }

    #[test]
    fn each_page_has_its_own_picture_and_the_same_one_is_kept_once() {
        let png = |n: u32| {
            let dots = vec![stencil_ui::color::Rgba8([n as u8, (n >> 8) as u8, 9, 255]); 32 * 32];
            let file = tempfile::NamedTempFile::with_suffix(".png").unwrap();
            stencil_image::write_png(file.path(), 32, 32, &dots).unwrap();
            std::fs::read(file.path()).unwrap()
        };
        let (paper, table, old) = ("https://docs.example/paper/1", "https://docs.example/table/1", png(9));
        let kept = [("icon-docs.example".to_owned(), old), ("icon-other.example".to_owned(), png(8))];
        let mut one = Known::read(&kept);
        let first = |one: &Known, at: &str| one.icon(at).map(|it| it.0.bytes[0]);
        assert_eq!(first(&one, paper), Some(9), "the one of before, until there is a new one");
        one.came(paper, "Paper", 1).unwrap();
        one.came(table, "Table", 2).unwrap();
        assert!(one.has_icon("https://docs.example/never", &png(1)).is_none(), "nobody was there");
        let mut disk: HashMap<String, Vec<u8>> = kept.into_iter().collect();
        let mut writes = |files: Vec<(String, Option<Vec<u8>>)>| {
            for (name, bytes) in files {
                match bytes {
                    Some(bytes) => _ = disk.insert(name, bytes),
                    None => _ = disk.remove(&name),
                }
            }
        };
        writes(one.has_icon(paper, &png(1)).unwrap());
        writes(one.has_icon(table, &png(2)).unwrap());
        assert!(one.has_icon(table, &png(2)).is_none(), "it is the same");
        one.came("https://docs.example/table/2", "Table", 3).unwrap();
        writes(one.has_icon("https://docs.example/table/2", &png(2)).unwrap());
        let again = Known::read(&disk.clone().into_iter().collect::<Vec<_>>());
        for it in [&one, &again] {
            assert_eq!((first(it, paper), first(it, &format!("{table}#end"))), (Some(1), Some(2)));
            assert_eq!(first(it, "https://docs.example/paper/new"), Some(1), "as the papers beside it");
            assert_eq!(first(it, "https://docs.example/"), Some(2), "as the last one there");
            assert_eq!(first(it, "https://other.example/"), Some(8));
            assert_eq!(it.icons.len(), 3, "the one of before is gone");
        }
        // One that no page has any more goes.
        assert!(one.has_icon(paper, &png(2)).unwrap().iter().any(|(_, bytes)| bytes.is_none()));
        assert_eq!(one.icons.len(), 2);
        for n in 0..200 {
            let at = format!("https://s{n}.example/");
            one.came(&at, "", 4).unwrap();
            one.has_icon(&at, &png(256 + n)).unwrap();
        }
        let all: usize = one.icons.values().map(|it| it.0.bytes.len()).sum();
        assert_eq!(all, 202 * 4096, "200 of them take 0.8 MB");
    }

    #[test]
    fn who_signed_in_is_not_kept() {
        let mut known = Known::default();
        for address in ["https://me:secret@bank.example/", "file:///C:/notes.html", "about:blank"] {
            assert_eq!(known.came(address, "", 0), None, "{address}");
        }
        let long = format!("https://shop.example/back?token={}", "x".repeat(300));
        known.came(&long, "Shop", 0).unwrap();
        assert_eq!(known.sites(0, 1)[0].address, "https://shop.example/back");
    }

    #[test]
    fn a_password_that_an_older_nova_kept_in_an_address_goes_and_the_page_stays() {
        let own = |times, last| Some(Own { times, last });
        let mut all: Vec<_> = [
            ("https://a.example/in?name=ada&Password=tiger", 2, 7),
            ("https://a.example/in", 1, 5),
            ("https://b.example/?user%5Bpassword%5D=tiger#pw", 1, 6),
            ("https://c.example/#/go?pwd=tiger", 1, 6),
            ("https://d.example/find?q=password&passport=9&compass=n", 1, 6),
            ("https://e.example/?pass=mine", 1, 6),
        ]
        .map(|(address, times, last)| Visit { address: address.into(), times, last, ..Visit::default() })
        .into();
        all[0].own = own(1, 7);
        all[5].mark = Some(String::new());
        let was = serde_json::to_vec(&all).unwrap();
        let mut one = Known::read(&[(PIECE.into(), was)]);
        let files: Vec<_> = one.cuts_passwords().unwrap().into_iter().map(|(name, it)| (name.to_owned(), it)).collect();
        assert!(!files.iter().any(|(_, it)| String::from_utf8_lossy(it).contains("tiger")), "it is still on the disk");
        let mut again = Known::read(&files);
        assert_eq!(again.all, one.all);
        let mut there: Vec<_> = again.all.keys().cloned().collect();
        there.sort();
        assert_eq!(
            there,
            [
                "https://a.example/in",
                "https://b.example/",
                "https://c.example/",
                "https://d.example/find?q=password&passport=9&compass=n",
                "https://e.example/?pass=mine"
            ]
        );
        let it = &again.all["https://a.example/in"];
        assert_eq!((it.times, it.last, it.own), (3, 7, own(2, 7)));
        assert!(again.cuts_passwords().is_none(), "the next start writes nothing");
    }

    /// As the tab does that an older Nova left open there, and as another browser and a mark that is taken off again can.
    #[test]
    fn no_password_comes_into_the_history_again() {
        let old = "https://a.example/in?password=tiger";
        let mut one = known(&[("https://a.example/in", "Sign in", 1, 5)]);
        let mut wrote = vec![];
        wrote.extend(one.came(old, "has tiger", 6));
        wrote.extend(one.called(old, "tiger again"));
        assert_eq!((one.all.len(), one.all["https://a.example/in"].times), (1, 2));
        assert_eq!(one.all["https://a.example/in"].title, "Sign in");
        let theirs =
            Page { address: old.replace("a.ex", "b.ex"), title: "tiger".into(), times: 1, last: 3, folder: None };
        wrote.extend(one.brought(vec![theirs], 7).0);
        for file in wrote.iter().flatten() {
            assert!(!String::from_utf8_lossy(&file.1).contains("tiger"), "{file:?}");
        }
        one.marks(old, "Mine", true).unwrap();
        one.all.get_mut(old).unwrap().times = 1;
        let files = one.marks(old, "Mine", false).unwrap();
        assert!(!files.iter().any(|(_, it)| String::from_utf8_lossy(it).contains("tiger")));
    }

    #[test]
    fn another_browser_that_kept_a_password_brings_its_visits_once() {
        let theirs = |end: &str| Page {
            address: format!("https://a.example/in{end}"),
            title: "tiger".into(),
            folder: None,
            times: 5,
            last: 3,
        };
        let mut one = Known::default();
        _ = one.brought(vec![theirs("?password=tiger"), theirs("#pwd=tiger")], 7);
        let first = one.all.clone();
        assert_eq!((first.len(), first["https://a.example/in"].times), (1, 5));
        _ = one.brought(vec![theirs("?password=tiger")], 8);
        assert_eq!(one.all, first, "the same once more changes nothing");
    }

    #[test]
    fn the_name_of_a_password_is_found_however_the_address_writes_it() {
        for end in [
            "user%5Bpass%5D=x",
            "login%5bpwd%5d=x",
            "%70assword=x",
            "a=1&PW=x",
            "next=%2Fin%3Fpassword%3Dx",
            "next=password%3Dx",
            "userPwd=x",
            "KENNWORT=x",
            "%6Bennwort=x",
            "p%77=x",
        ] {
            assert!(names_a_password(&format!("https://a.example/in?{end}")), "{end}");
        }
        for end in ["passport=9", "compass=n", "q=password", "100%", "a=%zz", "q=%e2%82"] {
            assert!(!names_a_password(&format!("https://a.example/in?{end}")), "{end}");
        }
        assert!(!names_a_password("https://a.example/password=1"));
    }

    #[test]
    fn the_title_of_a_page_that_had_a_password_in_its_address_goes_too() {
        let it =
            |address: &str| Visit { address: address.into(), title: "has tiger".into(), times: 1, ..Visit::default() };
        let all = [it("https://a.example/in?password=tiger")];
        let mut one = Known::read(&[(PIECE.into(), serde_json::to_vec(&all).unwrap())]);
        let files = one.cuts_passwords().unwrap();
        assert!(!files.iter().any(|(_, it)| String::from_utf8_lossy(it).contains("tiger")));
        assert!(one.like("tiger", 0, 9).is_empty());
        one.came("https://a.example/in", "Sign in", 2).unwrap();
        assert_eq!(one.all["https://a.example/in"].title, "Sign in");
    }

    #[test]
    fn it_is_the_same_after_a_restart_and_never_grows_for_ever() {
        let mut one = known(&[("https://a.example/", "A", 5, 7)]);
        let files = one.called("https://a.example/#top", "Better").unwrap();
        let named = |all: Files| all.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect::<Vec<_>>();
        let again = Known::read(&named(files));
        assert_eq!(again.all, one.all);
        assert_eq!(again.all["https://a.example/"].title, "Better");
        let many = |from: usize, to: usize| {
            let new = |n| Visit { address: format!("https://b.example/{n}"), times: 1, last: 8, ..Visit::default() };
            (from..to).map(new).collect::<Vec<_>>()
        };
        let mut disk = HashMap::from([(PIECE.to_owned(), serde_json::to_vec(&many(0, MOST)).unwrap())]);
        let mut one = Known::read(&disk.clone().into_iter().collect::<Vec<_>>());
        (0..5).for_each(|_| disk.extend(named(one.came("https://a.example/", "A", 9).unwrap())));
        for new in many(MOST, MOST + FEW + 50) {
            disk.extend(named(one.came(&new.address, "", 8).unwrap()));
        }
        assert_eq!(one.all.len(), MOST);
        let mut again = Known::read(&disk.into_iter().collect::<Vec<_>>());
        again.all.retain(|address, _| one.all.contains_key(address));
        assert_eq!(again.all, one.all, "nothing of it is lost between the two files");
        assert!(one.all.values().any(|v| v.times == 5), "what is used most stays");
        assert!(Known::read(&[(PIECE.into(), b"broken".to_vec())]).all.is_empty());
    }

    #[test]
    fn what_i_marked_is_found_by_its_folder_and_never_goes_by_itself() {
        let page = |address: &str, folder: Option<&str>, times| Page {
            address: address.into(),
            title: "Loaf".into(),
            folder: folder.map(Into::into),
            times,
            last: 5,
        };
        let mut one = known(&[("https://a.example/", "A", 2, 9)]);
        let all = [page("https://bread.example/#loaf", Some("Recipes"), 0), page("https://a.example/", None, 40)];
        let (files, marked, other) = one.brought(all.to_vec(), 9);
        assert_eq!((marked, other), (1, 1));
        let disk: Vec<_> = files.unwrap().into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect();
        let mut again = Known::read(&disk);
        assert_eq!(again.all, one.all);
        assert_eq!(again.like("recipes loaf", 9, 9)[0].address, "https://bread.example/#loaf");
        assert_eq!((&*again.all["https://a.example/"].title, again.all["https://a.example/"].times), ("A", 40));
        again.brought(all.to_vec(), 9);
        assert_eq!(again.all, one.all, "the same once more changes nothing");
        (0..MOST).for_each(|n| _ = again.came(&format!("https://b.example/{n}"), "", 9));
        assert!(again.is_marked("https://bread.example/#loaf") && again.all.len() == MOST);
        let many = (0..MOST + 50).map(|n| page(&format!("https://c.example/{n}"), Some(""), 0));
        again.brought(many.collect(), 9);
        assert_eq!(again.all.len(), MOST, "also when all of them are marked");
        // Into another folder and out of it, and it is found there after a restart.
        let disk = |files: Files| files.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect::<Vec<_>>();
        let files = one.puts("https://bread.example/#loaf", "Baking").unwrap();
        let names = |one: &Known| one.marked().map(|it| it.0.to_owned()).collect::<Vec<_>>();
        assert_eq!((names(&one), names(&Known::read(&disk(files)))), (vec!["Baking".into()], vec!["Baking".into()]));
        assert_eq!(one.marked_like("baking", 9, 9).len(), 1);
        assert!(one.marked_like("recipes", 9, 9).is_empty() && one.puts("https://a.example/", "Baking").is_none());
        // Marked by hand, and not any more: also after a restart.
        one.marks("https://a.example/", "A", true);
        one.marks("https://a.example/", "A", false);
        let files = one.marks("https://bread.example/#loaf", "Loaf", false).unwrap();
        let disk: Vec<_> = files.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect();
        assert_eq!(Known::read(&disk).all.keys().collect::<Vec<_>>(), ["https://a.example/"]);
    }

    /// A page asks for them with each step of its loading line.
    #[test]
    fn bookmarks_are_put_in_order_once_and_again_only_when_one_changes() {
        let bread = "https://bread.example/";
        let mut one = Known::default();
        let sorts = |one: &Known| {
            let before = SORTS.get();
            (0..9).for_each(|_| _ = (one.has_marks(), one.marked().count(), one.within("").count()));
            let names = one.marked().flat_map(|it| one.within(it.0)).chain(one.within("")).map(|it| &*it.title);
            (names.map(str::to_owned).collect::<Vec<_>>().join(" "), SORTS.get() - before)
        };
        assert_eq!(sorts(&one), (String::new(), 1));
        one.marks(bread, "Loaf", true);
        one.marks("https://a.example/", "Milk", true);
        assert_eq!(sorts(&one), ("Loaf Milk".into(), 1));
        // Whoever goes anywhere changes none of them.
        one.came(bread, "Loaf", 5);
        one.came("https://b.example/", "B", 5);
        one.called("https://b.example/", "Other");
        assert_eq!(sorts(&one), ("Loaf Milk".into(), 0));
        one.called(bread, "Rye");
        assert_eq!(sorts(&one), ("Milk Rye".into(), 1));
        one.came(bread, "Bread", 6);
        assert_eq!(sorts(&one), ("Bread Milk".into(), 1));
        one.puts("https://a.example/", "Shop");
        assert_eq!(sorts(&one), ("Milk Bread".into(), 1));
        let page = |n| Page {
            address: format!("https://c.example/{n}"),
            title: "C".into(),
            folder: Some(String::new()),
            times: 9,
            last: 9,
        };
        one.brought(vec![page(0)], 9);
        assert_eq!(sorts(&one), ("Milk Bread C".into(), 1));
        one.brought((1..MOST).map(page).collect(), 9);
        assert_eq!((sorts(&one).1, one.all.len()), (1, MOST));
        // There is no room for all, so the least of them goes, and out of its folder.
        one.marks(bread, "", false);
        one.came("https://d.example/", "D", 9);
        one.marks("https://d.example/", "D", true);
        assert_eq!(
            one.within("").count() + one.within("Shop").count(),
            one.all.values().filter(|it| it.mark.is_some()).count()
        );
        one.marks(bread, "", false);
        assert!(one.within("").all(|it| it.address != bread));
    }

    #[test]
    fn half_an_address_means_the_site_and_behind_its_name_a_page_of_it() {
        let known = known(&[
            ("https://github.example/", "Code", 1, 0),
            ("https://github.example/shop/pay", "Pay", 9, 0),
            ("http://localhost:3000/cart", "Cart", 2, 0),
            ("https://www.shop.example/Sale", "Sale", 1, 0),
        ]);
        let meant = |typed| known.meant(typed, 0).map(|v| &*v.address);
        assert_eq!(meant("git"), Some("https://github.example/"), "the site, though a page of it is used more");
        assert_eq!(meant("GitHub.example/sh"), Some("https://github.example/shop/pay"));
        assert_eq!(meant("localhost"), Some("http://localhost:3000/cart"), "the only one there");
        assert_eq!(meant("https://www.sho"), Some("https://www.shop.example/Sale"));
        for whole in ["github.example", "github.example/", "github.example/shop/pay", "hub", "git hub", "", "x"] {
            assert_eq!(meant(whole), None, "{whole:?}");
        }
        assert_eq!(rest("sho", "https://www.shop.example/Sale"), Some("p.example/Sale"));
    }

    /// In the morning the one goes to the news, and in the evening to the films.
    #[test]
    fn two_letters_mean_where_one_goes_at_this_hour() {
        let half_past_eight =
            Local::now().date_naive().and_hms_opt(8, 30, 0).unwrap().and_local_timezone(Local).unwrap();
        let morning = half_past_eight.timestamp_millis();
        let evening = morning + 12 * 3_600_000;
        let mut known = Known::default();
        for day in (1..=9).rev() {
            known.came("https://films.example/", "Films", evening - day * DAY);
            known.came("https://films.example/", "Films", evening - day * DAY + 1);
            known.came("https://finance.example/", "Finance", morning - day * DAY);
        }
        let meant = |known: &Known, now| known.meant("fi", now).map(|v| v.site().to_owned());
        assert_eq!(meant(&known, morning).as_deref(), Some("finance.example"));
        assert_eq!(meant(&known, evening).as_deref(), Some("films.example"));
        assert_eq!(known.sites(morning, 1)[0].site(), "finance.example", "and it stands first on a new tab");
        let files = known.came("https://finance.example/", "Finance", morning).unwrap();
        let disk: Vec<_> = files.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect();
        assert_eq!(meant(&Known::read(&disk), morning).as_deref(), Some("finance.example"), "also after a restart");
        // One visit alone at some hour turns nothing round.
        known.came("https://fish.example/", "Fish", morning);
        assert_eq!(meant(&known, morning).as_deref(), Some("finance.example"));
    }

    /// Ten thousand addresses and one letter: what the window does for it in less than a picture of the screen.
    #[test]
    fn ten_thousand_addresses_keep_nobody_waiting() {
        let all: Vec<_> = (0..MOST)
            .map(|n| Visit {
                address: format!(
                    "https://{}{}.example/page/{n}?from=somewhere",
                    char::from(b'a' + (n % 26) as u8),
                    n % 900
                ),
                title: format!("What page {n} says of itself"),
                times: 1 + n as u32 % 7,
                last: n as Ms,
                ..Visit::default()
            })
            .collect();
        let mut known = Known::read(&[(PIECE.into(), serde_json::to_vec(&all).unwrap())]);
        let least = |does: &mut dyn FnMut()| {
            let one = |_| {
                let at = std::time::Instant::now();
                does();
                at.elapsed().as_secs_f64() * 1000.0
            };
            (0..9).map(one).fold(f64::MAX, f64::min)
        };
        let letter = least(&mut || {
            assert_eq!(known.like("s", 0, 7).len(), 7);
            assert!(known.meant("s", 0).is_some());
        });
        let visit = least(&mut || drop(known.came("https://b1.example/page/1?from=somewhere", "", 9).unwrap()));
        println!("a letter {letter:.2} ms, a visit {visit:.2} ms");
        assert!(letter < 16.0 && visit < 16.0, "a letter {letter:.2} ms, a visit {visit:.2} ms");
    }
}
