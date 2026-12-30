//! An answer that is a page, where it stands large: beside its session or in a tab of its own. It lies as a file in Nova's own
//! folder, so it is there again tomorrow, and it is shut in there as it is in the talk. And the one file that such a page may
//! name: it is read for the page, which gets what it says and never the file.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use nova_desk::View;
use nova_model::{Kind, Profile, ThingId, files};
use nova_pages::{News as Says, Shut, Small, Told};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Web, page_mut, seen, tiny, web};
use crate::files::watch::Watch;
use crate::nova::Nova;

/// Where they lie, and what is said beside each.
const FOLDER: &str = "answers";
const ABOUT: &str = "about.json";
/// Letters of a file. A page takes no more.
const MOST: u64 = 200_000;

/// Whose answer it is, and the file that it names, or nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct About {
    thing: ThingId,
    #[serde(default)]
    data: String,
}

/// One that is open.
pub struct Whole {
    about: About,
    /// As its page has them.
    style: String,
    data: Option<Rc<str>>,
    /// What is wrong with its file, for the line above it.
    why: String,
    /// What it wrote into the box last.
    wrote: String,
    says: Shut,
    loaded: bool,
}

/// Before an engine has it.
pub struct Opens {
    pub address: String,
    pub is: Whole,
}

/// What stands in a file, as JSON. `why`: what is wrong with it, for the line under the page.
#[derive(Clone, Default)]
pub struct File {
    pub json: Option<Rc<str>>,
    pub why: String,
    path: Option<PathBuf>,
    /// In which its session worked then.
    folder: Option<PathBuf>,
    /// Somebody still writes it, and what it said before counts until then.
    half: bool,
}

/// And those that somebody asked for already.
#[derive(Default)]
pub struct Files(pub(super) HashMap<(ThingId, String), File>, HashSet<(ThingId, String)>);

pub fn file<'a>(nova: &'a Nova, thing: ThingId, name: &str) -> Option<&'a File> {
    nova.see::<Files>().0.get(&(thing, name.to_owned()))
}

/// The first page that names it asks for it, once.
pub fn asks(nova: &mut Nova, thing: ThingId, name: &str) {
    if nova.quiet::<Files>().1.insert((thing, name.to_owned())) {
        looks_at(nova, thing, name);
    }
}

/// Before each picture: a session that got a copy of its own, or whose copy went into the project, has its files elsewhere.
fn moves(nova: &mut Nova) {
    let its = |(of, file): (&(ThingId, String), &File)| {
        let folder = nova.desk.is_here(of.0).then(|| crate::files::works_in(nova, of.0))?;
        (folder != file.folder).then(|| (of.clone(), folder))
    };
    let all: Vec<_> = nova.see::<Files>().0.iter().filter_map(its).collect();
    for (of, folder) in all {
        if let Some(it) = nova.quiet::<Files>().0.get_mut(&of) {
            it.folder = folder;
        }
        looks_at(nova, of.0, &of.1);
    }
}

/// Nobody pressed, so it is only what really lies in the folder in which the session works.
pub fn looks_at(nova: &mut Nova, thing: ThingId, name: &str) {
    if !nova.desk.is_here(thing) {
        let why = format!("{name} lies on another computer, so this page cannot show it.");
        return came(nova, thing, name.into(), File { why, ..File::default() });
    }
    let folder = crate::files::works_in(nova, thing);
    let (name, post) = (name.to_owned(), nova.post());
    std::thread::spawn(move || {
        let got = folder.as_deref().map_or(Err(AWAY), |it| says(it, &name));
        let path = folder.as_deref().and_then(|it| lies(it, &name));
        let half = got == Err(HALF);
        let why = got.as_ref().err().map_or(String::new(), |why| format!("{name} {why}"));
        let json = got.ok();
        post.send(move |n| came(n, thing, name, File { json: json.map(Into::into), why, path, folder, half }));
    });
}

