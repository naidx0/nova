//! What came out of a turn for the person to look at: what the agent opened for them or linked, and what it names. Never all
//! that it changed, and nothing that only stood on its way. While the turn goes on each has its place where it was shown.

use crate::{Host, site, sources};
use nova_model::files::{self, FileKind};
use nova_model::{Body, Item, ItemId, Kind, Ms, RunId, Showed, Site, ThingId, Tool, tools::What};
use nova_store::{Keep, Result, Write};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};
use tokio::{task::spawn_blocking, time::sleep};

/// More than this is a list of changes, and stands in the words.
const MOST: usize = 12;
/// Some disks count whole seconds.
const SLACK: Ms = 1_000;
/// A site that is made while somebody asks for it needs a moment.
const SOON: Duration = Duration::from_secs(2);
/// Some say what they make before it is there, and a server needs a while. So many seconds after the last look is the next.
const AGAIN: [u64; 4] = [0, 2, 8, 30];
/// In folders with these names lies what programs keep for themselves.
const OWN: [&str; 9] = ["node_modules", "target", "cache", ".cache", "caches", "logs", "log", "__pycache__", ".next"];

/// How the agent came to speak of a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    /// It opened it for the person.
    Opened,
    Linked,
    /// Only a name, or a page that it opened to work on. That counts when this turn made it.
    Named,
}

/// What a turn says of itself.
#[derive(Default)]
pub struct Told {
    /// What the agent opened for the person, the last one first.
    opened: Vec<String>,
    /// What it opened to work on.
    worked: Vec<String>,
    /// Its last words, and those that nobody has looked at yet.
    words: String,
    /// It changed files.
    pub changed: bool,
    /// The commands it ran, and what they said.
    ran: String,
}

/// `items`: the last ones of its session, the newest first. `one`: the first of them is a place, and only what was shown there
/// counts.
pub fn told(w: &Write, items: Vec<Item>, run: RunId, one: bool) -> Result<Told> {
    // `place`: something was shown right before it, and nobody has looked yet.
    let (mut told, mut ends, mut place) = (Told::default(), one, false);
    for (at, item) in items.into_iter().filter(|item| item.run == Some(run)).enumerate() {
        let here = std::mem::take(&mut place);
        match item.body {
            Body::Showed(it) => place = it.urls.is_empty() && (at == 0 || !one),
            Body::Words { text, .. } if here || !ends => told.words = format!("{text}\n{}", told.words),
            Body::Did(did) => {
                ends = true;
                if did.what == What::Opened
                    && let Some(url) = did.thing.map_or(Ok(None), |id| w.thing(id))?.and_then(|it| address(&it.kind))
                {
                    if here { &mut told.opened } else { &mut told.worked }.push(url);
                }
            }
            Body::Call(call) => {
                ends = true;
                told.changed |= call.changes.is_some();
                if call.tool == Tool::Run {
                    told.ran.extend([&*call.target, "\n", &call.result, "\n", &call.out, "\n"]);
                }
            }
            _ => {}
        }
    }
    if one {
        told.worked.clear();
    }
    Ok(told)
}

/// A file or a site of this computer.
fn address(kind: &Kind) -> Option<String> {
    let Kind::Page { url, .. } = kind else { return None };
    files::local(url).or_else(|| url.starts_with("file:").then(|| url.clone()))
}

/// The addresses of Markdown links. A picture stands in the words itself.
fn links(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("](").filter_map(|(at, _)| {
        let rest = &text[at + 2..];
        let to = match rest.strip_prefix('<') {
            Some(it) => it.split('>').next()?,
            None => rest.split([')', '\n']).next()?.split(" \"").next()?,
        };
        (!text[..text[..at].rfind('[')?].ends_with('!')).then(|| to.trim())
    })
}

/// All that words name, what they link first.
fn names(text: &str) -> impl Iterator<Item = (&str, By)> {
    // The parts of Markdown that a name stands in. One in backticks or in a link can have spaces.
    let parts = text.split(['\n', '`', '(', ')', '[', ']', '<', '>', '"', '*', '|']);
    let names = parts.flat_map(|part| std::iter::once(part).chain(part.split_whitespace()));
    let names = names.map(|name| (name.trim().trim_end_matches(['.', ',', ';', ':', '!', '?']), By::Named));
    // `#` leads to a place in it.
    let links = links(text)
        .map(|it| (if files::local(it).is_some() { it } else { it.split('#').next().unwrap_or(it) }, By::Linked));
    links.chain(names)
}

