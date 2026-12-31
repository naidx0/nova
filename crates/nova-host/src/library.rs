//! What agents made for the person, kept in order by itself: what is in a thing is read when a turn ends, and nobody asks a
//! model about it.

use crate::{
    Host,
    decisions::{shared, topics},
    disks, foreign, memory,
    tools::{Me, ago, did, plain, refuse},
    words,
};
use nova_model::{
    Body, Came, Item, ItemId, Made, Memory, Ms, NoCode, Piece, PieceId, RunId, ThingId, What,
    files::{self, FileKind},
    tools::{Shape, short},
};
use nova_store::{Keep, Result, Write, now, place};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

/// So much of a file tells it from others, together with its size, and says what is in it.
const LOOKS: u64 = 4 << 20;
const LINE: usize = 120;
const NAME: usize = 80;
/// So much of a file is looked through for a word.
const WORDS: usize = 20_000;
/// So many topics it has at most, and an agent may give it no more.
const TOPICS: usize = 3;
/// So many files beside the place where one lay are looked at.
const NEAR: usize = 200;
/// So many lines of a table are to be seen on a card.
const ROWS: usize = 16;
const KIND: &str = "library";

/// A file as it is now: its mark and what is in it.
#[derive(Clone)]
pub struct Seen {
    pub url: String,
    mark: String,
    line: String,
    /// So that the person finds it by them.
    words: String,
}

/// Reads it. Never while the store is held.
pub fn look(url: &str) -> Option<Seen> {
    let path = PathBuf::from(files::file_path(url)?);
    let is = path.metadata().ok().filter(fs::Metadata::is_file)?;
    let mut bytes = vec![];
    fs::File::open(&path).ok()?.take(LOOKS).read_to_end(&mut bytes).ok()?;
    // Two empty files are not the same thing.
    let mark = if bytes.is_empty() {
        String::new()
    } else {
        format!("{} {}", is.len(), sha1_smol::Sha1::from(&bytes).digest())
    };
    Some(Seen { url: url.into(), mark, line: says(&path, &bytes), words: words_in(&path, &bytes) })
}

/// The same, but for a file on a disk that does not answer.
fn looks_soon(url: &str) -> Option<Seen> {
    disks::there(Path::new(&files::file_path(url)?)).filter(|it| *it).and_then(|_| look(url))
}

/// The words of a file that has some, as far as they tell what it is about. No line that looks like a key.
fn words_in(path: &Path, bytes: &[u8]) -> String {
    let kind = FileKind::of(&path.to_string_lossy());
    let text = match kind {
        FileKind::Plug(plug) => (plug.says)(bytes).unwrap_or_default(),
        FileKind::Markdown | FileKind::Table | FileKind::Text | FileKind::Page => String::from_utf8_lossy(bytes).into(),
        _ => return String::new(),
    };
    let text = if kind == FileKind::Page { seen_of(&text) } else { text };
    let text = words::clip(&text, WORDS);
    text.lines().filter(|it| !memory::secret(it)).collect::<Vec<_>>().join("\n")
}

/// What one reads on a page: nothing between `<` and `>`, and nothing of its styles and programs.
fn seen_of(page: &str) -> String {
    // Letters of ASCII are as long when they are small, so a place in one is the same in the other.
    let low = page.to_ascii_lowercase();
    let (mut out, mut at) = (String::new(), 0);
    while let Some(tag) = low[at..].find('<').map(|it| at + it) {
        out += &page[at..tag];
        out.push(' ');
        let whole = ["script", "style"].into_iter().find(|it| low[tag + 1..].starts_with(it));
        // One without an end goes on to the end of the page.
        let end = whole.map_or(Some(tag), |it| low[tag..].find(&format!("</{it}")).map(|it| tag + it));
        let Some(end) = end.and_then(|end| Some(end + low[end..].find('>')? + 1)) else { return out };
        at = end;
    }
    out + &page[at..]
}