/// Where it lies, or will lie: nothing outside of the folder is looked at, not even whether it is there.
fn lies(folder: &Path, name: &str) -> Option<PathBuf> {
    let plain = Path::new(name).components().all(|it| matches!(it, std::path::Component::Normal(_)));
    files::inside(folder, name)
        .or_else(|| files::within(folder, name).filter(|it| plain && it.starts_with(folder) && !it.exists()))
}

const AWAY: &str = "is not in the folder of this session.";
const LONG: &str = "is too long for a page.";
const HALF: &str = "is not whole JSON yet.";

/// As JSON, whatever it is: a table gives its rows, each with the names of its columns, and all else is one text.
fn says(folder: &Path, name: &str) -> Result<String, &'static str> {
    use std::io::Read;
    let path = files::inside(folder, name).ok_or(AWAY)?;
    let is = |it: std::io::Result<std::fs::Metadata>| it.is_ok_and(|it| it.is_file());
    // Who opens a pipe waits until somebody writes into it, and that can be never.
    let file = Some(&path).filter(|it| is(std::fs::metadata(it))).and_then(|it| opened(it).ok()).ok_or(AWAY)?;
    if !is(file.metadata()) {
        return Err(AWAY);
    }
    let mut text = String::new();
    let read = file.take(MOST + 1).read_to_string(&mut text);
    if read.as_ref().is_ok_and(|it| *it as u64 > MOST) {
        return Err(LONG);
    }
    read.map_err(|_| "is no text, so this page cannot show it.")?;
    let ends = |it: &str| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(it));
    let json = if ends("json") {
        serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).map_err(|_| HALF)?
    } else if ends("csv") || ends("tsv") {
        rows(crate::files::read::cells(&text, if ends("tsv") { '\t' } else { ',' }))
    } else {
        Value::String(text)
    };
    let json = json.to_string();
    if json.len() as u64 > MOST { Err(LONG) } else { Ok(json) }
}

/// It can have become a pipe since somebody looked.
fn opened(path: &Path) -> std::io::Result<std::fs::File> {
    let mut how = std::fs::OpenOptions::new();
    #[cfg(target_os = "macos")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut how, libc::O_NONBLOCK);
    how.read(true).open(path)
}

fn rows(all: Vec<Vec<String>>) -> Value {
    let mut all = all.into_iter();
    let heads = all.next().unwrap_or_default();
    all.map(|row| Value::Object(heads.iter().cloned().zip(row.into_iter().map(Value::String)).collect())).collect()
}

fn came(nova: &mut Nova, thing: ThingId, name: String, mut file: File) {
    if let Some(path) = &file.path {
        nova.see::<Watch>().follows(nova, &files::file_url(&path.to_string_lossy()));
    }
    let all = &mut nova.quiet::<Files>().0;
    let was = all.get(&(thing, name.clone()));
    if file.half {
        file.json = was.and_then(|it| it.json.clone());
    }
    let same = was.is_some_and(|was| (&was.json, &was.why) == (&file.json, &file.why));
    all.insert((thing, name.clone()), file);
    if same {
        return;
    }
    tiny::file_says(nova, thing, &name);
}

/// Somebody wrote this file. The pages that name it hear what it says now.
pub fn written_again(nova: &mut Nova, path: &Path) {
    let its = |it: &File| it.path.as_ref().is_some_and(|it| files::bare(it) == files::bare(path));
    let all: Vec<_> = nova.see::<Files>().0.iter().filter(|(_, it)| its(it)).map(|(of, _)| of.clone()).collect();
    all.into_iter().for_each(|(thing, name)| looks_at(nova, thing, &name));
}

