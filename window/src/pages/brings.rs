//! What the person has in another browser comes into Nova: the pages they marked and the sites they use most, and out of a
//! file that they saved and choose here, their passwords too. All of it behind one button, among the websites.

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
/// The same on a new tab, over which the settings can lie with theirs.
const FIRST: &str = "bring-first";
/// Something came over, or the person closed the line that offers it.
pub(super) const DONE: &str = "brought-over";

#[derive(Default)]
pub(super) struct Brings {
    /// So many are read now.
    pub comes: usize,
    /// It lies there that agents may look up where the person was.
    shown: bool,
    done: bool,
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
        Self { shown: has(MAY), done: has(DONE), left_before: left, ..Self::default() }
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
    let post = nova.post();
    std::thread::spawn(move || {
        let it = get();
        post.send(move |n: &mut Nova| {
            mine(n).comes -= 1;
            match it {
                Ok(it) => then(n, it),
                Err(why) => n.no_way(sign, why),
            }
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
            asks(n, format!("Bring in your {what}?"), name(&file), Some(file), it);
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
    if lost == 0 { new } else { format!("{new}, {lost} did not fit") }
}

/// The key store has only so much room for one site. What did not fit is still where it came from.
pub(super) fn not_all(nova: &mut Nova, lost: usize) {
    let lost = count(lost, "passwords");
    nova.tell(format!("{lost} did not fit into the key store of this computer. The file is still where it was"));
}

/// Nothing of it is kept before the person says so.
pub(super) fn asks(nova: &mut Nova, title: String, from: String, file: Option<PathBuf>, it: Brought) {
    let marked = it.pages.iter().filter(|it| it.folder.is_some()).count();
    let (new, left) = it.logins.as_ref().map_or((0, 0), |(all, left)| (all.len(), *left));
    let comes = [(new, "passwords"), (marked, "bookmarks"), (it.pages.len() - marked, "pages")];
    let comes: Vec<_> = comes.into_iter().filter(|it| it.0 > 0).map(|(many, what)| count(many, what)).collect();
    let sign = if file.is_some() { Icon::FileText } else { Icon::Globe };
    if comes.is_empty() {
        return nova.no_way(sign, format!("There is nothing in {from} that Nova can bring in."));
    }
    let mut stays: Vec<_> = it.stays.iter().map(|(what, many)| count(*many, what)).collect();
    if left > 0 {
        stays.push(format!("{} of no website", count(left, "passwords")));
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
        yes: if file.is_some() { "Bring in" } else { "Bring over" },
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
    let many = all.len();
    signed::seals(nova, move |n, opened| match opened.and_then(|()| signed::logins(n).keep_all(all)) {
        Err(why) => yes.ends(n, Err(why)),
        Ok((new, lost)) => {
            signed::doors(n, &new);
            set_up::came(n, many - lost, None);
            pages(n, it.pages);
            if lost > 0 {
                not_all(n, lost);
            } else if let Some(file) = file.filter(|_| yes.along) {
                throws(n, &file);
            }
            yes.ends(n, Ok(()));
        }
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
        nova.keep(DONE, Some(b"1".to_vec()));
    }
}

pub(super) fn throws(nova: &mut Nova, file: &Path) {
    // The Trash of whoever runs the tests is not for them.
    #[cfg(test)]
    let done = std::fs::rename(file, file.with_extension("thrown")).map_err(|why| why.to_string());
    #[cfg(not(test))]
    let done = nova_pages::others::throw_away(file);
    if done.is_err() {
        nova.tell(format!("{} is still where it was.", name(file)));
    }
}

pub(super) fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// At the heading of the websites, or among what one can add while there are none.
pub(super) fn button(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let comes = seen(nova).brings.comes;
    ui!(retain doc, at =>
        <button id={BUTTON} class="act bare need-quiet" aria-haspopup="dialog" aria-busy={(comes > 0).to_string()} on:click={press(|n| set_up::open(n, BUTTON, true))}><i:plus/>"Bring over from a browser"</button>
    )
}

/// Whether a new tab offers it: to somebody who begins with Nova, until something came over or they close the line. What is
/// open at it stays, with its ticks.
pub(super) fn first(nova: &Nova) -> bool {
    let web = seen(nova);
    set_up::is_open(nova) || !web.brings.done && web.known.is_new()
}

/// One quiet line under the kinds, where the bookmarks will stand.
pub(super) fn line(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    ui!(retain doc, at =>
        <div class="bring-first">
            <button id={FIRST} class="act bare" aria-haspopup="dialog" on:click={press(|n| set_up::open(n, FIRST, false))}><i:plus/>"Set up this computer"</button>
            <button id="bring-never" class="icon" title="Close" aria-label="Close, Set up this computer" on:click={press(done)}><i:x/></button>
        </div>
    )
}

/// The same, among what one can add.
pub fn ends(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let alone = signed::sites(nova).is_empty();
    ui!(retain doc, at => <span>if alone { {|doc: &mut Document, at| button(doc, at, nova)} }</span>)
}

/// In the settings, as long as there is something of it, or it can come back.
pub fn imported(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let known = &seen(nova).known;
    let (many, gone) = (known.imported(), known.has_forgotten());
    let line = ui!(retain doc, at =>
        <div>if many > 0 || gone {
            <div class="settings-line"><span>"Imported history"</span>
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
        line: format!("{} go. Bookmarks stay.", count(seen(nova).known.imported(), "pages")),
        yes: "Remove",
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
