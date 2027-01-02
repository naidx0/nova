//! What came out of a turn for the person to look at: what the agent opened for them, and what it names in its last words.
//! Never all that it changed, and nothing that only stood on its way.

use crate::{errands, site};
use nova_model::files::{self, FileKind};
use nova_model::tools::{What, is, links_at};
use nova_model::{Body, Item, Kind, Ms, RunId, Site, ThingId, Tool};
use nova_store::{Result, Write};
use std::{
    borrow::Cow,
    collections::HashSet,
    ops::Range,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

/// More than this is a list of changes, and stands in the words.
const MOST: usize = 12;
/// So many files beside each other are a list of what changed, and nobody is to look at one of them.
const LIST: usize = 4;
/// What a name stands in, in Markdown.
const AROUND: [char; 11] = ['\n', '`', '(', ')', '[', ']', '<', '>', '"', '*', '|'];
/// What stands behind a name in a sentence.
const BEHIND: [char; 6] = ['.', ',', ';', ':', '!', '?'];
/// Some disks count whole seconds.
const SLACK: Ms = 1_000;
/// A site that is made while somebody asks for it needs a moment.
const SOON: Duration = Duration::from_secs(2);
/// In folders with these names lies what programs keep for themselves.
const OWN: [&str; 9] = ["node_modules", "target", "cache", ".cache", "caches", "logs", "log", "__pycache__", ".next"];

/// What a turn says of itself.
#[derive(Default)]
pub struct Told {
    /// What the agent opened for the person, the last one first.
    pub shown: Vec<String>,
    /// Of Nova's own talk: what came out of the one session that its last words name.
    pub of: Option<String>,
    /// Its last words.
    pub words: String,
    /// It changed files.
    pub changed: bool,
    /// The commands it ran, and what they said.
    pub ran: String,
}

/// Of a file and of a site of this computer. What else an agent opens did not come out of its work.
pub fn address(kind: &Kind) -> Option<String> {
    let Kind::Page { url, .. } = kind else { return None };
    files::local(url).or_else(|| url.starts_with("file:").then(|| url.clone()))
}

/// `items`: the last ones of its session, the newest first.
pub fn told(w: &Write, thing: ThingId, items: Vec<Item>, run: RunId) -> Result<Told> {
    let is_nova = w.thing(thing)?.is_some_and(|it| errands::is_nova(&it));
    let (mut told, mut ends) = (Told::default(), false);
    for item in items.into_iter().filter(|item| item.run == Some(run)) {
        match item.body {
            Body::Words { text, .. } if !ends => told.words = format!("{text}\n{}", told.words),
            Body::Did(did) => {
                ends = true;
                if did.what == What::Opened
                    && did.shown
                    && let Some(it) = did.thing.map_or(Ok(None), |id| w.thing(id))?
                {
                    told.shown.extend(address(&it.kind));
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
    if told.shown.is_empty() && is_nova {
        told.of = of_named(w, &told.words)?;
    }
    Ok(told)
}

/// Nova says what is done by the session that did it. Of several nobody knows which one the person wants to see.
fn of_named(w: &Write, words: &str) -> Result<Option<String>> {
    let named: Vec<_> = links_at(words).map(|at| &words[at]).collect();
    if named.is_empty() {
        return Ok(None);
    }
    let all = w.thread_names()?;
    let mut its = all.iter().map(|it| it.0).filter(|id| named.iter().any(|link| is(id.0, link)));
    let (Some(one), None) = (its.next(), its.next()) else { return Ok(None) };
    let last = w.newest_of(one, (0, u64::MAX), "ended", 1)?.pop();
    Ok(last.and_then(|it| if let Body::Ended(it) = it.body { it.result(|_| false).map(str::to_owned) } else { None }))
}

/// Of what the agent showed, or of what Nova tells of, the last one that is still there: a file, whatever it is and however old, or a site that shows a page.
pub fn shown(told: &Told, made: &[String], sites: &mut Vec<Site>, folder: &Path) -> Option<String> {
    let (mut servers, mut there): (Vec<Vec<&str>>, _) = (vec![], None);
    for url in told.shown.iter().chain(&told.of) {
        there = match (made.iter().find(|it| files::one_thing(it, url)), files::file_path(url)) {
            (Some(it), _) => Some(it.clone()),
            (_, Some(path)) => files::within(folder, &path).and_then(|it| files::there(&it)).map(|it| it.0),
            _ => {
                match servers.iter_mut().find(|it| files::one_thing(it[0], url)) {
                    Some(pages) => pages.push(url),
                    None => servers.push(vec![url]),
                }
                None
            }
        };
        if there.is_some() {
            break;
        }
    }
    servers.truncate(MOST);
    let at = |url: &str| told.shown.iter().position(|it| it == url);
    let Some((url, name)) = site::first_of_each(&servers, SOON).into_iter().flatten().min_by_key(|it| at(it.0)) else {
        return there;
    };
    sites.push(Site { port: files::door(url)?, name });
    Some(url.to_owned())
}

/// The addresses of all of it, each thing once: sites of this computer that show a page now, then files that have something
/// to look at and were written since this time. A site is of this turn when files changed in it or a command told its port.
/// Then the programs that it names: they stand in the Library alone, for who asks for them. Last what of the first ones it names only
/// in a list of many.
pub fn all(told: &Told, folder: &Path, since: Ms) -> (Vec<String>, Vec<Site>, Vec<String>, Vec<String>) {
    let (mut urls, mut wrote, mut code) = (vec![], vec![], vec![]);
    // What a sentence names, or a line of its own.
    let mut named = HashSet::new();
    let mut add = |name: &str, in_list: bool| {
        if let Some(url) = files::local(name) {
            named.extend(Some(url.clone()).filter(|_| !in_list));
            urls.push(url);
        } else if FileKind::of(name) != FileKind::Text
            && let Some(url) = written(name, folder, since)
        {
            named.extend(Some(url.clone()).filter(|_| !in_list));
            if !wrote.contains(&url) {
                wrote.push(url);
            }
        } else if files::is_code_name(name)
            && let Some(url) = written(name, folder, since)
            && !code.contains(&url)
        {
            code.push(url);
        }
    };
    told.shown.iter().for_each(|it| add(it, false));
    let lists = lists(&told.words);
    // One in backticks or in a link can have spaces.
    for part in told.words.split(AROUND) {
        for name in std::iter::once(part.trim()).chain(part.split_whitespace()) {
            let at = name.as_ptr().addr() - told.words.as_ptr().addr();
            add(name.trim_end_matches(BEHIND), lists.iter().any(|it| it.contains(&at)));
        }
    }
    let mine =
        |port: u16| told.changed || told.ran.split(|c: char| !c.is_ascii_digit()).any(|it| it == port.to_string());
    let mut sites = vec![];
    let mut made = vec![];
    let (ports, servers): (Vec<_>, Vec<_>) =
        files::sites(urls.iter().map(|it| &**it)).into_iter().filter(|it| mine(it.0)).take(MOST).unzip();
    for (port, found) in ports.into_iter().zip(site::first_of_each(&servers, SOON)) {
        let Some((url, name)) = found else { continue };
        sites.push(Site { port, name });
        made.push(url.to_owned());
    }
    made.extend(wrote);
    made.truncate(MOST);
    code.truncate(MOST);
    let listed = made.iter().filter(|it| !named.contains(*it)).cloned().collect();
    (made, sites, code, listed)
}

/// Where these words are a list of many files: lines under each other that each begin with a sign or a name, or one sentence.
fn lists(words: &str) -> Vec<Range<usize>> {
    let (mut all, mut lines, mut names) = (vec![], vec![], HashSet::new());
    let mut ends = |lines: &mut Vec<Range<usize>>, names: &mut HashSet<Cow<str>>| {
        all.extend(lines.drain(..).filter(|_| names.len() >= LIST));
        names.clear();
    };
    let (mut at, mut alone) = (0, vec![]);
    for line in words.split_inclusive('\n') {
        let (from, text) = (at, line.trim());
        at += line.len();
        // The head of a group does not end the list, and is none of it.
        let head = text.starts_with(['#', '`']) && file_names(text).next().is_none() || text.ends_with(':');
        if text.is_empty() || head {
            alone.push((from, line));
        } else if is_of_a_list(line, !lines.is_empty()) {
            lines.push(from..at);
            names.extend(file_names(text));
        } else {
            ends(&mut lines, &mut names);
            alone.push((from, line));
        }
    }
    ends(&mut lines, &mut names);
    for (from, line) in alone {
        let mut from = from;
        for it in sentences(line) {
            if file_names(it).collect::<HashSet<_>>().len() >= LIST {
                all.push(from..from + it.len());
            }
            from += it.len();
        }
    }
    all
}

/// `goes_on`: the line before it is one, too, and this one can be more of it.
fn is_of_a_list(line: &str, goes_on: bool) -> bool {
    let text = line.trim();
    let behind = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let counts = behind.len() < text.len() && (behind.starts_with(". ") || behind.starts_with(") "));
    let begins = || text.split(AROUND).flat_map(str::split_whitespace).next().is_some_and(|it| file_name(it).is_some());
    counts
        || ["- ", "* ", "+ ", "• ", "|", "├", "└", "│"].iter().any(|it| text.starts_with(it))
        || goes_on && line.starts_with([' ', '\t'])
        || begins() && sentences(text).count() == 1
}

/// Each with what stands behind it, so that all of them are the line.
fn sentences(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let ends = |(at, c): (usize, char)| {
            (c.is_whitespace() && rest[..at].ends_with(['.', '!', '?']) && !rest[at..].trim().is_empty()).then_some(at)
        };
        let end = rest.char_indices().find_map(ends).unwrap_or(rest.len());
        let (it, more) = rest.split_at(end);
        rest = more;
        (!it.is_empty()).then_some(it)
    })
}

fn file_names(text: &str) -> impl Iterator<Item = Cow<'_, str>> {
    text.split(AROUND).flat_map(str::split_whitespace).filter_map(file_name)
}

/// What reads like a file or a site of this computer, whether or not it is there: a list names also what was taken away. All
/// addresses of one server are one.
fn file_name(word: &str) -> Option<Cow<'_, str>> {
    let word = word.trim_matches('\'').trim_end_matches(BEHIND);
    if let Some(port) = files::local(word).and_then(|it| files::door(&it)) {
        return Some(format!("localhost:{port}").into());
    }
    // "app.js:12" is a place in it.
    let word = word.rsplit_once(':').filter(|it| it.1.bytes().all(|c| c.is_ascii_digit())).map_or(word, |it| it.0);
    let (name, end) = word.rsplit(['/', '\\']).next()?.rsplit_once('.')?;
    // Neither "1.2" nor "e.g", and no address of the web.
    let is = end.starts_with(|c: char| c.is_ascii_alphabetic())
        && end.len() <= 10
        && end.bytes().all(|c| c.is_ascii_alphanumeric())
        && name.len() + end.len() > 2
        && (!word.contains("://") || word.starts_with("file:"));
    is.then(|| word.trim_start_matches("./").into())
}

/// The address of a file that was written since then.
fn written(name: &str, folder: &Path, since: Ms) -> Option<String> {
    let name = files::file_path(name).unwrap_or_else(|| files::plain(name));
    let path = files::within(folder, &name)?;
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
        let told = |shown: &[String]| Told { shown: shown.to_vec(), words: words.into(), ..Told::default() };
        let (it, _, code, _) = all(&told(&[]), &folder, 2_000_000);
        let short: Vec<_> = it.iter().map(|it| it.rsplit('/').next().unwrap()).collect();
        assert_eq!(short, ["report.md", "my%20cup.glb", "chart.svg"], "{it:?}");
        assert!(code.len() == 1 && code[0].ends_with("pay.ts"), "a program is named by itself: {code:?}");
        // What was opened comes first and is not there twice.
        let it = all(&told(&it[2..]), &folder, 2_000_000).0;
        assert!(it[0].ends_with("chart.svg") && it.len() == 3, "{it:?}");
    }

    /// A page is the result when a sentence names it or it has a line of its own. Among four or more in a list of what changed it is one
    /// of many files, and nobody is to look at it (#755, number 184).
    #[test]
    fn what_stands_only_in_a_list_of_many_is_told_as_such() {
        let room = tempfile::tempdir().unwrap();
        let folder = files::real(room.path()).unwrap();
        for name in ["index.html", "my shop.html", "style.css", "app.js", "data.json", "before.png"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let listed = |words: &str| {
            let told = Told { words: words.into(), ..Told::default() };
            let (made, _, _, listed) = all(&told, &folder, 2_000_000);
            assert!(made.iter().any(|it| it.ends_with(".html")), "{words}: {made:?}");
            assert!(listed.iter().all(|it| made.contains(it)), "{words}: {listed:?}");
            listed.iter().any(|it| it.ends_with(".html"))
        };
        for words in [
            "I fixed the header in index.html.",
            "The shop is ready.\n\nindex.html",
            "Open [the shop](index.html) or `my shop.html`.",
            "Changed:\n- index.html\n- style.css\n- app.js",
            "I changed index.html, style.css and app.js.",
            // Named by itself, and once more in the list.
            "The page is index.html. I changed:\n\n- index.html\n- style.css\n- app.js\n- data.json",
            "I changed style.css, app.js, data.json and before.png. Open index.html.",
            // The same one again is no other.
            "index.html has a header. In index.html it stays. index.html is small, index.html is quick, index.html is done.",
            // A number and a short word are no files.
            "Version 1.2, 1.3 and 1.4 are in index.html, e.g. for 0.5.",
        ] {
            assert!(!listed(words), "{words}");
        }
        let one = "It runs: http://127.0.0.1:3000/#a http://127.0.0.1:3000/#b http://localhost:3000 http://localhost:3000/mcp";
        assert!(lists(one).is_empty(), "four addresses of one server");
        for words in [
            "Changed:\n- index.html\n- style.css\n- app.js\n- data.json",
            "Changed:\n\n1. `index.html`: the header\n2. `style.css`: its color\n3. `app.js`\n\n4. `data.json`",
            "## Page\n- **index.html** has a header\n- style.css\n\n## Code\n- app.js\n- data.json\n\nAll tests pass.",
            "| File | What |\n|---|---|\n| index.html | header |\n| style.css | color |\n| app.js | |\n| data.json | |",
            "```\nshop/\n├── index.html\n├── style.css\n├── app.js\n└── data.json\n```",
            "index.html\nstyle.css\napp.js\ndata.json",
            "I changed index.html, style.css, app.js and data.json.",
            "- `my shop.html`\n- `style.css`\n- `app.js`\n- `data.json`",
            // It does not matter that the others are older or gone.
            "Changed: index.html, old/a.ts, old/b.ts, old/c.ts.",
        ] {
            assert!(listed(words), "{words}");
        }
    }

    /// At the end of a turn sites are asked what they show, and one that takes the call and says nothing holds it up for as long as Nova
    /// waits for one. Twelve of them hold it up no longer: an agent had opened twelve pages of servers that were not there, and on
    /// Windows, where nobody at all is only found out by waiting, its turn went on for most of a minute after its last word.
    #[test]
    fn many_sites_that_say_nothing_hold_up_the_end_of_a_turn_no_longer_than_one() {
        let doors: Vec<_> = (0..12).map(|_| std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap()).collect();
        let urls: Vec<_> =
            doors.iter().map(|it| format!("http://localhost:{}/", it.local_addr().unwrap().port())).collect();
        let room = tempfile::tempdir().unwrap();
        let folder = files::real(room.path()).unwrap();
        for changed in [false, true] {
            let told = Told { shown: urls.clone(), changed, ..Told::default() };
            let begins = std::time::Instant::now();
            let (made, mut sites, ..) = all(&told, &folder, 0);
            let it = shown(&told, &made, &mut sites, &folder);
            assert!(made.is_empty() && sites.is_empty() && it.is_none(), "{made:?} {sites:?} {it:?}");
            assert!(begins.elapsed() < 4 * SOON, "changed: {changed}, {:?}", begins.elapsed());
        }
    }
}
