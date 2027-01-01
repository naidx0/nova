//! What came out of a turn, each thing once, the most important first. What was kept before the engine sorted it has a line for
//! every address.

use crate::{Desk, chat::Chat, words};
use nova_model::files::{self, FileKind};
use nova_model::{Body, Ended, ItemId, Kind, Rev, ThingId, Wrote};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out<'a> {
    pub url: &'a str,
    pub name: String,
    /// In one word.
    pub is: &'static str,
    /// Only of a site.
    pub port: Option<u16>,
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

impl Desk {
    /// Another number when something was shown once more in the turn that goes on.
    pub fn shown_again(&self, thing: ThingId, item: ItemId) -> Option<Rev> {
        let item = self.chat(thing)?.item(item)?;
        matches!(item.body, Body::Showed(_)).then_some(item.rev)
    }

    pub fn made<'a>(&'a self, thing: ThingId, item: ItemId, ended: &'a Ended) -> Vec<Out<'a>> {
        let whole = !self.chat(thing).is_some_and(Chat::older);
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
            Out { url, name, is, port, old: after > 0, before: whole.then_some(before), lines }
        };
        let sites = files::sites(ended.made.iter().map(|it| &**it)).into_iter().map(|(port, pages)| {
            let title =
                ended.sites.iter().find(|it| it.port == port).map(|it| it.name.clone()).filter(|it| !it.is_empty());
            let project = || {
                self.project_at(thing)
                    .map(|it| it.name.to_string())
                    .filter(|it| !it.is_empty() && it != words::NO_PROJECT)
            };
            out(pages[0], title.or_else(project).unwrap_or_else(|| "Site".into()), "Page", Some(port))
        });
        let files = ended.made.iter().filter(|it| files::door(it).is_none()).map(|url| {
            let (name, is) = words::made(url);
            let name = files::file_path(url).map_or(name, |it| self.file_called(&it).into());
            out(url, name, is, None)
        });
        let mut all: Vec<_> = sites.chain(files).collect();
        all.sort_by_key(|it| rank(it.url));
        all
    }
}