/// By its name there is something to look at.
fn shows(name: &str, by: By) -> bool {
    by == By::Opened || FileKind::of(name) != FileKind::Text || by == By::Linked && files::is_document(name)
}

/// Words that may show something have a place behind them for it, before anything else comes.
pub fn leaves_place(w: &mut Write, item: &Item) -> Result<()> {
    let Body::Words { text, done: true } = &item.body else { return Ok(()) };
    let on_the_net = |it: &str| it.contains("://") && !it.starts_with("file:");
    if names(text).any(|(it, by)| files::local(it).is_some() || shows(it, by) && !on_the_net(it)) {
        place(w, item.thing, item.run)?;
    }
    Ok(())
}

/// The same behind a step that opened this for the person.
pub fn opened(w: &mut Write, thing: ThingId, kind: &Kind) -> Result<()> {
    let run = w.turn(thing)?.map(|it| it.run);
    if address(kind).is_some() { place(w, thing, run) } else { Ok(()) }
}

/// Who hears of it looks what stands there: `stands`.
fn place(w: &mut Write, thing: ThingId, run: Option<RunId>) -> Result<()> {
    if run.is_some() {
        w.add(thing, ItemId::new(), run, Body::Showed(Showed::default()))?;
    }
    Ok(())
}

/// What stands there in the turn that goes on.
pub fn so_far(w: &Write, thing: ThingId) -> Result<Vec<String>> {
    let urls = |it: Item| if let Body::Showed(it) = it.body { it.urls } else { vec![] };
    Ok(w.unfinished(thing)?.into_iter().flat_map(urls).collect())
}

/// Puts what was shown right before this place there, while its turn goes on.
pub async fn stands(host: Arc<Host>, mut at: Item) {
    for wait in AGAIN {
        sleep(Duration::from_secs(wait)).await;
        let look = |w: &mut Write| {
            let Some(turn) = w.turn(at.thing)?.filter(|it| Some(it.run) == at.run) else { return Ok(None) };
            let items = w.newest_before(at.thing, 0, at.n + 1, sources::BACK)?;
            Ok(Some((told(w, items, turn.run, true)?, host.me(w, at.thing)?.folder, turn.at)))
        };
        let Ok(Some((told, folder, since))) = host.write(Keep::Soon, look) else { return };
        let Ok((urls, sites, _)) = spawn_blocking(move || all(&told, &folder, since)).await else { return };
        if urls.is_empty() {
            continue;
        }
        at.body = Body::Showed(Showed { urls, sites });
        _ = host.write(Keep::Soon, |w| puts(w, at));
        return;
    }
}

/// What has a card in this turn keeps that one, and it is looked at anew.
fn puts(w: &mut Write, mut item: Item) -> Result<()> {
    if w.turn(item.thing)?.map(|it| it.run) != item.run {
        return Ok(());
    }
    let Body::Showed(new) = &mut item.body else { return Ok(()) };
    for had in w.unfinished(item.thing)?.into_iter().filter(|it| it.run == item.run) {
        let Body::Showed(it) = &had.body else { continue };
        let before = new.urls.len();
        new.urls.retain(|url| !it.urls.iter().any(|it| files::one_thing(it, url)));
        if new.urls.len() < before {
            w.put_item(had)?;
        }
    }
    if new.urls.is_empty() { Ok(()) } else { w.put_item(item) }
}

