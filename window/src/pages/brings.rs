//! What the person has in another browser comes into Nova: the pages they marked and the sites they use most, and out of a
//! file that they saved and choose here, their passwords too. All of it behind one button, among the websites.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use nova_model::ThingId;
use nova_pages::others::{Brought, Page, from_file};
use stencil_ui::{Document, NodeId, ui};
use stencil_window::system::OpenDialog;

use super::{page, seen, set_up, signed, web};
use crate::float::{Ask, Yes};
use crate::nova::{Nova, now};
use crate::press::press;
use crate::start::Icon;

#[cfg(target_os = "macos")]
macro_rules! bin {
    () => {
        "Trash"
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! bin {
    () => {
        "Recycle Bin"
    };
}
pub(super) use bin;
const BUTTON: &str = "bring-over";
/// Something came over. An older Nova wrote it as well when somebody closed the line that offered it.
pub(super) const DONE: &str = "brought-over";

#[derive(Default)]
pub(super) struct Brings {
    /// So many are read now.
    pub comes: usize,
    /// It lies there that agents may look up where the person was.
    shown: bool,
    done: bool,
    /// The browsers of which nothing came because something went wrong. The next start still knows it.
    missing: BTreeSet<String>,
    pub set_up: set_up::SetUp,
    /// The file with passwords that came over and still lies there, and the one of the time before.
    pub left: Option<set_up::Left>,
    pub left_before: Option<set_up::Left>,
    #[cfg(all(test, target_os = "macos"))]
    pub signs: super::sign_ins::SignsIn,
    /// Whose browsers these are, where they put what one downloads, and what Nova asked them for, in a test.
    #[cfg(test)]
    pub home: Option<PathBuf>,
    #[cfg(test)]
    pub downloads: Option<PathBuf>,
    #[cfg(test)]
    pub opened: Vec<(&'static str, &'static str)>,
}

/// The engine looks whether this is there: see `visits.rs` of `nova-host`.
const MAY: &str = "agents-see-visits";

fn mine(nova: &mut Nova) -> &mut Brings {
    &mut web(nova).brings
}

impl Brings {
    pub fn read(kept: &[(String, Vec<u8>)]) -> Self {
        let has = |what: &str| kept.iter().any(|(name, _)| name == what);
        let left = kept.iter().find(|it| it.0 == set_up::LEFT).and_then(|it| serde_json::from_slice(&it.1).ok());
        let done = kept.iter().find(|it| it.0 == DONE).map(|it| String::from_utf8_lossy(&it.1));
        // Behind the 1 that an older Nova wrote alone.
        let missing = done.iter().flat_map(|it| it.split_whitespace().skip(1)).map(String::from).collect();
        Self { shown: has(MAY), done: done.is_some(), missing, left_before: left, ..Self::default() }
    }
}

/// The engine hears of the setting by a file.
pub(super) fn tells(nova: &mut Nova) {
    set_up::turn(nova);
    let on = nova.desk.shows_visits();
    if seen(nova).brings.shown != on {
        mine(nova).shown = on;
        nova.keep(MAY, on.then(|| b"1".to_vec()));
    }
}

/// A window that only pretends looks into nobody's browser.
#[cfg_attr(test, allow(clippy::unnecessary_wraps))]
pub(super) fn home(nova: &Nova) -> Option<PathBuf> {
    #[cfg(test)]
    return seen(nova).brings.home.clone();
    #[cfg(not(test))]
    if nova.pretend { None } else { std::env::home_dir() }
}

/// Beside the window, for a browser of many years takes a while.
fn reads(
    nova: &mut Nova,
    sign: Icon,
    get: impl FnOnce() -> Result<Brought, String> + Send + 'static,
    then: impl FnOnce(&mut Nova, Brought) + Send + 'static,
) {
    mine(nova).comes += 1;
    let (post, by) = (nova.post(), nova.by());
    std::thread::spawn(move || {
        let it = get();
        post.send(move |n: &mut Nova| {
            mine(n).comes -= 1;
            n.as_pressed(by, |n| match it {
                Ok(it) => then(n, it),
                Err(why) => n.no_way(sign, why),
            });
        });
    });
}

pub(super) fn chooses(nova: &mut Nova) {
    nova.choose(OpenDialog::default(), |n, all| {
        if let Some(file) = all.into_iter().next() {
            brings(n, file);
        }
    });
}

/// A file that a browser saved, chosen here or given to a talk.
pub fn brings(nova: &mut Nova, file: PathBuf) {
    let from = file.clone();
    reads(
        nova,
        Icon::FileText,
        move || from_file(&from),
        move |n, it| {
            let what = match () {
                () if it.logins.is_some() => "passwords",
                () if it.pages.iter().any(|it| it.folder.is_some()) => "bookmarks",
                () => "history",
            };
            asks(n, format!("Import your {what}?"), name(&file), Some(file), it);
        },
    );
}

/// `1 bookmark`, `1,200 bookmarks`.
pub(super) fn count(many: usize, what: &str) -> String {
    let mut digits = many.to_string();
    for at in (1..digits.len()).rev().filter(|at| (digits.len() - at) % 3 == 0).collect::<Vec<_>>() {
        digits.insert(at, ',');
    }
    format!("{digits} {}", if many == 1 { what.strip_suffix('s').unwrap_or(what) } else { what })
}

/// `184 passwords`, and how many the key store here did not take.
pub(super) fn fitted(new: usize, lost: usize) -> String {
    let new = count(new, "passwords");
    if lost == 0 { new } else { format!("{new}, {lost} couldn't be saved") }
}

/// What was not replaced, because a recovery code may open it.
pub(super) fn coded_says(many: usize) -> String {
    let need = if many == 1 { "needs" } else { "need" };
    format!("{} you saved before {need} your recovery code", count(many, "passwords"))
}

/// The key store has only so much room for one site, and of some that were here before nobody knows whether they open. What
/// is not here for sure is still where it came from. Gives whether there is any.
pub(super) fn not_all(nova: &mut Nova, took: &nova_pages::Took) -> bool {
    let says = |many: usize| count(many, "passwords");
    let why = match (took.lost, took.coded.len(), took.unsure) {
        (0, 0, 0) => return false,
        (0, 0, unsure) => format!("{} you saved before can't be checked now", says(unsure)),
        (0, coded, _) => {
            // It says what the reset means for them. Where many are kept they are counted only after this.
            web(nova).locks.reset = false;
            nova.tell(format!("{}. Enter it, then import the file again.", coded_says(coded)));
            return true;
        }
        (lost, ..) => format!("{} couldn't be saved", says(lost)),
    };
    nova.tell(format!("{why}. Keep the file, and import it again later."));
    true
}

/// Nothing of it is kept before the person says so.
pub(super) fn asks(nova: &mut Nova, title: String, from: String, file: Option<PathBuf>, it: Brought) {
    let marked = it.pages.iter().filter(|it| it.folder.is_some()).count();
    let (new, left) = it.logins.as_ref().map_or((0, 0), |(all, left)| (all.len(), *left));
    let comes = [(new, "passwords"), (marked, "bookmarks"), (it.pages.len() - marked, "pages")];
    let comes: Vec<_> = comes.into_iter().filter(|it| it.0 > 0).map(|(many, what)| count(many, what)).collect();
    let sign = if file.is_some() { Icon::FileText } else { Icon::Globe };
    if comes.is_empty() {
        return nova.no_way(sign, format!("Nothing to import from {from}."));
    }
    let mut stays: Vec<_> = it.stays.iter().map(|(what, many)| count(*many, what)).collect();
    if left > 0 {
        stays.push(format!("{} without a website", count(left, "passwords")));
    }
    let one = it.stays.iter().map(|it| it.1).sum::<usize>() + left == 1;
    let stays = (!stays.is_empty())
        .then(|| format!("{} {} in the file", stays.join(" and "), if one { "stays" } else { "stay" }));
    let line = file.is_some().then_some(from).into_iter().chain(comes).chain(stays).collect::<Vec<_>>().join(", ");
    nova.yes_or_no(Ask {
        sign,
        title,
        line,
        along: it.logins.is_some().then_some(concat!("Move the file to the ", bin!())),
        yes: "Import",
        does: Box::new(move |n, yes| comes_in(n, file, it, yes)),
        ..Ask::default()
    });
}

/// Passwords straight into the key store, and before the pages: when that does not open, nothing came.
fn comes_in(nova: &mut Nova, file: Option<PathBuf>, it: Brought, yes: Yes) {
    let Some((all, _)) = it.logins else {
        pages(nova, it.pages);
        return yes.ends(nova, Ok(()));
    };
    let marked = it.pages;
    signed::opens(nova, move |n, opened| match opened {
        Err(why) => yes.ends(n, Err(why)),
        Ok(()) => signed::takes_in(n, all, move |n, took| match took {
            Err(why) => yes.ends(n, Err(why)),
            Ok(took) => {
                set_up::came(n, took.new.len(), None);
                pages(n, marked);
                if !not_all(n, &took)
                    && let Some(file) = file.filter(|_| yes.along)
                {
                    throws(n, &file);
                }
                yes.ends(n, Ok(()));
            }
        }),
    });
}

pub(super) fn pages(nova: &mut Nova, all: Vec<Page>) {
    done(nova);
    if !all.is_empty() {
        let (files, ..) = web(nova).known.brought(all, now());
        keeps(nova, files);
    }
}

pub(super) fn keeps(nova: &Nova, files: Option<super::known::Files>) {
    files.into_iter().flatten().for_each(|(name, bytes)| nova.keep(name, Some(bytes)));
}

pub(super) fn done(nova: &mut Nova) {
    if !std::mem::replace(&mut mine(nova).done, true) {
        keeps_done(nova);
    }
}

fn keeps_done(nova: &Nova) {
    let its = &seen(nova).brings;
    let all = its.missing.iter().fold("1".to_owned(), |all, it| format!("{all} {it}"));
    nova.keep(DONE, Some(all.into_bytes()));
}

/// Nothing of this browser came because something went wrong, or now it did come.
pub(super) fn misses(nova: &mut Nova, name: &str, yes: bool) {
    let all = &mut mine(nova).missing;
    let changed = if yes { all.insert(name.into()) } else { all.remove(name) };
    // Until something came nobody says that it is done.
    if changed && seen(nova).brings.done {
        keeps_done(nova);
    }
}

pub fn misses_one(nova: &Nova, name: &str) -> bool {
    seen(nova).brings.missing.contains(name)
}

/// Of these nothing came, as far as they are here.
fn missing(nova: &Nova) -> bool {
    let all = &seen(nova).brings.missing;
    !all.is_empty() && (set_up::here(nova).next().is_none() || set_up::here(nova).any(|it| all.contains(it)))
}

pub(super) fn throws(nova: &mut Nova, file: &Path) {
    // The Trash of whoever runs the tests is not for them.
    #[cfg(test)]
    let done = std::fs::rename(file, file.with_extension("thrown")).map_err(|why| why.to_string());
    #[cfg(not(test))]
    let done = nova_pages::others::throw_away(file);
    if done.is_err() {
        nova.tell(format!("{} wasn't moved.", name(file)));
    }
}

pub(super) fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// At the heading of the websites, or among what one can add while there are none.
pub(super) fn button(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let comes = seen(nova).brings.comes;
    ui!(retain doc, at =>
        <button id={BUTTON} class="act bare need-quiet" aria-haspopup="dialog" aria-busy={(comes > 0).to_string()} on:click={press(|n| set_up::open(n, BUTTON, true))}><i:plus/>"Import from a browser"</button>
    )
}

/// How it stands with what is in other browsers: it came, or nothing did and there is no asking for it, for the person said
/// so or has settled in here without.
#[derive(Clone, Copy, PartialEq)]
pub enum Came {
    Not,
    Asked,
    Yes,
}

pub fn came(nova: &Nova) -> Came {
    let web = seen(nova);
    match web.brings.done {
        _ if missing(nova) => Came::Not,
        true if web.known.has_marks() || web.known.imported() > 0 || set_up::has_all(nova) => Came::Yes,
        true => Came::Asked,
        false if !web.known.is_new() => Came::Asked,
        false => Came::Not,
    }
}

/// The same, among what one can add.
pub fn ends(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let alone = signed::sites(nova).is_empty();
    ui!(retain doc, at => <span>if alone { {|doc: &mut Document, at| button(doc, at, nova)} }</span>)
}

pub const IMPORTED: &str = "Imported history";

/// There is some that can go.
pub fn has_imported(nova: &Nova) -> bool {
    seen(nova).known.imported() > 0
}

/// In the settings, as long as there is something of it, or it can come back.
pub fn imported(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let known = &seen(nova).known;
    let (many, gone) = (known.imported(), known.has_forgotten());
    let line = ui!(retain doc, at =>
        <div>if many > 0 || gone {
            <div class="settings-line"><span>{IMPORTED}</span>
                if many > 0 { <button id="forget-imported" class="act" aria-label="Remove imported history" on:click={press(forgets)}>"Remove"</button> }
                else { <button id="remember-imported" class="act" aria-label="Undo, Remove imported history" on:click={press(remembers)}>{nova_desk::words::UNDO}</button> }
            </div>
        }</div>
    );
    #[cfg(target_os = "macos")]
    super::sign_ins::undo(doc, at);
    line
}

fn remembers(nova: &mut Nova) {
    let files = web(nova).known.remembers();
    keeps(nova, files);
}

fn forgets(nova: &mut Nova) {
    nova.yes_or_no(Ask {
        sign: Icon::Clock,
        title: "Remove imported history?".into(),
        line: format!("Removes {}. Bookmarks are kept.", count(seen(nova).known.imported(), "pages")),
        yes: "Remove",
        grave: true,
        does: Box::new(|n, yes| {
            let files = web(n).known.forgets_imported();
            keeps(n, files);
            yes.ends(n, Ok(()));
        }),
        ..Ask::default()
    });
}

// The person's own bookmarks.

/// Whether this page is marked. Nothing where it cannot be: only pages of the web, and only the person's.
pub fn marked(nova: &Nova, thing: ThingId) -> Option<bool> {
    let page = page(nova, thing).filter(|it| it.mine && it.address.starts_with("http"))?;
    Some(seen(nova).known.is_marked(&page.address))
}

pub fn marks(nova: &mut Nova, thing: ThingId, on: bool) {
    let Some((address, title)) = page(nova, thing).map(|it| (it.address.clone(), it.title.clone())) else { return };
    let files = web(nova).known.marks(&address, &title, on);
    keeps(nova, files);
}
