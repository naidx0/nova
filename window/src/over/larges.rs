//! Several large windows of one program. Each has a desk and a folder of its own, and none of them is the first: what a
//! person sets counts for all, one that is closed gives what was typed there to another, and when Nova ends all of them
//! open again at the next start.

use std::path::{Path, PathBuf};
use std::{fs, io};

use nova_desk::{Desk, Ground, Moved, SHARED, TabId, View};
use nova_model::ThingId;
use stencil_window::Host;

use super::{Large, both};
use crate::disk::Lies;
use crate::nova::{Nova, Post, Start, lies, now};
use crate::pages;
use crate::start::{self, Window};
use crate::stood;

/// Where the window lies that every Nova has.
const FIRST: u32 = 1;
/// What says that somebody left a window there.
const PLACES: &str = "places";
/// Before the number of a folder with the words of a window that is gone, until another one has them.
const WORDS: &str = "words-";
const NOT_KEPT: &str = "The tab stays: what is in it cannot be kept, for the disk takes nothing";

fn folder(data: &Path, no: u32) -> PathBuf {
    lies(data, false, no).own
}

/// Where it stands lies with its work, and that of the first one beside all of it.
fn stands(data: &Path, no: u32) -> PathBuf {
    if no == FIRST { data.into() } else { folder(data, no) }
}

pub const PART: &str = "Move to its own window";
/// The same where more than one thing stands in the tab: all of it goes.
pub const PART_ALL: &str = "Move the tab to its own window";

/// Whether this tab can go into a window of its own. The only one is in one already, and Nova's talk is in each of them.
pub fn can_part(nova: &Nova, id: TabId) -> bool {
    nova.desk.tabs().len() > 1 && can_go(nova, id)
}

/// Whether it can go into another window that is there.
fn can_go(nova: &Nova, id: TabId) -> bool {
    let stays = |it: &View| pages::allow::is(*it) || it.thing().is_some_and(|it| !pages::can_go(nova, it));
    !nova.small
        && nova
            .desk
            .tabs()
            .iter()
            .find(|it| it.id == id)
            .is_some_and(|it| !stays(&it.main) && !it.inside.iter().any(stays))
}

/// This tab goes into a large window of its own, which comes to the front beside this one.
pub fn part(nova: &mut Nova, id: TabId) {
    comes(nova, id, stood::beside);
}

/// The same for one that was pulled out of this window: the new one is under the hand, with its first tab where this one
/// was let go, so far right and down of the corner of this one.
pub fn part_at(nova: &mut Nova, id: TabId, at: (f32, f32)) {
    comes(nova, id, move |host, ground| stood::under(host, ground, at));
}

fn comes(nova: &mut Nova, id: TabId, stands: impl FnOnce(&Host, Ground) -> stood::Stood + 'static) {
    match parts(nova, id) {
        Ok(Some(new)) => {
            let ground = nova.desk.ground();
            nova.system(move |host| {
                let stood = stands(host, ground);
                opens(host, new, Some(stood));
            });
        }
        Ok(None) => {}
        Err(why) => nova.tell(format!("Nova could not open another window: {why}")),
    }
}

/// The other window with the tab in it. Nothing leaves this one before that one is there.
pub fn parts(nova: &mut Nova, id: TabId) -> Result<Option<Nova>, String> {
    if !can_part(nova, id) {
        return Ok(None);
    }
    let free = |no: &u32| !folder(&nova.data, *no).join(PLACES).exists();
    let no = both(|b| (FIRST..).filter(free).find(|no| b.larges.iter().all(|it| it.no != *no))).unwrap_or(FIRST);
    let to = folder(&nova.data, no);
    let lists = || nova.desk.lists().try_for_each(|(name, bytes)| fs::write(to.join(name), bytes));
    knows(&folder(&nova.data, nova.no), &to).and_then(|()| lists()).map_err(|why| why.to_string())?;
    let mut new = Nova::open(start(&nova.data, nova.pretend, no))?;
    let Some(moved) = nova.act(|d| d.lift(id)) else { return Ok(None) };
    let things = moved.things();
    nova.stands_still();
    new.act_then_type(|d| d.land(moved));
    pages::goes_along(nova, &mut new, &things);
    both(|b| b.larges.push(Large::of(&new)));
    super::tells_open();
    let from = nova.no;
    new.once_on_disk(move |n, done| if done { tells(from, Nova::goes_on) } else { gives_back(n, from, &things, true) });
    Ok(Some(new))
}