/// What is in it, in one line: how it calls itself and how it begins, or the names of its columns.
fn says(path: &Path, bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let line = match FileKind::of(&path.to_string_lossy()) {
        FileKind::Markdown => {
            let text = text.strip_prefix("---\n").and_then(|it| it.split_once("\n---\n")).map_or(&*text, |it| it.1);
            let mut all = text.lines().map(str::trim).filter(|it| it.chars().any(char::is_alphanumeric));
            let first = all.next().unwrap_or_default();
            let name = first.starts_with('#').then(|| first.trim_start_matches('#').trim());
            match (name, all.find(|it| !it.starts_with(['#', '|', '`', '<', '!']))) {
                (Some(name), Some(more)) => format!("{name}. {}", nova_model::plain(more)),
                (Some(name), None) => name.into(),
                (None, _) => nova_model::plain(first),
            }
        }
        FileKind::Page => {
            let lower = text.to_ascii_lowercase();
            let title = lower.find("<title").and_then(|at| Some(at + lower[at..].find('>')? + 1));
            title.and_then(|at| Some(text[at..at + lower[at..].find("</title")?].to_string())).unwrap_or_default()
        }
        FileKind::Table => text
            .lines()
            .next()
            .unwrap_or_default()
            .split([',', ';', '\t'])
            .map(|it| it.trim_matches('"'))
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    };
    line_of(&line)
}

/// No key ever stands in the list.
fn line_of(text: &str) -> String {
    if memory::secret(text) { String::new() } else { words::clip(&words::line(text), LINE) }
}

/// The project, and what the person asked for that is also said of the thing.
fn about(w: &Write, thing: ThingId, wish: &str, says: &str) -> Result<Vec<String>> {
    let project = w.thing(thing)?.map_or(Ok(None), |it| w.workspace(it.workspace))?.map(|it| it.name);
    let mut all: Vec<String> = project.into_iter().filter(|it| !it.is_empty()).collect();
    let its = topics(says);
    for word in wish.split(|c: char| !c.is_alphanumeric()).filter(|word| !shared(&its, word).is_empty()) {
        if all.len() < TOPICS && shared(&topics(&all.join(" ")), word).is_empty() {
            all.push(word.to_lowercase());
        }
    }
    Ok(all)
}

fn piece(w: &Write, (thing, item, at): (ThingId, ItemId, Ms), is: Made, name: String, line: String) -> Result<Piece> {
    let wish = w.mine(thing)?.into_iter().next();
    let topics =
        about(w, thing, wish.as_ref().map_or("", |it| nova_model::own_words(&it.2)), &format!("{name} {line}"))?;
    let (id, wish) = (PieceId(Uuid::now_v7()), wish.map(|it| it.0));
    let outside = foreign::first(w, thing)?;
    Ok(Piece {
        id,
        at,
        thing,
        item,
        from: String::new(),
        is,
        name,
        line,
        topics,
        project: None,
        wish,
        outside,
        own: false,
        better: false,
        before: vec![],
        on: None,
        changed: 0,
        gone: false,
    })
}

fn name(url: &str) -> String {
    let path = files::file_path(url).unwrap_or_default();
    files::names(&path).next().unwrap_or(&path).to_owned()
}

fn puts(w: &mut Write, from: (ThingId, ItemId, Ms), it: Seen) -> Result<()> {
    // The same lies somewhere else: a copy, or that is where it came from.
    if w.piece_at(&it.url)?.is_none() && !it.mark.is_empty() {
        for other in w.same(&it.mark)? {
            if files::file_path(&other).is_some_and(|it| !Path::new(&it).exists()) {
                w.lies(&other, false)?;
            }
        }
    }
    let new = piece(w, from, Made::File(it.url.clone()), name(&it.url), it.line)?;
    w.makes(&it.mark, new)?;
    w.reads(&it.url, &it.words)
}

/// A turn is over, and these came out of it.
pub fn ends(w: &mut Write, thing: ThingId, run: RunId, all: &[Seen]) -> Result<()> {
    if all.is_empty() {
        return Ok(());
    }
    let end = w.newest(thing, 0, 20)?.into_iter().find(|it| it.run == Some(run) && matches!(it.body, Body::Ended(_)));
    let Some(end) = end else { return Ok(()) };
    all.iter().rev().try_for_each(|it| puts(w, (thing, end.id, end.at), it.clone()))
}