/// Puts it into a file, and opens that.
pub fn opens(nova: &mut Nova, thing: ThingId, title: &str, data: &str, html: &str, alone: bool) {
    let mut key = DefaultHasher::new();
    (thing.0, data, html).hash(&mut key);
    let folder = nova.data.join(FOLDER).join(format!("{:016x}", key.finish()));
    let name = called(title);
    let about = About { thing, data: data.into() };
    let path = folder.join(format!("{name}.html"));
    let put = || -> std::io::Result<()> {
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(ABOUT), serde_json::to_vec(&about)?)?;
        std::fs::write(&path, html)
    };
    let there = put().ok().and_then(|()| files::there(&path));
    let Some((url, _)) = there else { return nova.tell("This page could not be written to the disk.") };
    let page = Kind::Page { url, profile: Profile::Mine };
    nova.act_then_type(|d| if alone { d.page_as_tab(thing, page, &name) } else { d.page_beside(thing, page, &name) });
}

/// Its title as the name of a file, on every system.
fn called(title: &str) -> String {
    let name: String =
        title.chars().map(|it| if it.is_alphanumeric() || " -_".contains(it) { it } else { ' ' }).collect();
    let name = nova_model::clip(&name.split_whitespace().collect::<Vec<_>>().join(" "), 60);
    let taken = ["con", "prn", "aux", "nul"].iter().any(|it| name.eq_ignore_ascii_case(it));
    if name.is_empty() || taken { "Page".into() } else { name.trim_end_matches('\u{2026}').trim().into() }
}

/// What is wrong with the file of an answer that stands here, and nothing when that is well.
pub fn lacks(nova: &Nova, thing: ThingId) -> Option<&str> {
    seen(nova).open.get(&thing)?.whole.as_ref().map(|it| &*it.why)
}

/// The page at this address, when it is an answer that lies in Nova's own folder. What the engine opens is that page shut in.
pub fn of(nova: &Nova, url: &str) -> Option<Opens> {
    let path = PathBuf::from(files::file_path(url)?);
    let folder = files::real(&nova.data.join(FOLDER)).ok()?;
    if !files::bare(&path).starts_with(files::bare(&folder)) {
        return None;
    }
    let html = std::fs::read_to_string(&path).unwrap_or_default();
    let about = std::fs::read(path.with_file_name(ABOUT)).ok().and_then(|it| serde_json::from_slice(&it).ok());
    let about: About = about.unwrap_or(About { thing: ThingId(Default::default()), data: String::new() });
    let style = web_style(nova);
    let (data, why) =
        file(nova, about.thing, &about.data).map(|it| (it.json.clone(), it.why.clone())).unwrap_or_default();
    let has = data.as_deref().or((!about.data.is_empty()).then_some("null"));
    let small = Small { html: &html, style: &style, letters: tiny::LETTERS, wide: 0, whole: true, data: has };
    // Too long: it says so instead of standing there open.
    let address = small.address().or_else(|| Small { html: "<p>This page is too long.", ..small }.address())?;
    Some(Opens {
        address,
        is: Whole { about, style, data, why, wrote: String::new(), says: Shut::default(), loaded: false },
    })
}

fn web_style(nova: &Nova) -> String {
    nova.see::<Web>().tiny.style.clone()
}

/// Before each picture: each one that somebody sees hears what is other now, the look and what its file says. One that
/// nobody sees sleeps on.
pub fn tells(nova: &mut Nova, shown: impl Fn(ThingId) -> bool) {
    if !nova.unseen {
        moves(nova);
    }
    if nova.unseen || !seen(nova).open.values().any(|it| it.whole.is_some()) {
        return;
    }
    let style = web_style(nova);
    let mut all = vec![];
    for (id, page) in seen(nova).open.iter().filter(|it| shown(*it.0)).filter_map(|it| Some((it.1.id?, it.1))) {
        let Some(whole) = &page.whole else { continue };
        let its = file(nova, whole.about.thing, &whole.about.data);
        // It is not there, or not to be shown: then what it said before is not true any more.
        let data = its.map(|it| it.json.clone().unwrap_or_else(|| "null".into()));
        let new = data.filter(|it| whole.data.as_ref() != Some(it));
        let why = its.map_or("", |it| &it.why);
        let told = Told {
            style: (whole.style != style).then(|| style.clone()),
            data: new.as_ref().and_then(|it| serde_json::from_str(it).ok()),
            html: None,
        };
        if told != Told::default() || whole.why != why {
            all.push((id, told, new, why.to_owned()));
        }
    }
    for (id, told, new, why) in all {
        let page = web(nova).open.values_mut().find(|it| it.id == Some(id));
        if let Some(whole) = page.and_then(|it| it.whole.as_mut()) {
            whole.style.clone_from(&style);
            whole.data = new.or_else(|| whole.data.take());
            whole.why = why;
        }
        if told != Told::default() {
            seen(nova).pages.iter().for_each(|pages| pages.tells(id, &told, 0));
        }
    }
}