/// A tab on its way into another window that is there.
pub struct Goes {
    from: u32,
    to: u32,
    tab: Moved,
    pages: pages::Along,
    /// The window it comes from had no other.
    only: bool,
}

/// The large window of Nova under this place of this one, and where in it that is. Of two the one that was in front last.
pub fn under_hand(nova: &Nova, id: TabId, at: (f32, f32)) -> Option<(u32, (f32, f32))> {
    if can_go(nova, id) { window_at(nova, at) } else { None }
}

/// The same for what only is given there and stays where it is.
pub fn window_at(nova: &Nova, (x, y): (f32, f32)) -> Option<(u32, (f32, f32))> {
    both(|b| {
        let own = b.larges.iter().find(|it| it.no == nova.no)?.stands()?;
        let (x, y) = (own.x + x, own.y + y);
        let has = |r: &stencil_window::Rect| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y);
        let all = b.larges.iter().rev().filter(|it| it.no != nova.no && !it.gone);
        all.filter_map(|it| Some((it.no, it.stands().filter(has)?))).next().map(|(no, r)| (no, (x - r.x, y - r.y)))
    })
}

/// Where that place of this window is on the screens.
pub fn on_screens(nova: &Nova, (x, y): (f32, f32)) -> Option<(f32, f32)> {
    let own = both(|b| b.larges.iter().find(|it| it.no == nova.no)?.stands())?;
    Some((own.x + x, own.y + y))
}

pub fn tells(no: u32, does: impl FnOnce(&mut Nova) + Send + 'static) {
    if let Some(it) = both(|b| b.larges.iter().find(|it| it.no == no).map(|it| it.post.clone())) {
        it.send(does);
    }
}

/// The tab was let go over that window. It leaves the disk of this one when it is on the disk there.
pub fn goes_over(nova: &mut Nova, id: TabId, to: u32) {
    let Some(post) = both(|b| b.larges.iter().find(|it| it.no == to && !it.gone).map(|it| it.post.clone())) else {
        return;
    };
    if !can_go(nova, id) || both(|b| b.goes.is_some()) {
        return;
    }
    let only = nova.desk.tabs().len() == 1;
    let Some(tab) = nova.act(|d| d.lift(id)) else { return };
    nova.stands_still();
    let pages = pages::gives(nova, &post, &tab.things());
    both(|b| b.goes = Some(Goes { from: nova.no, to, tab, pages, only }));
}

/// What was let go over this window is in its row now, before this tab or behind all.
pub fn comes_over(nova: &mut Nova, before: Option<TabId>) {
    let Some(it) = both(|b| b.goes.take_if(|it| it.to == nova.no)) else { return };
    let (from, only, things) = (it.from, it.only, it.tab.things());
    pages::receives(nova, it.pages);
    nova.act_then_type(|d| d.land_before(it.tab, before));
    nova.system(|host| host.window().show(true));
    nova.once_on_disk(move |n, done| {
        if !done {
            return gives_back(n, from, &things, false);
        }
        tells(from, move |n| {
            n.goes_on();
            // There is nothing left to look at.
            if only {
                n.system(|host| host.window().request_close());
            }
        })
    });
}

/// The disk of this window does not take what came: it is where it was before, and lies there still.
fn gives_back(nova: &mut Nova, to: u32, things: &[ThingId], closes: bool) {
    let Some(post) = both(|b| b.larges.iter().find(|it| it.no == to).map(|it| it.post.clone())) else { return };
    let id = nova.desk.tabs().iter().find(|it| it.main.thing().is_some_and(|it| things.contains(&it))).map(|it| it.id);
    let Some(tab) = id.and_then(|id| nova.act(|d| d.lift(id))) else { return post.send(Nova::goes_on) };
    let pages = pages::gives(nova, &post, things);
    both(|b| b.goes = Some(Goes { from: nova.no, to, tab, pages, only: false }));
    post.send(|n| {
        comes_back(n);
        n.tell(NOT_KEPT);
    });
    if closes {
        nova.gave_back = true;
        nova.system(|host| host.window().request_close());
    }
}