/// An agent showed something in its talk. Its columns say what is in it.
pub fn shows(
    w: &mut Write,
    thing: ThingId,
    item: ItemId,
    (shape, title): (Shape, &str),
    columns: &str,
    text: &str,
) -> Result<()> {
    let is = Made::Shown { shape, title: title.into() };
    let new = piece(w, (thing, item, w.now), is, title.into(), line_of(columns))?;
    w.makes(&sha1_smol::Sha1::from(text).digest().to_string(), new)
}

/// How it stands in its talk. Of many rows a small picture shows the first.
pub fn showed(it: Option<Item>) -> Option<String> {
    let Body::Words { text, .. } = it?.body else { return None };
    let table = text.starts_with("**");
    Some(if table { text.lines().take(ROWS).collect::<Vec<_>>().join("\n") } else { text })
}

/// What the talks hold since this was looked at last: all of it the first time, and later what a Nova from before made that
/// ran in between.
pub async fn fill(host: Arc<Host>) {
    _ = tokio::task::spawn_blocking(move || -> Result<()> {
        let began = now();
        let since = host.write(Keep::Soon, |w| w.kept::<Ms>(KIND, Uuid::nil()))?;
        let finder = host.finds()?;
        let all = finder.made_since(since.unwrap_or(0), host.nova)?;
        // Only of its last time one knows what was in it: that is how it lies there now.
        let last: HashMap<_, _> = all.iter().enumerate().map(|(n, it)| (place(it.0, &it.3), n)).collect();
        for (n, (thing, item, at, is)) in all.into_iter().enumerate() {
            let newest = last.get(&place(thing, &is)) == Some(&n);
            if since.is_some() && !newest {
                continue;
            }
            let seen = match &is {
                Made::File(url) if newest => look(url),
                _ => None,
            };
            host.write(Keep::Soon, |w| match (is, seen) {
                (Made::File(_), Some(it)) => puts(w, (thing, item, at), it),
                (Made::File(url), None) => {
                    let (new, there) =
                        (piece(w, (thing, item, at), Made::File(url.clone()), name(&url), String::new())?, !newest);
                    w.makes("", new)?;
                    w.lies(&url, there)
                }
                (Made::Shown { shape, title }, _) => {
                    let new =
                        piece(w, (thing, item, at), Made::Shown { shape, title: title.clone() }, title, String::new())?;
                    w.makes("", new)
                }
            })?;
        }
        host.write(Keep::Soon, |w| w.keep(KIND, Uuid::nil(), Some(&began)))?;
        // What a Nova from before wrote down, a few at a time. What cannot be read now, on a disk that is away, waits for the
        // next start.
        let mut before = i64::MAX;
        loop {
            let all = host.finds()?.unread(before, NEAR)?;
            let Some((last, _)) = all.last() else { return Ok(()) };
            before = *last;
            let all: Vec<_> = all.iter().filter_map(|(_, url)| Some((looks_soon(url)?.words, url))).collect();
            host.write(Keep::Soon, |w| all.iter().try_for_each(|(words, url)| w.reads(url, words)))?;
        }
    })
    .await;
}

impl Host {
    /// What lies there now. One that is not where it was is looked for beside that place, by what is in it.
    pub fn library(self: &Arc<Self>, after: Option<(Ms, PieceId)>, count: usize) -> Result<Vec<Piece>> {
        // A disk that is back.
        let lost = self.write(Keep::Soon, |w| w.lost())?;
        for place in
            lost.iter().filter(|it| files::file_path(it).is_some_and(|it| disks::there(Path::new(&it)) == Some(true)))
        {
            self.write(Keep::Soon, |w| w.lies(place, true))?;
        }
        let list = || {
            self.finds().and_then(|it| match after {
                Some(after) => it.library_after(self.nova, after, count),
                None => it.library(self.nova, count),
            })
        };
        let (all, mut moved) = (list()?, false);
        for it in &all {
            let Made::File(url) = &it.is else { continue };
            let Some(path) = files::file_path(url).map(PathBuf::from).filter(|_| !lies(it)) else { continue };
            moved = true;
            let mark = self.write(Keep::Soon, |w| {
                w.lies(url, false)?;
                w.mark(url)
            })?;
            if let Some(seen) = mark.and_then(|mark| beside(&path, &mark)) {
                self.write(Keep::Soon, |w| {
                    w.makes(&seen.mark, Piece { name: name(&seen.url), is: Made::File(seen.url.clone()), ..it.clone() })
                })?;
            }
        }
        if moved { list() } else { Ok(all) }
    }