/// True: such a page said it, and it is none of the web: no address of its own is kept, and its title is what it says.
pub fn hear(nova: &mut Nova, thing: ThingId, says: &Says) -> bool {
    let Some(page) = page_mut(nova, thing) else { return false };
    let Some(whole) = &mut page.whole else { return false };
    match says {
        Says::Loaded { ok: true } => {
            let about = whole.about.clone();
            // Loaded again it is as it was at first.
            if std::mem::replace(&mut whole.loaded, true) {
                (whole.style, whole.data, whole.says) = (String::new(), None, Shut::default());
            }
            (page.loading, page.came) = (false, true);
            if !about.data.is_empty() {
                looks_at(nova, about.thing, &about.data);
            }
            true
        }
        Says::Title(title) => {
            let Some(says) = Shut::read(title) else { return true };
            let was = std::mem::replace(&mut whole.says, says.clone());
            let words = nova_model::inert(
                says.said.1.trim_start_matches(|it: char| it == '/' || it.is_whitespace()).trim_end(),
            );
            if says.said.0 > was.said.0 && !words.is_empty() {
                let (to, wrote) = (whole.about.thing, std::mem::replace(&mut whole.wrote, words.clone()));
                writes(nova, to, &wrote, &words);
            }
            true
        }
        Says::Address(_) | Says::Icon(_) => true,
        // It opens nothing: the engine made it already, and nobody wants it.
        Says::Opened { page, .. } => {
            web(nova).close(*page);
            true
        }
        Says::Link { .. } | Says::Download { .. } | Says::Starts(_) | Says::Looks(_) => true,
        _ => false,
    }
}

/// Into the box of the session whose answer it is. It is never sent.
fn writes(nova: &mut Nova, to: ThingId, wrote: &str, words: &str) {
    if nova.desk.thing(to).is_none() {
        return nova.tell("The session of this page is not there any more.");
    }
    let text = tiny::joins(&nova.desk.paper(to).text, wrote, words);
    nova.act(|d| d.typed(to, &text));
    let there = nova.desk.tab().is_some_and(|tab| tab.pane_of(View::Thing(to)).is_some());
    if !there {
        nova.tell("It stands in the box of its session.");
    }
}

#[cfg(test)]
mod tests {
    use nova_desk::Ground;
    use nova_model::{Copied, Copying};
    use nova_pages::PageId;

    use super::*;
    use crate::shown::tests::{answer, says as says_page};
    use crate::talk::tests::thing;
    use crate::tests::Screen;

    const PAGE: &str = "Here:\n\n```page\ntitle Rooms / May\ndata rooms.json\n<body><h2>{title}</h2>\n```\n";

