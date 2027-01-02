//! What came out of a turn, each thing once, the most important first, and which of it is the one to look at. What was kept before
//! the engine sorted it has a line for every address.

use crate::{Desk, chat::Chat, words};
use nova_model::files::{self, FileKind};
use nova_model::{Ended, ItemId, Kind, ThingId, Wrote};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out<'a> {
    pub url: &'a str,
    pub name: String,
    /// In one word.
    pub is: &'static str,
    /// Only of a site.
    pub port: Option<u16>,
    /// What the person is to look at. One of them at most, and then the first.
    pub main: bool,
    /// A later turn made it again, and there it is the live one.
    pub old: bool,
    /// So many turns made it before this one. Nothing while not all of the talk is here.
    pub before: Option<usize>,
    /// Lines that this turn added to it and took out of it.
    pub lines: Option<(u32, u32)>,
}

impl Out<'_> {
    /// How often it was changed, once it was.
    pub fn changes(&self) -> Option<String> {
        self.before.filter(|it| *it > 0).map(|it| words::many(it, "change", "changes"))
    }
}

/// What runs, then what one looks at, then what one reads, then the rest.
fn rank(url: &str) -> u8 {
    match files::file_path(url).map(|it| FileKind::of(&it)) {
        None => 0,
        Some(
            FileKind::Page
            | FileKind::Picture
            | FileKind::Video
            | FileKind::Solid
            | FileKind::Blender
            | FileKind::Plug(_),
        ) => 1,
        Some(FileKind::Markdown | FileKind::Pdf | FileKind::Table) => 2,
        Some(FileKind::Sound | FileKind::Text) => 3,
    }
}

/// Of what a turn made and nobody showed: what goes before what, when one is to look at it. Nothing of what one reads or hears.
fn looks(url: &str) -> Option<u8> {
    match files::file_path(url).map(|it| FileKind::of(&it)) {
        None | Some(FileKind::Page) => Some(0),
        Some(FileKind::Pdf) => Some(1),
        Some(FileKind::Plug(_)) => Some(2),
        Some(FileKind::Video) => Some(3),
        Some(FileKind::Picture) => Some(4),
        Some(FileKind::Solid | FileKind::Blender) => Some(5),
        Some(FileKind::Markdown | FileKind::Table | FileKind::Sound | FileKind::Text) => None,
    }
}

/// Whether this leads to that file. An answer often writes only the end of the path.
pub(crate) fn leads(path: &str, to: &str) -> bool {
    let (path, to) = (files::names(path), files::names(to));
    to.clone().next().is_some() && to.zip(path).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// What the agent showed, whatever that is. Else the first page that it names, and so on. Of pictures the last one, for one says
/// what was before and then what is now.
fn result<'a>(ended: &'a Ended, answer: &str) -> Option<&'a str> {
    // What the words show themselves is not there once more.
    let shown = words::pictures_in(answer);
    let seen = |it: &&str| files::file_path(it).is_some_and(|it| shown.iter().any(|to| leads(&it, to)));
    if let Some(it) = ended.shown.as_deref() {
        return Some(it).filter(|it| !seen(it));
    }
    let all = ended.came().filter(|it| !seen(it)).enumerate();
    let all = all.filter_map(|(n, it)| Some((looks(it)?, n, it)));
    all.min_by_key(|(looks, n, _)| (*looks, if *looks == 4 { usize::MAX - n } else { *n })).map(|it| it.2)
}

impl Desk {
    pub fn made<'a>(&'a self, thing: ThingId, item: ItemId, ended: &'a Ended) -> Vec<Out<'a>> {
        let whole = !self.chat(thing).is_some_and(Chat::older);
        let words = self.chat(thing).and_then(|it| it.whole_answer(item, str::to_owned)).unwrap_or_default();
        let result = result(ended, &words);
        let out = |url: &'a str, name, is, port| {
            let (before, after) = self.chat(thing).map_or((0, 0), |it| it.made_around(item, url));
            let path = files::file_path(url);
            // The one that names the most of it: two folders can have a file of the same name.
            let wrote = path.and_then(|path| {
                let its =
                    |it: &&Wrote| path.strip_suffix(&*it.path).is_some_and(|it| it.is_empty() || it.ends_with('/'));
                ended.wrote.iter().filter(its).max_by_key(|it| it.path.len())
            });
            let lines = wrote.map(|it| (it.added, it.removed)).filter(|it| *it != (0, 0));
            // The person gave it another name since.
            let now = files::file_path(url).and_then(|it| self.moved(thing, &it)).map(|it| &it.kind);
            let url = if let Some(Kind::Page { url, .. }) = now { url } else { url };
            Out { url, name, is, port, main: false, old: after > 0, before: whole.then_some(before), lines }
        };
        let sites = files::sites(ended.came()).into_iter().map(|(port, pages)| {
            let title =
                ended.sites.iter().find(|it| it.port == port).map(|it| it.name.clone()).filter(|it| !it.is_empty());
            let project = || {
                self.project_at(thing)
                    .map(|it| it.name.to_string())
                    .filter(|it| !it.is_empty() && it != words::NO_PROJECT)
            };
            out(pages[0], title.or_else(project).unwrap_or_else(|| "Site".into()), "Page", Some(port))
        });
        let files = ended.came().filter(|it| files::door(it).is_none()).map(|url| {
            let (name, is) = words::made(url);
            let name = files::file_path(url).map_or(name, |it| self.file_called(&it).into());
            out(url, name, is, None)
        });
        let mut all: Vec<_> = sites.chain(files).collect();
        if let Some(it) = all.iter_mut().find(|it| !it.old && result.is_some_and(|url| files::one_thing(it.url, url))) {
            it.main = true;
        }
        all.sort_by_key(|it| (!it.main, rank(it.url)));
        all
    }
}