    /// The one that is meant, for an agent that reads it.
    pub fn made(&self, w: &mut Write, me: &Me, what: &str) -> Result<Option<Piece>> {
        // Whoever is in a room gets nothing from elsewhere.
        let Some(it) = w.piece(what)?.filter(|it| !me.room || it.thing == me.thing.id) else { return Ok(None) };
        if !self.may_see(w, me, it.thing)? {
            return Ok(None);
        }
        did(w, me, What::Read, None, &it.name)?;
        sees(w, me.thing.id, &it)?;
        Ok(Some(it))
    }

    /// Better words from an agent: its name, then one line, then its topics.
    pub fn betters(&self, w: &mut Write, me: &Me, mut it: Piece, words: &str) -> Result<String> {
        if let Some(what) = foreign::first(w, me.thing.id)? {
            let what = plain(&what);
            return refuse(
                NoCode::Forbidden,
                format!("This talk had something from outside in it ({what}), so its words stay out of the library."),
            );
        }
        if let Some((_, on)) = &it.on {
            return refuse(NoCode::Invalid, format!("It lies on {}, and its words are bettered there.", plain(on)));
        }
        if memory::secret(words) {
            return refuse(
                NoCode::Forbidden,
                "This looks like a key or a password, and the library is no place for one.",
            );
        }
        let mut all = words.lines().map(words::line).filter(|it| !it.is_empty());
        if let Some(name) = all.next() {
            it.name = words::clip(&name, NAME);
        }
        if let Some(line) = all.next() {
            it.line = words::clip(&line, LINE);
        }
        if let Some(topics) = all.next() {
            let topics = topics.split(',').map(|it| words::clip(it.trim(), 40)).filter(|it| !it.is_empty());
            it.topics = topics.take(TOPICS).collect();
        }
        did(w, me, What::Remembered, None, &it.name)?;
        w.betters(&it)?;
        Ok(format!("{} is called {} now.", short(it.id.0), it.name))
    }
}

/// The same file under another name, in its folder or in one beside it.
fn beside(path: &Path, mark: &str) -> Option<Seen> {
    let size: u64 = mark.split(' ').next()?.parse().ok()?;
    let folder = path.parent()?;
    let files = |folder: &Path| {
        fs::read_dir(folder).into_iter().flatten().flatten().take(NEAR).map(|it| it.path()).collect::<Vec<_>>()
    };
    let mut all = files(folder);
    let below: Vec<_> = all
        .iter()
        .chain(&files(folder.parent()?))
        .filter(|it| it.is_dir() && *it != folder)
        .take(20)
        .cloned()
        .collect();
    all.extend(files(folder.parent()?));
    below.iter().for_each(|it| all.extend(files(it)));
    let same = |it: &&PathBuf| {
        it.extension() == path.extension() && it.metadata().is_ok_and(|it| it.is_file() && it.len() == size)
    };
    all.iter().filter(same).find_map(|it| look(&files::there(it)?.0).filter(|it| it.mark == mark))
}

/// An agent gets to read something of it.
pub fn sees(w: &mut Write, thing: ThingId, it: &Piece) -> Result<()> {
    match &it.outside {
        Some(what) if it.thing != thing => foreign::comes(w, thing, what),
        _ => foreign::sees(w, thing, it.thing),
    }
}

/// A program, which one looks at only when one asks for it.
pub fn is_code(it: &Piece) -> bool {
    matches!(&it.is, Made::File(url) if files::is_code(url))
}

/// Something is there. Of another computer its own window says so.
/// A disk that does not answer has them still.
pub fn lies(it: &Piece) -> bool {
    match &it.is {
        Made::File(url) if it.on.is_none() => {
            files::file_path(url).is_some_and(|it| disks::there(Path::new(&it)) != Some(false))
        }
        _ => true,
    }
}