    /// The folder in which its session works.
    fn folder(s: &Screen) -> PathBuf {
        let folder = works(s);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn works(s: &Screen) -> PathBuf {
        crate::files::works_in(&s.window.nova, thing(s)).unwrap()
    }

    fn asked(s: &Screen) -> Option<String> {
        web_of(s).tiny.asked()
    }

    fn web_of(s: &Screen) -> &Web {
        s.window.nova.see()
    }

    /// The file is not there, comes, changes, is written half, and gets too long. No new answer is needed for any of it.
    #[test]
    fn a_page_shows_what_its_file_says_whenever_that_changes() {
        let mut s = answer("Good");
        web(&mut s.window.nova).tiny.pretend();
        says_page(&mut s, PAGE);
        let line = |s: &Screen| s.each(".inlay-lacks:not([hidden])").join("");
        s.until("that it is not there", |s| line(s) == "rooms.json is not in the folder of this session.");
        s.until("a page without it", |s| asked(s).as_deref() == Some("null"));
        let file = folder(&s).join("rooms.json");
        for title in ["May", "June"] {
            std::fs::write(&file, format!(r#"{{"title":"{title}","of":"{title}{title}"}}"#)).unwrap();
            s.until(title, |s| asked(s).is_some_and(|it| it.contains(title)));
            assert_eq!(line(&s), "");
        }
        std::fs::write(&file, r#"{"title":"#).unwrap();
        s.until("that somebody writes it", |s| line(s) == "rooms.json is not whole JSON yet.");
        assert!(asked(&s).is_some_and(|it| it.contains("June")), "and what it said counts meanwhile");
        std::fs::write(&file, format!("[{}1]", "1,".repeat(MOST as usize))).unwrap();
        s.until("that it is too long", |s| line(s) == "rooms.json is too long for a page.");
        // A page with nothing in it was drawn before, so nobody draws it again.
        let holds = |s: &Screen| tiny::holds(&s.window.ui, s.one(".inlay")).unwrap();
        s.until("nothing of it", |s| holds(s) == "null");
        std::fs::write(&file, r#"{"title":"July"}"#).unwrap();
        s.until("July", |s| holds(s).contains("July"));
        // Many a file is looked at after it, and it is followed all the same.
        for n in 0..60 {
            s.window.nova.see::<Watch>().looks(&s.window.nova, &format!("file:///nowhere/{n}.md"));
        }
        std::fs::write(&file, r#"{"title":"August"}"#).unwrap();
        s.until("August", |s| holds(s).contains("August"));
        std::fs::remove_file(&file).unwrap();
        s.until("that it is gone", |s| line(s) == "rooms.json is not in the folder of this session.");
        assert_eq!(holds(&s), "null", "no number stands there that is not true any more");
    }

    /// Who works in a copy of the project writes its file there, and once that went into the project it lies there.
    #[test]
    fn a_page_follows_its_session_into_its_copy_and_back() {
        let mut s = answer("Good");
        web(&mut s.window.nova).tiny.pretend();
        let own = folder(&s);
        std::fs::write(own.join("rooms.json"), r#"{"title":"Project"}"#).unwrap();
        let copy = own.join("its-copy");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("rooms.json"), r#"{"title":"Copy"}"#).unwrap();
        let of = thing(&s);
        let is = |s: &mut Screen, is| {
            let mut it = s.window.nova.desk.thing(of).unwrap().clone();
            // No later word of the engine about it counts.
            let was = it.rev;
            it.rev += 1_000_000;
            it.copy = Some(Box::new(Copied { folder: copy.to_string_lossy().into(), is, ..Copied::default() }));
            let rows = vec![nova_model::Row::Thing(it)];
            s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev: 0, rows, anew: false }));
            let said = s.window.nova.desk.thing(of).unwrap().rev;
            s.frame();
            let row = s.window.nova.desk.thing(of).unwrap();
            if row.rev != was + 1_000_000 {
                eprintln!(
                    "PROBE copy: was {was} said {said} is {} mark {:?} copy {}",
                    row.rev,
                    row.mark,
                    row.copy.is_some()
                );
            }
        };
        is(&mut s, Copying::There);
        assert_eq!(works(&s), copy);
        says_page(&mut s, PAGE);
        let holds =
            |s: &Screen| s.all(".inlay").first().and_then(|it| tiny::holds(&s.window.ui, *it)).unwrap_or_default();
        s.until("what lies in the copy", |s| holds(s).contains("Copy"));
        is(&mut s, Copying::Taken);
        assert_eq!(works(&s), own);
        s.until("what lies in the project", |s| holds(s).contains("Project"));
    }

    /// Nobody writes into it, and nobody waits for that.
    #[cfg(unix)]
    #[test]
    fn a_pipe_with_the_name_of_a_file_holds_nothing_up() {
        let work = std::env::temp_dir().join(format!("nova-pipe-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(work.join("rooms.json")).status().unwrap().success());
        let (tell, hears) = std::sync::mpsc::channel();
        let its = work.clone();
        std::thread::spawn(move || tell.send(says(&its, "rooms.json")));
        assert_eq!(hears.recv_timeout(std::time::Duration::from_secs(10)).expect("it waits"), Err(AWAY));
        std::fs::remove_dir_all(&work).unwrap();
    }

    #[test]
    fn a_page_has_only_files_of_the_folder_of_its_session() {
        let at = std::env::temp_dir().join(format!("nova-whole-{}", std::process::id()));
        let work = at.join("work");
        std::fs::create_dir_all(work.join("deep")).unwrap();
        std::fs::write(at.join("other.json"), "1").unwrap();
        std::fs::write(work.join("deep").join("own.json"), "[1]").unwrap();
        std::fs::write(work.join("all.csv"), "name,left\n\"Tea, green\",3\n").unwrap();
        std::fs::write(work.join("words.md"), "# </script>").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(at.join("other.json"), work.join("link.json")).unwrap();
        let other = at.join("other.json").to_string_lossy().into_owned();
        for name in
            ["../other.json", "deep/../../other.json", &other, "link.json", "deep", "", "~/x.json", "//far/x/y.json"]
        {
            assert_eq!(says(&work, name), Err(AWAY), "{name}");
            assert!(
                name == "deep"
                    || name.is_empty()
                    || name == "link.json" && cfg!(windows)
                    || lies(&work, name).is_none(),
                "{name}"
            );
        }
        assert_eq!(says(&work, "deep/own.json").as_deref(), Ok("[1]"));
        let rows = says(&work, "all.csv").unwrap();
        let rows: Value = serde_json::from_str(&rows).unwrap();
        assert_eq!(rows, serde_json::json!([{ "name": "Tea, green", "left": "3" }]));
        assert_eq!(says(&work, "words.md").as_deref(), Ok(r##""# </script>""##));
        std::fs::remove_dir_all(&at).unwrap();
    }

    /// One press, and it stands beside its session, shut in as it was, with its own name. It hears the look and its file, and
    /// what the person says there stands in the box of its session.
    #[test]
    fn an_answer_stands_beside_its_session_and_is_shut_in_there_too() {
        let mut s = answer("Good");
        web(&mut s.window.nova).tiny.pretend();
        says_page(&mut s, PAGE);
        std::fs::write(folder(&s).join("rooms.json"), r#"{"title":"May"}"#).unwrap();
        s.until("its file", |s| asked(s).is_some_and(|it| it.contains("May")));
        let of_ = thing(&s);
        let button = s.one(".inlay-ways [title='Open beside']");
        s.window.ui.click(button);
        s.until("it stands there", |s| web_of(s).open.values().any(|it| it.whole.is_some()));
        let (it, url) = web_of(&s).open.iter().map(|(it, page)| (*it, page.address.clone())).next().unwrap();
        assert_eq!(s.window.nova.desk.thing(it).unwrap().name, "Rooms May");
        assert!(url.ends_with("/Rooms%20May.html"), "{url}");
        let opens = of(&s.window.nova, &url).unwrap();
        assert!(opens.address.starts_with("data:text/html") && opens.is.about.thing == of_);
        assert!(
            of(&s.window.nova, "file:///etc/hosts").is_none() && of(&s.window.nova, "https://nova.example").is_none()
        );
        // As if there was an engine.
        let page = web(&mut s.window.nova).open.get_mut(&it).unwrap();
        assert!(!page.mine, "it has nothing of the pages of the person");
        page.id = Some(PageId(70));
        super::super::hear(&mut s.window.nova, PageId(70), Says::Loaded { ok: true });
        let says = serde_json::json!({ "high": 9, "said": 1, "words": "Take May", "wheel": 0 }).to_string();
        let says = "nova ".to_owned() + &says.bytes().map(|it| format!("%{it:02X}")).collect::<String>();
        super::super::hear(&mut s.window.nova, PageId(70), Says::Address(opens.address));
        super::super::hear(&mut s.window.nova, PageId(70), Says::Title(says));
        s.run(100.0);
        assert_eq!(s.window.nova.desk.paper(of_).text, "Take May");
        let page = &web_of(&s).open[&it];
        assert_eq!(
            (page.address.as_str(), page.title.as_str()),
            (url.as_str(), ""),
            "nothing of it is kept as of a site"
        );
        let was = page.whole.as_ref().unwrap().style.clone();
        s.window.nova.act(|d| d.set("frame", Ground::Dusk.key()));
        s.until("the new look", |s| web_of(s).open[&it].whole.as_ref().unwrap().style != was);
        std::fs::write(works(&s).join("rooms.json"), r#"{"title":"June or so"}"#).unwrap();
        s.until("the file", |s| {
            web_of(s).open[&it].whole.as_ref().unwrap().data.as_ref().is_some_and(|it| it.contains("June"))
        });
        // It is not there any more: the page forgets it, and one reads why.
        std::fs::remove_file(works(&s).join("rooms.json")).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while s.says(".file-lies") != "rooms.json is not in the folder of this session." {
            if std::time::Instant::now() > end {
                let (page, own) = (&web_of(&s).open[&it], file(&s.window.nova, of_, "rooms.json"));
                let own = own.map(|it| (it.json.clone(), it.why.clone(), it.path.clone(), it.half));
                let whole = page.whole.as_ref().unwrap();
                eprintln!(
                    "PROBE why: id {:?} says {:?} why {:?} data {:?} file {own:?} trouble {:?} there {} {}",
                    page.id,
                    s.says(".file-lies"),
                    whole.why,
                    whole.data,
                    web_of(&s).trouble,
                    works(&s).join("rooms.json").exists(),
                    s.window.nova.see::<Watch>().probe()
                );
                panic!("why");
            }
            s.frame();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.says(".file-line b"), "Rooms May", "and not where Nova keeps it");
        assert_eq!(web_of(&s).open[&it].whole.as_ref().unwrap().data.as_deref(), Some("null"));
    }

    #[test]
    fn probe_many() {
        let all: Vec<_> = (0..8)
            .map(|n| {
                std::thread::spawn(move || {
                    (0..12)
                        .filter(|_| {
                            std::panic::catch_unwind(|| {
                                if n % 2 == 0 {
                                    a_page_follows_its_session_into_its_copy_and_back();
                                } else {
                                    an_answer_stands_beside_its_session_and_is_shut_in_there_too();
                                }
                            })
                            .is_err()
                        })
                        .count()
                })
            })
            .collect();
        let red: Vec<_> = all.into_iter().map(|it| it.join().unwrap()).collect();
        panic!("PROBE red of 12: {red:?}");
    }

    #[test]
    fn a_title_is_the_name_of_a_file_on_every_system() {
        for (title, name) in
            [("Orders: May/June?", "Orders May June"), ("  ", "Page"), ("con", "Page"), ("../..", "Page")]
        {
            assert_eq!(called(title), name);
        }
        assert!(called(&"long ".repeat(40)).chars().count() <= 60);
    }
}