/// The addresses of all of it, each thing once: sites of this computer that show a page now, then files that have something
/// to look at. What was only named counts when it is of this turn: a file that was written since this time, a site when files
/// changed in it or a command told its port. Last the programs that it names: they stand in the Library alone, for who asks
/// for them.
pub fn all(told: &Told, folder: &Path, since: Ms) -> (Vec<String>, Vec<Site>, Vec<String>) {
    let (mut urls, mut meant, mut wrote, mut code) = (vec![], vec![], vec![], vec![]);
    let mut add = |name: &str, by: By| {
        if let Some(url) = files::local(name) {
            meant.extend(files::door(&url).filter(|_| by != By::Named));
            return urls.push(url);
        }
        let (to, found) = if shows(name, by) {
            (&mut wrote, if by == By::Named { written(name, folder, since) } else { lies(name, folder) })
        } else if files::is_code_name(name) {
            (&mut code, written(name, folder, since))
        } else {
            return;
        };
        to.extend(found.filter(|it| !to.contains(it)));
    };
    told.opened.iter().rev().for_each(|it| add(it, By::Opened));
    names(&told.words).for_each(|(it, by)| add(it, by));
    told.worked.iter().rev().for_each(|it| add(it, By::Named));
    let mine = |port: u16| {
        meant.contains(&port)
            || told.changed
            || told.ran.split(|c: char| !c.is_ascii_digit()).any(|it| it == port.to_string())
    };
    let mut sites = vec![];
    let mut made = vec![];
    for (port, pages) in files::sites(urls.iter().map(|it| &**it)).into_iter().filter(|it| mine(it.0)).take(MOST) {
        // Of two addresses that differ behind `#` alone the server is asked once.
        let mut asked = std::collections::HashMap::new();
        let mut page = |url: &str| {
            asked
                .entry(url.split('#').next().unwrap_or(url).to_owned())
                .or_insert_with_key(|it| site::ask(it, SOON))
                .clone()
        };
        let Some((url, name)) = pages.into_iter().find_map(|it| Some((it.to_owned(), page(it)?))) else { continue };
        sites.push(Site { port, name });
        made.push(url);
    }
    made.extend(wrote);
    made.truncate(MOST);
    code.truncate(MOST);
    (made, sites, code)
}

fn path(name: &str, folder: &Path) -> Option<PathBuf> {
    files::within(folder, &files::file_path(name).unwrap_or_else(|| files::plain(name)))
}

/// The address of a file that is there.
fn lies(name: &str, folder: &Path) -> Option<String> {
    files::there(&path(name, folder)?).map(|it| it.0)
}

/// The same of one that was written since then, and that no program keeps for itself.
fn written(name: &str, folder: &Path, since: Ms) -> Option<String> {
    let path = path(name, folder)?;
    let at = path.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let inside = path.strip_prefix(folder).unwrap_or(Path::new(""));
    if inside.iter().any(|it| it.to_str().is_some_and(|it| OWN.contains(&it))) {
        return None;
    }
    (at.as_millis() as Ms + SLACK >= since).then(|| files::there(&path))?.map(|it| it.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_names_is_there_once_and_only_when_it_is_new_and_to_be_looked_at() {
        let room = tempfile::tempdir().unwrap();
        let folder = files::real(room.path()).unwrap();
        std::fs::create_dir(folder.join("out")).unwrap();
        std::fs::create_dir(folder.join("logs")).unwrap();
        let old = std::fs::File::create(folder.join("old.md")).unwrap();
        old.set_modified(UNIX_EPOCH + Duration::from_secs(1_000)).unwrap();
        for name in ["out/report.md", "my cup.glb", "pay.ts", "chart.svg", "unsaid.html", "logs/run.html"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let words = "I wrote [the report](out/report.md), **out/report.md**, and `my cup.glb`. See chart.svg, old.md, gone.pdf and pay.ts. \
             The log is logs/run.html. Not https://example.com/a.html.";
        let told = |opened: &[String]| Told { opened: opened.to_vec(), words: words.into(), ..Told::default() };
        let (it, _, code) = all(&told(&[]), &folder, 2_000_000);
        let short: Vec<_> = it.iter().map(|it| it.rsplit('/').next().unwrap()).collect();
        assert_eq!(short, ["report.md", "my%20cup.glb", "chart.svg"], "{it:?}");
        assert!(code.len() == 1 && code[0].ends_with("pay.ts"), "a program is named by itself: {code:?}");
        // What was opened comes first and is not there twice.
        let it = all(&told(&it[2..]), &folder, 2_000_000).0;
        assert!(it[0].ends_with("chart.svg") && it.len() == 3, "{it:?}");
    }

    #[test]
    fn a_link_is_read_as_markdown_writes_it() {
        let text = "[a](<my cup (1).glb>) ![b](b.png) [c](c.md \"The tea\") [d](d.md#cups), [e] (e.md) and [f](f.md";
        assert_eq!(links(text).collect::<Vec<_>>(), ["my cup (1).glb", "c.md", "d.md#cups", "f.md"]);
        assert!(names(text).any(|it| it == ("d.md", By::Linked)));
    }
}