pub fn kind(it: &Piece) -> String {
    match &it.is {
        Made::File(url) => FileKind::of(url).word().to_lowercase(),
        Made::Shown { shape: Shape::Table, .. } => "table in a session".into(),
        Made::Shown { shape: Shape::Cards, .. } => "cards in a session".into(),
        Made::Shown { .. } => "chart in a session".into(),
    }
}

/// One line for an agent that searches.
pub fn row(it: &Piece, project: Option<&str>) -> String {
    let mut line = format!("{} {} | {} | {}", short(it.id.0), plain(&it.name), kind(it), ago(it.at));
    if let Some((_, on)) = &it.on {
        line += &format!(" | on {}", plain(on));
    }
    if let Some(project) = project {
        line += &format!(" | in {}", plain(project));
    }
    if !it.line.is_empty() {
        line += &format!(" | \"{}\"", plain(&it.line));
    }
    line
}

/// What was learned from it: the lines of the project that a sentence rests on are of this file, or the person said both
/// at once.
pub fn learned(all: &[Memory], folder: &Path, it: &Piece) -> Option<String> {
    let path = if let Made::File(url) = &it.is { files::file_path(url).map(PathBuf::from) } else { None };
    let from = |m: &&Memory| {
        rests(m, folder, path.as_deref()) || m.from == Some(it.thing) && m.said.is_some() && m.said == it.wish
    };
    all.iter().find(from).map(|m| format!("Learned from it: {} {}", short(m.id.0), plain(&m.text)))
}

fn rests(m: &Memory, folder: &Path, path: Option<&Path>) -> bool {
    // A folder can be reached through a link, as /var on a Mac.
    let real = |path: &Path| files::real(path).unwrap_or_else(|_| path.into());
    matches!(&m.came, Came::Found { file, .. } if path.zip(files::within(folder, file)).is_some_and(|(path, it)| real(&it) == real(path)))
}

/// What a sentence came from, when that is something in the library.
pub fn source(w: &Write, m: &Memory, folder: &Path) -> Result<Option<String>> {
    let file = if let Came::Found { file, .. } = &m.came {
        files::within(folder, file).and_then(|it| files::there(&it))
    } else {
        None
    };
    let it = match (file, m.from, m.said) {
        (Some((url, _)), ..) => w.piece_at(&url)?,
        (None, Some(thing), Some(said)) => w.piece_of(thing, said)?,
        _ => None,
    };
    Ok(it.map(|it| format!("It came from: {} {}", short(it.id.0), plain(&it.name))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words_of(name: &str, text: &str) -> String {
        words_in(Path::new(name), text.as_bytes())
    }

    /// The search shows where a word is. A key would be found by its beginning.
    #[test]
    fn no_line_that_looks_like_a_key_is_kept_for_the_search() {
        let text = "Green tea\nThe password is winter\nsk-abcdefghijklmnop\nBlack tea";
        assert_eq!(words_of("tea.md", text), "Green tea\nBlack tea");
    }

    #[test]
    fn of_a_page_only_what_one_reads_is_kept_for_the_search() {
        for page in [
            "<style>p { color: red }</style><h1>Till</h1><script>let hidden = 1;</script><p>Open</p>",
            "<STYLE>p { color: red }</STYLE><h1>Till</h1><SCRIPT>let hidden = 1;</SCRIPT><p>Open</p>",
            "<h1>Till</h1><p>Open</p><script>let hidden = 1 > 0;",
        ] {
            let words = words_of("till.html", page);
            assert_eq!(words.split_whitespace().collect::<Vec<_>>(), ["Till", "Open"], "{page}");
        }
    }

    #[test]
    fn of_a_long_table_a_small_picture_gets_the_first_rows() {
        let shows = |text: String| {
            let body = Body::Words { text, done: true };
            let it =
                Item { id: ItemId::new(), thing: ThingId::new(), n: 1, rev: 1, at: 1, run: None, stands: None, body };
            showed(Some(it)).unwrap()
        };
        let table = format!("**Cups**\n{}", "| Green | 38 |\n".repeat(1_000));
        assert_eq!(shows(table).lines().count(), ROWS);
        let chart = format!("```chart\n{}```", "1\n".repeat(100));
        assert_eq!(shows(chart.clone()), chart, "half a chart is none");
    }
}