fn comes_back(nova: &mut Nova) {
    if let Some(it) = both(|b| b.goes.take_if(|it| it.to == nova.no || it.from == nova.no)) {
        pages::receives(nova, it.pages);
        nova.act_then_type(|d| d.land(it.tab));
    }
    nova.goes_on();
}

/// This window closes. A tab that was just let go is where it was before.
pub fn closes(nova: &mut Nova) {
    super::hand::leaves(nova.no);
    crate::moving::leaves(nova);
    match both(|b| b.goes.as_ref().map(|it| (it.from, it.to))) {
        Some((from, _)) if from == nova.no => comes_back(nova),
        Some((from, to)) if to == nova.no => tells(from, comes_back),
        _ => {}
    }
}

fn start(data: &Path, pretend: bool, no: u32) -> Start {
    let program = both(|b| b.start.as_ref().and_then(|it| it.program.clone()));
    Start { data: data.into(), program, pretend, small: false, no }
}

/// The new window knows what this one does, so its list is there with its first picture. Tabs, words and the name under
/// which it types are its own.
fn knows(from: &Path, to: &Path) -> io::Result<()> {
    clears(to)?;
    fs::create_dir_all(to)?;
    for it in fs::read_dir(from)? {
        let it = it?;
        let name = it.file_name();
        let Some(name) = name.to_str() else { continue };
        let own = [PLACES, "me", stood::FILE].contains(&name) || name.starts_with("slip-") || name.contains("unread-");
        let part = Path::new(name).extension().is_some_and(|it| it == "part" || it == "sending");
        if own || part || SHARED.contains(&name) || !it.file_type()?.is_file() {
            continue;
        }
        match fs::copy(it.path(), to.join(name)) {
            // Written anew in this moment. The engine says it again.
            Err(why) if why.kind() == io::ErrorKind::NotFound => {}
            done => _ = done?,
        }
    }
    Ok(())
}

/// Takes away what lies there of a window that is gone, but for what is set for all.
fn clears(folder: &Path) -> io::Result<()> {
    let all = match fs::read_dir(folder) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(()),
        all => all?,
    };
    let mut all = all.collect::<io::Result<Vec<_>>>()?;
    // Without this it is no window that opens again.
    all.sort_by_key(|it| it.file_name() != PLACES);
    for it in all {
        // What could not be read is the person's, and only they throw it away.
        let stays = |name: &str| SHARED.contains(&name) || name.starts_with("unread-");
        if it.file_type()?.is_file() && !it.file_name().to_str().is_some_and(stays) {
            fs::remove_file(it.path())?;
        }
    }
    // Only when nothing is left in it.
    let _ = fs::remove_dir(folder);
    Ok(())
}

fn opens(host: &mut Host, nova: Nova, at: Option<stood::Stood>) {
    let stands = stands(&nova.data, nova.no);
    let options = start::options_of(at.map_or_else(|| stood::opens(Some(stands.clone())), stood::Stood::opens));
    let mut window = Window::of(nova);
    window.stands_in(&stands);
    stencil_window::open_app(host, window, &options, "large");
}

/// Large windows that were left there when Nova ended, but for the first one.
pub(super) fn left(data: &Path) -> Vec<u32> {
    let all = fs::read_dir(data).into_iter().flatten().flatten();
    let no = |it: fs::DirEntry| it.file_name().to_str()?.strip_prefix("window-")?.parse().ok();
    let mut all: Vec<u32> =
        all.filter_map(no).filter(|no| *no > FIRST && folder(data, *no).join(PLACES).is_file()).collect();
    all.sort_unstable();
    all
}

/// The first window was closed while others stayed: one of those is simply the window at the next start.
pub fn settles(data: &Path) {
    if folder(data, FIRST).join(PLACES).exists() {
        return;
    }
    let Some(no) = left(data).first().copied() else { return };
    let moves = || {
        let (from, to) = (folder(data, no), folder(data, FIRST));
        fs::create_dir_all(&to)?;
        let mut all = fs::read_dir(&from)?.collect::<io::Result<Vec<_>>>()?;
        // What says that a window is there goes last: a start that is cut off here goes on with the next one.
        all.sort_by_key(|it| it.file_name() == PLACES);
        for it in all {
            let name = it.file_name();
            let to = if name == stood::FILE { data } else { &to };
            fs::rename(it.path(), to.join(name))?;
        }
        fs::remove_dir(&from)
    };
    if let Err(why) = moves() {
        eprintln!("The window {no} stays where it is: {why}");
    }
}

/// The window has its first picture: the others that were open when Nova ended come too, behind it.
pub fn rest(nova: &mut Nova) {
    if nova.small {
        return;
    }
    adopts(nova);
    let all: Vec<_> = both(|b| {
        let there = |no: &u32| b.larges.iter().any(|it| it.no == *no);
        left(&nova.data).into_iter().filter(|no| !there(no)).collect()
    });
    for no in all {
        let new = match Nova::open(start(&nova.data, nova.pretend, no)) {
            Ok(new) => new,
            Err(why) => return nova.tell(format!("Nova could not open another window: {why}")),
        };
        both(|b| b.larges.insert(0, Large::of(&new)));
        super::tells_open();
        nova.system(move |host| {
            opens(host, new, None);
            host.window().show(true);
        });
    }
}

/// The person closed this one while others stay: what they typed there goes to the one that was in front last, and its
/// tabs are gone as those of any window that is closed.
pub fn gives(nova: &Nova) -> Option<(u32, Post)> {
    both(|b| {
        let gone = b.larges.iter().any(|it| it.no == nova.no && it.gone) && !nova.small;
        b.larges.iter().rev().find(|it| gone && it.no != nova.no && !it.gone).map(|it| (it.no, it.post.clone()))
    })
}

/// And after it wrote what it had. Its words lie in one folder or in another at any moment, and whoever finds them takes
/// them: that window now, or the first one at the next start. What the disk refused of its drawings goes the same way before,
/// for the next window may get this number.
pub fn forgets(nova: &Nova, (no, other): &(u32, Post)) {
    crate::canvas::aside::moves(&nova.data, &folder(&nova.data, nova.no), &folder(&nova.data, *no));
    let gives = || {
        let from = folder(&nova.data, nova.no);
        let to = (1..).map(|n| nova.data.join(format!("{WORDS}{n}"))).find(|it| !it.exists());
        let words = |it: &fs::DirEntry| it.file_name().to_str().is_some_and(|name| name.starts_with("slip-"));
        let all = fs::read_dir(&from)?.collect::<io::Result<Vec<_>>>()?;
        if let Some(to) = to.filter(|_| all.iter().any(words)) {
            fs::create_dir(&to)?;
            for it in all.iter().filter(|it| words(it)) {
                fs::rename(it.path(), to.join(it.file_name()))?;
            }
            #[cfg(unix)]
            for it in [&to, &nova.data] {
                fs::File::open(it)?.sync_all()?;
            }
        }
        clears(&from)
    };
    if let Err(why) = gives() {
        eprintln!("The folder of a window that was closed stays: {why}");
    }
    other.send(adopts);
}

/// Takes the words that windows left which are gone.
fn adopts(nova: &mut Nova) {
    let all = fs::read_dir(&nova.data).into_iter().flatten().flatten();
    for it in all.filter(|it| it.file_name().to_str().is_some_and(|name| name.starts_with(WORDS))) {
        match Lies::from(it.path()).read() {
            Ok(files) => {
                let (words, unread) = Desk::words_of(files, now(), uuid::Uuid::new_v4().into_bytes());
                nova.act(|d| d.land(words));
                nova.takes_over(it.path(), unread);
            }
            Err(why) => eprintln!("The words in {} cannot be read: {why}", it.path().display()),
        }
    }
}

/// The windows that there are, in a test that has some.
#[cfg(test)]
pub fn there_are(all: &[&Nova]) {
    both(|b| b.larges = all.iter().map(|it| Large::of(it)).collect());
}

/// All large windows close and are kept: Nova ends, or opens anew.
pub fn all_close(nova: &mut Nova) {
    let others: Vec<_> =
        both(|b| b.larges.iter().filter(|it| nova.small || it.no != nova.no).map(|it| it.post.clone()).collect());
    // The small one goes with the last of them.
    if !nova.small || others.is_empty() {
        nova.system(Host::close);
    }
    others.into_iter().for_each(|other| other.send(|n| n.system(Host::close)));
}

/// The cross that Nova draws where the system has none. The system asks us first only when it closes the window itself.
pub fn cross(host: &mut Host) {
    if both(|b| b.larges.len() > 1) { host.window().request_close() } else { host.close() }
}
