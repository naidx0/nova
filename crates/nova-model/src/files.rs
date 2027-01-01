//! A file as somebody sees it: what it is, by its name, and the address under which a page thing carries it.

use crate::{
    Kind,
    plugs::{self, Plug},
};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    io,
    path::{Component, Path, PathBuf},
};

/// The files of a folder, and the order in which they are looked up by any word in their paths. It is made where they come
/// in from the link, beside whoever draws, so that a letter in the box costs no search.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Paths")]
pub struct Files {
    pub folder: String,
    /// Below it, with `/`, what was changed last first.
    pub paths: Vec<String>,
    /// All of them as `words` has it, a line each.
    #[serde(skip)]
    plain: String,
    /// Where a word begins there, how near it is to the beginning of the file's name, and of which path it is.
    #[serde(skip)]
    starts: Vec<(u32, u8, u32)>,
}

#[derive(Deserialize)]
struct Paths {
    folder: String,
    paths: Vec<String>,
}

impl From<Paths> for Files {
    fn from(Paths { folder, paths }: Paths) -> Self {
        Self::of(folder, paths)
    }
}

impl Files {
    /// How large all of it is in memory: the paths, and what makes looking for one quick.
    pub fn bytes(&self) -> usize {
        let paths = self.paths.iter().map(|it| it.capacity() + size_of::<String>());
        paths.sum::<usize>() + self.plain.capacity() + self.starts.capacity() * size_of::<(u32, u8, u32)>()
    }

    /// To send them. Whoever gets them makes the order.
    pub fn bare(folder: String, paths: Vec<String>) -> Self {
        Self { folder, paths, ..Self::default() }
    }

    pub fn of(folder: String, paths: Vec<String>) -> Self {
        let (mut plain, mut starts) = (String::new(), vec![]);
        for (n, path) in paths.iter().enumerate() {
            let name = path.len() - names(path).next().map_or(0, str::len);
            let (letters, begin) = words(path);
            let far = |at: usize| {
                if at == name {
                    0
                } else if at > name {
                    1
                } else {
                    2
                }
            };
            starts.extend(begin.into_iter().map(|(to, at)| ((plain.len() + to) as u32, far(at), n as u32)));
            plain = plain + &letters + "\n";
        }
        starts.sort_unstable_by(|a, b| plain.as_bytes()[a.0 as usize..].cmp(&plain.as_bytes()[b.0 as usize..]));
        Self { folder, paths, plain, starts }
    }

    /// Where these letters begin a word, as `starts` has it.
    fn at(&self, plain: &str) -> &[(u32, u8, u32)] {
        let rest = |it: &(u32, u8, u32)| &self.plain.as_bytes()[it.0 as usize..];
        let from = self.starts.partition_point(|it| rest(it) < plain.as_bytes());
        let many = self.starts[from..].partition_point(|it| rest(it).starts_with(plain.as_bytes()));
        &self.starts[from..from + many]
    }

    /// The best for these letters, and how near each is: by its name, then by a word in that, then by a folder.
    pub fn find(&self, plain: &str, most: usize) -> Vec<(usize, &str)> {
        let mut best: Vec<(u8, u32)> = vec![];
        if plain.is_empty() {
            best.extend((0..self.paths.len().min(most) as u32).map(|n| (0, n)));
        }
        for it in self.at(plain).iter().filter(|_| !plain.is_empty()).map(|it| (it.1, it.2)) {
            if best.len() == most && best.last().is_some_and(|last| it >= *last)
                || best.iter().any(|b| b.1 == it.1 && *b <= it)
            {
                continue;
            }
            best.retain(|b| b.1 != it.1);
            best.insert(best.partition_point(|b| *b < it), it);
            best.truncate(most);
        }
        best.into_iter().map(|(far, n)| (usize::from(far), &*self.paths[n as usize])).collect()
    }

    /// Names, and whole paths, that begin with these small letters, each once.
    pub fn beginning(&self, small: &str) -> impl Iterator<Item = &str> {
        let paths = self.at(&words(small).0).iter().map(|it| &*self.paths[it.2 as usize]).take(500);
        let both = paths.flat_map(|path| [names(path).next().unwrap_or(path), path]);
        both.filter(|it| it.to_lowercase().starts_with(small)).collect::<BTreeSet<_>>().into_iter()
    }

    /// What it is called where only one has that name, else its path.
    pub fn called<'a>(&self, path: &'a str) -> &'a str {
        let name = names(path).next().unwrap_or(path);
        let same = |it: &&(u32, u8, u32)| names(&self.paths[it.2 as usize]).next() == Some(name) && it.1 == 0;
        if self.at(&words(name).0).iter().filter(same).count() == 1 { name } else { path }
    }
}

/// The letters of a name, small and without what parts its words, and where each word begins: there, and in the name. So
/// `paytest`, `pay.t` and `Test` all find `pay.test.ts`.
pub fn words(name: &str) -> (String, Vec<(usize, usize)>) {
    let (mut plain, mut starts, mut before) = (String::new(), vec![], ' ');
    for (at, c) in name.char_indices() {
        let goes_on = before.is_alphabetic() && c.is_alphabetic() && (before.is_uppercase() || !c.is_uppercase())
            || before.is_numeric() && c.is_numeric();
        // A script without capitals has mostly no gaps between its words either.
        let bare = c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase();
        if c.is_alphanumeric() {
            if !goes_on || bare {
                starts.push((plain.len(), at));
            }
            plain.extend(c.to_lowercase());
        }
        before = c;
    }
    (plain, starts)
}

/// How near to the beginning of a name a word of it begins with these letters, which are as `words` has them.
pub fn fits(name: &str, plain: &str) -> Option<usize> {
    let (all, starts) = words(name);
    let at = starts.into_iter().map(|(at, _)| at).find(|at| all[*at..].starts_with(plain));
    at.or(plain.is_empty().then_some(0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Page,
    Markdown,
    Picture,
    Video,
    Sound,
    Pdf,
    Table,
    Solid,
    /// Only Blender itself reads it.
    Blender,
    /// The file of something that plugs in.
    Plug(&'static Plug),
    Text,
}

/// Each in one word, and how the names of its files end.
const KINDS: [(FileKind, &str, &[&str]); 10] = [
    (FileKind::Page, "Page", &["html", "htm"]),
    (FileKind::Markdown, "Document", &["md", "markdown"]),
    (
        FileKind::Picture,
        "Picture",
        &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "tif", "tiff", "exr", "hdr", "tga", "svg"],
    ),
    (FileKind::Video, "Video", &["mp4", "m4v", "mov", "webm"]),
    (FileKind::Sound, "Sound", &["mp3", "m4a", "wav", "flac", "ogg"]),
    (FileKind::Pdf, "PDF", &["pdf"]),
    (FileKind::Table, "Table", &["csv", "tsv"]),
    (FileKind::Solid, "3D", &["glb", "gltf", "obj", "stl", "ply", "fbx", "3ds", "usd", "usda", "usdc", "usdz"]),
    (FileKind::Blender, "Blender", &["blend"]),
    (FileKind::Text, "Text", &[]),
];

impl FileKind {
    pub fn of(path: &str) -> Self {
        if let Some(plug) = plugs::of(path) {
            return Self::Plug(plug);
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let end = name.rsplit_once('.').map_or(String::new(), |(_, end)| end.to_lowercase());
        KINDS.iter().find(|it| it.2.contains(&&*end)).map_or(Self::Text, |it| it.0)
    }

    /// In one word.
    pub fn word(self) -> &'static str {
        if let Self::Plug(plug) = self {
            return plug.one;
        }
        KINDS.iter().find(|it| it.0 == self).map_or("", |it| it.1)
    }
}

/// Where a file or a folder really is, without links, and always written the same way. Everything that is kept, compared,
/// shown or handed to a program is asked for here. Windows makes a path whole as `\\?\C:\shop`, which many programs do not
/// know, and which is another one than the `C:\shop` that everybody else writes.
pub fn real(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = std::fs::canonicalize(path)?;
    let short = path.to_str().and_then(spelled).map(PathBuf::from);
    Ok(short.unwrap_or(path))
}

/// So long can a path be, with the sign at its end, before Windows wants its long form.
const LONG: usize = 260;

/// Without the long form where nothing needs it. One that is long does, and so does a name that ends with a dot or a gap, or
/// that Windows gave to a device: without it that is another file, or none.
fn spelled(path: &str) -> Option<String> {
    let short = short(path)?;
    let odd = short.split(['/', '\\']).any(|it| it.ends_with(['.', ' ']) || is_device(it));
    (!odd && short.encode_utf16().count() < LONG).then_some(short)
}

/// `aux.c` and `con` are one: whatever comes behind the first dot does not count.
pub(crate) fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let number = name.strip_prefix("COM").or_else(|| name.strip_prefix("LPT"));
    ["CON", "PRN", "AUX", "NUL"].contains(&&*name)
        || number.is_some_and(|it| it.chars().count() == 1 && it.contains(|c| "123456789¹²³".contains(c)))
}

/// The same without the long form, and with a large letter for the drive. Nothing for what is written so already.
fn short(path: &str) -> Option<String> {
    let drive = |it: &str| matches!(it.as_bytes(), [name, b':', b'/' | b'\\', ..] if name.is_ascii_alphabetic());
    let large = |it: &str| it[..1].to_ascii_uppercase() + &it[1..];
    let Some(rest) = path.strip_prefix(r"\\?\").or_else(|| path.strip_prefix("//?/")) else {
        return (drive(path) && path.as_bytes()[0].is_ascii_lowercase()).then(|| large(path));
    };
    if drive(rest) {
        return Some(large(rest));
    }
    // What lies on another computer. A disk without a letter has no other way to be written.
    let far = rest.get(..4).filter(|it| it.eq_ignore_ascii_case(r"UNC\") || it.eq_ignore_ascii_case("UNC/"))?;
    Some(path[..2].to_owned() + &rest[far.len()..])
}

/// To compare two that are real: a file far down can have the long form when its folder has not.
pub fn bare(path: &Path) -> Cow<'_, Path> {
    path.to_str().and_then(short).map_or(path.into(), |it| PathBuf::from(it).into())
}

/// As the address of a file has it, so that it can be compared as text.
pub fn written(path: &str) -> String {
    file_path(&file_url(path)).unwrap_or_else(|| path.into())
}

/// The address of a file, for a page that shows it.
pub fn file_url(path: &str) -> String {
    let path = short(path).unwrap_or_else(|| path.into()).replace('\\', "/");
    let path: String =
        path.chars().map(|c| if "%?# ".contains(c) { format!("%{:02X}", c as u32) } else { c.into() }).collect();
    format!("file://{}{path}", if path.starts_with('/') { "" } else { "/" })
}

/// The ends of names of programs, and of what they read.
pub const CODE: &str = " bash c cc cpp cs css dart go h hpp java js json jsx kt less lua mjs php plist ps1 py rb rs scala scss sh sql \
    svelte swift toml ts tsx vue xml yaml yml zig zsh ";

/// A program or what one reads: no document that a person asked for.
pub fn is_code(url: &str) -> bool {
    file_path(url).is_some_and(|path| is_code_name(&path))
}

/// The same, by its name or its path.
pub fn is_code_name(path: &str) -> bool {
    let end = path.rsplit_once('.').map(|(_, end)| format!(" {} ", end.to_ascii_lowercase()));
    FileKind::of(path) == FileKind::Text && end.is_some_and(|end| CODE.contains(&end))
}

/// Something that a person reads, by the name of its file: a text, a table, a page, a picture. All else is work on code, also a
/// list in a text file that only programs read.
pub fn is_document(path: &str) -> bool {
    const TEXT: &str = " txt text rtf doc docx odt xls xlsx ods ppt pptx odp epub ";
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    match FileKind::of(path) {
        FileKind::Page | FileKind::Markdown | FileKind::Picture | FileKind::Pdf | FileKind::Table => true,
        FileKind::Text => {
            let read_by_programs = ["requirements", "constraints", "cmakelists"].iter().any(|it| name.starts_with(it));
            !read_by_programs && name.rsplit_once('.').is_some_and(|it| TEXT.contains(&format!(" {} ", it.1)))
        }
        _ => false,
    }
}

/// The file at this address.
pub fn file_path(url: &str) -> Option<String> {
    let path = plain(url.strip_prefix("file://")?.split(['?', '#']).next()?);
    let has_drive = path.starts_with('/') && path.as_bytes().get(2) == Some(&b':');
    Some(if has_drive { path[1..].into() } else { path })
}

/// The address of a site that runs on this computer, as an engine writes it: `localhost:3000`, `http://127.0.0.1:8000/shop`.
pub fn local(text: &str) -> Option<String> {
    let (scheme, rest) = text.split_once("://").unwrap_or(("", text));
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.replace("[::1]", "localhost").replace("[::]", "localhost");
    let (name, port) = host.split_once(':').unwrap_or((&host, ""));
    // What listens at every address is gone to at this one.
    let names = [("localhost", "localhost"), ("127.0.0.1", "127.0.0.1"), ("0.0.0.0", "localhost")];
    let name = names.into_iter().find(|it| it.0 == name)?.1;
    let door = if port.is_empty() { String::new() } else { format!(":{}", port.parse::<u16>().ok()?) };
    // Without a port and a scheme it is only a word.
    let scheme = if scheme.is_empty() && !door.is_empty() { "http" } else { scheme };
    let line = if path.starts_with('/') { "" } else { "/" };
    let whole = matches!(scheme, "http" | "https") && !host.ends_with(':') && !path.contains(char::is_whitespace);
    whole.then(|| format!("{scheme}://{name}{door}{line}{path}"))
}

/// An address in three: what stands before the site, the site with its port, and the rest. It is read as a browser reads it.
/// Only a scheme can stand before the first `://`, a `\` is a `/`, and what stands before an `@` is a name to sign in with.
/// What a page made itself (`blob:`) is of the site that made it.
pub fn parts(url: &str) -> (&str, &str, &str) {
    let ends = ['/', '\\', '?', '#'];
    let made = url.get(..5).filter(|it| it.eq_ignore_ascii_case("blob:")).map_or(0, str::len);
    let is_scheme = |it: &str| it.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c));
    let from = url.find("://").filter(|at| is_scheme(url.get(made..*at).unwrap_or(":"))).map_or(0, |at| at + 3);
    let to = url[from..].find(ends).map_or(url.len(), |at| from + at);
    let name = url[from..to].rfind('@').map_or(from, |at| from + at + 1);
    (&url[..from], &url[name..to], &url[to..])
}

/// The port of a site of this computer.
pub fn door(url: &str) -> Option<u16> {
    let url = local(url)?;
    let port = url.split('/').nth(2)?.split_once(':').and_then(|it| it.1.parse().ok());
    Some(port.unwrap_or(if url.starts_with("https") { 443 } else { 80 }))
}

/// Which page of its site it is, `#` and all: nothing for the first one.
pub fn page(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |it| it.1);
    rest.find(['/', '?', '#']).map_or("", |at| rest[at..].trim_matches('/'))
}

/// By its path this address is for programs, and nobody can look at it.
pub fn for_programs(url: &str) -> bool {
    let first = page(url).split(['/', '?', '#']).next().unwrap_or_default();
    ["mcp", "sse", "api", "health", "healthz"].contains(&first)
}

/// Sites with the pages of each: those of one server together, in the order in which they came. The first one leads there.
pub fn sites<'a>(urls: impl IntoIterator<Item = &'a str>) -> Vec<(u16, Vec<&'a str>)> {
    let mut all: Vec<(u16, Vec<&str>)> = vec![];
    for url in urls.into_iter().filter(|it| !for_programs(it)) {
        let Some(port) = door(url) else { continue };
        let at = all.iter().position(|it| it.0 == port).unwrap_or_else(|| {
            all.push((port, vec![]));
            all.len() - 1
        });
        let pages = &mut all[at].1;
        if !pages.iter().any(|it| page(it) == page(url)) {
            // Its first page leads there, whenever it was named.
            pages.insert(if page(url).is_empty() { 0 } else { pages.len() }, url);
        }
    }
    all
}

/// Whether both lead to the same thing: one file, or one server whatever page of it.
pub fn one_thing(a: &str, b: &str) -> bool {
    a == b || !a.starts_with("file:") && door(a).is_some_and(|port| door(b) == Some(port))
}

/// The address of a file that is there, always the same one for it, and its name.
pub fn there(path: &Path) -> Option<(String, String)> {
    let real = real(path).ok().filter(|it| it.is_file())?;
    let path = real.to_string_lossy();
    Some((file_url(&path), plugs::called(&path).into()))
}

/// The whole path to something, as somebody writes it: `~` is their own folder.
pub fn whole(path: &str) -> Option<PathBuf> {
    let own = path.strip_prefix("~/").and_then(|rest| Some(std::env::home_dir()?.join(rest)));
    Some(own.unwrap_or_else(|| path.into())).filter(|it| it.is_absolute())
}

/// Where this lies, seen from the folder of a project: every name that somebody else wrote is asked for here before anything
/// is looked at. None: on another computer, also through a link, and there nobody may even look. Windows signs the person in
/// at whatever computer a path names. One is fine when the project lies on it itself, and so are the Linux systems inside of
/// this one.
pub fn within(folder: &Path, name: &str) -> Option<PathBuf> {
    seen_from(folder, name, &|it| it.read_link().ok())
}

fn seen_from(folder: &Path, name: &str, link: &dyn Fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    let at = whole(name).unwrap_or_else(|| folder.join(name));
    let to = far(Path::new(name), &|_| None).or_else(|| far(&at, link));
    (to.is_none() || to == far(folder, link)).then_some(at)
}

/// The file of this name when what is really there lies in that folder: for what a file or an answer names, and nobody
/// pressed.
pub fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let (at, folder) = (real(within(folder, name)?).ok()?, real(folder).ok()?);
    bare(&at).starts_with(bare(&folder)).then_some(at)
}

/// So many links one way can have.
const LINKS: usize = 40;

/// The other computer to which this leads. Each link on the way is only read, and followed when it leads to this one. What
/// lies over there is not looked at: Windows follows no link from there to a third.
fn far(at: &Path, link: &dyn Fn(&Path) -> Option<PathBuf>) -> Option<String> {
    let its = |it: &Path| server(&it.to_string_lossy());
    let parts = |it: &Path| {
        let all = it.components().rev().filter(|it| *it != Component::CurDir);
        all.map(|it| it.as_os_str().to_owned()).collect::<Vec<_>>()
    };
    let (mut left, mut here, mut links) = (parts(at), PathBuf::new(), 0);
    if cfg!(windows) {
        // There `..` is taken off before anybody looks at a link.
        let mut plain = PathBuf::new();
        at.components().for_each(|it| if it == Component::ParentDir { _ = plain.pop() } else { plain.push(it) });
        left = parts(&plain);
    }
    let mut to = its(at);
    while to.is_none() {
        let part = left.pop()?;
        if part == ".." {
            here.pop();
            continue;
        }
        here.push(part);
        let Some(next) = link(&here) else { continue };
        links += 1;
        to = if links > LINKS { Some(String::new()) } else { its(&next) };
        here.pop();
        left.extend(parts(&next));
    }
    to.filter(|it| !["wsl.localhost", "wsl$"].contains(&&**it))
}

/// Something of git lies on another computer.
#[derive(Debug, PartialEq, Eq)]
pub struct Far;

/// Whether git keeps something in this folder. A link is one too, wherever it leads.
pub fn has_git(folder: &Path) -> bool {
    folder.join(".git").symlink_metadata().is_ok()
}

/// Where git keeps what it knows of the folder that has a `.git`: in there, or where that file says, as in a second checkout.
/// Nothing when it says nothing. Git goes to all of these places by itself, so nobody asks it before this is known.
pub fn git_dir(top: &Path) -> Result<Option<PathBuf>, Far> {
    git_keeps(top, None, &|it| it.read_link().ok())
}

/// The file of this name in there.
pub fn git_file(top: &Path, name: &str) -> Result<Option<PathBuf>, Far> {
    git_keeps(top, Some(name), &|it| it.read_link().ok())
}

fn git_keeps(
    top: &Path,
    name: Option<&str>,
    link: &dyn Fn(&Path) -> Option<PathBuf>,
) -> Result<Option<PathBuf>, Far> {
    // All these names have most of their way in common.
    let known = RefCell::new(HashMap::new());
    let link = |at: &Path| known.borrow_mut().entry(at.to_owned()).or_insert_with(|| link(at)).clone();
    let within = |at: &Path, name: &str| seen_from(at, name, &link).ok_or(Far);
    let says = |at: &Path, name: &str| Ok(std::fs::read_to_string(within(at, name)?).unwrap_or_default());
    let git = within(top, ".git")?;
    let dir = match std::fs::read_to_string(&git) {
        Ok(it) => match it.strip_prefix("gitdir:") {
            Some(it) => within(top, it.trim())?,
            None => return Ok(None),
        },
        Err(_) => git,
    };
    let common = within(&dir, says(&dir, "commondir")?.trim())?;
    let objects = within(&common, "objects")?;
    let others = says(&objects, "info/alternates")?;
    if others.lines().any(|it| within(&objects, it).is_err()) {
        return Err(Far);
    }
    name.map_or(Ok(dir.clone()), |it| within(&dir, it)).map(Some)
}

/// The computer that a path names, or a thing of Windows that is no file.
fn server(path: &str) -> Option<String> {
    let path = path.trim().replace('\\', "/").to_lowercase();
    let rest = path.strip_prefix("/??/").or_else(|| path.strip_prefix("//"))?;
    let rest = rest.strip_prefix("?/").or_else(|| rest.strip_prefix("./")).unwrap_or(rest);
    // A long way to write a path that lies here, or a disk without a letter.
    if path.starts_with("//?/volume{")
        || matches!(rest.as_bytes(), [name, b':', b'/', ..] if name.is_ascii_alphabetic())
    {
        return None;
    }
    // Two lines alone are the top of this one.
    let name = rest.strip_prefix("unc/").unwrap_or(rest).split('/').next()?;
    (!name.is_empty()).then(|| name.into())
}

/// Whether somebody means a file with this, there or not. Its path is nobody's business: it is never looked for on the net.
pub fn means_file(text: &str) -> bool {
    let text = text.trim();
    let drive = matches!(text.as_bytes(), [name, b':', b'/' | b'\\', ..] if name.is_ascii_alphabetic());
    let starts = |with: &str| text.get(..with.len()).is_some_and(|it| it.eq_ignore_ascii_case(with));
    drive || starts("file:") || starts("~/") || starts(r"\\") || starts("/") && names(text).nth(1).is_some()
}

/// The names in a path, the last one first, however it is written.
pub fn names(path: &str) -> impl Iterator<Item = &str> + Clone {
    path.rsplit(['/', '\\']).filter(|it| !matches!(*it, "" | "."))
}

/// Whether both lead to the same place.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (bare(Path::new(a)), bare(Path::new(b)));
    let (a, b) = (&*a.to_string_lossy(), &*b.to_string_lossy());
    let (a, b) = (names(a), names(b));
    a.clone().count() == b.clone().count() && a.zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// Without the signs that stand for letters in an address. What is none stays as it is.
pub fn plain(path: &str) -> String {
    let mut parts = path.split('%');
    let mut out = parts.next().unwrap_or("").as_bytes().to_vec();
    for part in parts {
        let sign = part.get(..2).filter(|it| it.bytes().all(|b| b.is_ascii_hexdigit()));
        let letter = sign.and_then(|it| u8::from_str_radix(it, 16).ok());
        out.push(letter.unwrap_or(b'%'));
        out.extend(&part.as_bytes()[if letter.is_some() { 2 } else { 0 }..]);
    }
    String::from_utf8(out).unwrap_or_else(|_| path.into())
}

impl Kind {
    /// A page of the web, and no file that one reads.
    pub fn is_site(&self) -> bool {
        matches!(self, Self::Page { .. }) && self.file().is_none()
    }

    /// The file that this page shows, when it shows one.
    pub fn file(&self) -> Option<String> {
        if let Self::Page { url, .. } = self { file_path(url) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_person_reads_is_a_document_and_what_a_program_reads_is_not() {
        for yes in
            ["report.md", "docs/Prices of May.DOCX", "C:\\work\\a.txt", "a.pdf", "a.csv", "page.html", "chart.png"]
        {
            assert!(is_document(yes), "{yes}");
        }
        let no =
            ["a.rs", "page.js", "style.css", "a.json", "Makefile", ".gitignore", "requirements-dev.txt", "2 files", ""];
        for no in no.into_iter().chain(["CMakeLists.txt", "a.md/pay.rs", "a.stx"]) {
            assert!(!is_document(no), "{no}");
        }
    }

    #[test]
    fn a_path_comes_back_from_its_address() {
        for path in ["/shop/50% off #2?.md", "C:/shop/pay day.html", "/a/ä.png"] {
            assert_eq!(file_path(&file_url(path)).as_deref(), Some(path));
        }
        for (path, is) in [("100%", "100%"), ("%+5%zz%e4", "%+5%zz%e4"), ("a%20b%2f", "a b/"), ("%C3%A4%", "ä%")] {
            assert_eq!(plain(path), is, "{path}");
        }
        assert_eq!(file_path("https://example.com/a.md"), None);
        assert_eq!(file_path("file:///a/b.html?x=1#there").as_deref(), Some("/a/b.html"));
    }

    #[test]
    fn a_path_of_windows_has_one_spelling() {
        for (path, is) in [
            (r"\\?\C:\shop\a.md", r"C:\shop\a.md"),
            (r"\\?\c:\shop", r"C:\shop"),
            (r"c:\shop", r"C:\shop"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\nas\work\shop", r"\\nas\work\shop"),
        ] {
            assert_eq!(spelled(path).as_deref(), Some(is), "{path}");
            assert_eq!(bare(Path::new(path)), Path::new(is), "{path}");
        }
        // Another file, or none, without its long form.
        let volume = r"\\?\Volume{0a1b2c3d-0000-0000-0000-100000000000}\shop";
        for path in
            [r"\\?\C:\shop.\a.md", r"\\?\C:\shop\a.md ", volume, r"C:\shop", r"\\nas\work", "/work/shop", "c:shop", ""]
        {
            assert_eq!(spelled(path), None, "{path}");
        }
        for name in ["aux.c", "NUL", "con.tar.gz", "Com1", "lpt9.txt", "COM¹", "prn .txt"] {
            assert_eq!(spelled(&format!(r"\\?\C:\shop\{name}")), None, "{name} is a device");
        }
        for name in ["auxiliary.c", "com10", "com", "console.log", "null", "a.con"] {
            assert_eq!(spelled(&format!(r"\\?\C:\shop\{name}")), Some(format!(r"C:\shop\{name}")));
        }
        // The last one that fits has 259 letters, whatever number of bytes that is.
        let long = |letters: usize| format!(r"C:\{}", "\u{17c}".repeat(letters - 3));
        assert_eq!(spelled(&format!(r"\\?\{}", long(259))), Some(long(259)));
        assert_eq!(spelled(&format!(r"\\?\{}", long(260))), None);
        assert_eq!(bare(Path::new(&format!(r"\\?\{}", long(260)))), Path::new(&long(260)));
    }

    #[test]
    fn one_place_has_one_address_and_is_the_same_project() {
        for path in [r"\\?\C:\shop\a.md", r"C:\shop\a.md", "c:/shop/a.md"] {
            assert_eq!(file_url(path), "file:///C:/shop/a.md");
            assert_eq!(written(path), "C:/shop/a.md");
            assert!(same(path, "C:/shop/a.md"), "{path}");
        }
        for path in [r"\\?\UNC\nas\work\a.md", r"\\nas\work\a.md"] {
            assert_eq!(written(path), "//nas/work/a.md");
            assert!(same(path, "//nas/work/a.md"), "{path}");
        }
        assert_eq!(written("/work/50% off.md"), "/work/50% off.md");
    }

    /// What a link leads to, and on Windows without its long form.
    #[test]
    fn a_real_place_is_as_everybody_writes_it() {
        let here = real(".").unwrap();
        assert!(here.is_absolute() && !here.to_string_lossy().starts_with(r"\\?\"), "{here:?}");
        assert_eq!(real(&here).unwrap(), here);
        if !cfg!(windows) {
            assert_eq!(here, std::fs::canonicalize(".").unwrap());
        }
        assert!(real(here.join("gone")).is_err());
    }

    #[test]
    fn what_a_page_made_itself_names_the_site_that_made_it() {
        assert_eq!(parts("blob:https://evil.example/0b1c"), ("blob:https://", "evil.example", "/0b1c"));
        assert_eq!(parts("BLOB:http://bank.example@evil.example:8080/x").1, "evil.example:8080");
        for none in ["blob:null/0b1c", "blob:", "blob:://x"] {
            assert_eq!(parts(none).0, if none.ends_with("//x") { "blob:://" } else { "" }, "{none}");
        }
    }

    #[test]
    fn a_path_to_another_computer_leads_nowhere() {
        let shop = Path::new("/work/shop");
        for far in [
            r"\\far.example\share\a.md",
            "//far.example/share/a.md",
            r"\/far.example/a.md",
            r"\\?\UNC\far.example\share\a.md",
            r"\\.\pipe\door",
            r"\??\UNC\far.example\share",
            " //far.example/a.md",
            "//wsl.localhost.far.example/a.md",
        ] {
            assert_eq!(within(shop, far), None, "{far}");
        }
        assert_eq!(within(shop, "src/a.md").as_deref(), Some(&*shop.join("src/a.md")));
        assert!(within(shop, "/").is_some() && within(shop, "//").is_some());
        for here in [r"\\?\C:\shop\a.md", r"\\wsl.localhost\Ubuntu\home\a.md", r"\\wsl$\Ubuntu\a.md"] {
            assert!(within(shop, here).is_some(), "{here}");
        }
        // The project itself lies there.
        let far = Path::new("//nas/work/shop");
        assert!(within(far, "a.md").is_some() && within(far, r"\\NAS\work\b.md").is_some());
        assert!(within(far, "//other/work/b.md").is_none());
    }

    /// No link is asked for that lies over there: this is all that is looked at.
    #[test]
    fn a_link_to_another_computer_is_read_and_never_followed() {
        let looked = std::cell::RefCell::new(vec![]);
        let link = |it: &Path| {
            let it = it.to_string_lossy().replace('\\', "/");
            looked.borrow_mut().push(it.clone());
            let to = match &*it {
                "/work/shop/out" => r"\\?\UNC\far.invalid\share",
                "/work/shop/two" => "./way/out",
                "/work/shop/way" | "/deep" => "/work/shop",
                "/work/shop/ring" => "ring",
                "/home/shop" => "//nas.invalid/shop",
                _ => return None,
            };
            Some(PathBuf::from(to))
        };
        let leads = |folder: &str, name: &str| seen_from(Path::new(folder), name, &link).is_some();
        for (name, may) in [
            ("a.md", true),
            ("way/a.md", true),
            ("out/a.md", false),
            ("two/a.md", false),
            ("/deep/out/a.md", false),
            ("ring/a.md", false),
        ] {
            assert_eq!(leads("/work/shop", name), may, "{name}");
        }
        // The project itself lies there, through a link of the person.
        assert!(leads("/home/shop", "a.md") && !leads("/home/shop", "/work/shop/out/a.md"));
        assert!(!leads("/work/shop", "/home/shop/a.md"));
        let looked = looked.take();
        assert!(looked.contains(&"/work/shop/out".into()) && !looked.iter().any(|it| it.contains("invalid")));
        assert!(!looked.iter().any(|it| it.ends_with("out/a.md") || it.ends_with("home/shop/a.md")), "{looked:?}");
    }

    #[test]
    fn only_what_really_lies_in_the_folder_is_inside() {
        let room = tempfile::tempdir().unwrap();
        let (shop, other) = (room.path().join("shop"), room.path().join("other"));
        std::fs::create_dir_all(shop.join("maps")).unwrap();
        std::fs::create_dir(&other).unwrap();
        for file in [shop.join("maps/a.png"), other.join("b.png")] {
            std::fs::write(file, "").unwrap();
        }
        assert!(inside(&shop, "maps/a.png").is_some() && inside(&shop, "maps/../maps/a.png").is_some());
        assert!(inside(&shop, &shop.join("maps/a.png").to_string_lossy()).is_some());
        assert!(inside(&shop, "../other/b.png").is_none() && inside(&shop, "gone.png").is_none());
        assert!(inside(&shop, &other.join("b.png").to_string_lossy()).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&other, shop.join("out")).unwrap();
            assert!(within(&shop, "out/b.png").is_some() && inside(&shop, "out/b.png").is_none());
        }
    }

    /// Each folder on the way is read for a link, and Windows opens it for that. It was the same way five times.
    #[test]
    fn on_the_way_to_what_git_keeps_each_folder_is_asked_for_once() {
        let room = tempfile::tempdir().unwrap();
        let top = real(room.path()).unwrap().join("shop");
        std::fs::create_dir_all(top.join(".git/objects/info")).unwrap();
        std::fs::write(top.join(".git/objects/info/alternates"), "../../../other\n").unwrap();
        let asked = std::cell::RefCell::new(vec![]);
        let link = |it: &Path| {
            asked.borrow_mut().push(it.to_owned());
            it.read_link().ok()
        };
        assert_eq!(git_keeps(&top, Some("HEAD"), &link), Ok(Some(top.join(".git/HEAD"))));
        let asked = asked.into_inner();
        let once: BTreeSet<_> = asked.iter().collect();
        assert!(once.len() > top.components().count());
        assert_eq!(asked.len(), once.len(), "{asked:#?}");
    }

    /// Each leads to a folder that is there, so only the way it is written can be the reason.
    #[test]
    fn git_on_another_computer_is_far_and_a_second_checkout_is_not() {
        let room = tempfile::tempdir().unwrap();
        let (main, second) = (room.path().join("shop/.git"), room.path().join("second"));
        let own = main.join("worktrees/second");
        for it in [&own, &main.join("objects/info"), &second] {
            std::fs::create_dir_all(it).unwrap();
        }
        let write = |at: PathBuf, words: &str| std::fs::write(at, words).unwrap();
        let far =
            |it: &Path| if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", it.display()) };
        let points = |to: &str| write(second.join(".git"), &format!("gitdir: {to}\n"));
        write(own.join("commondir"), "../..\n");
        points(&own.to_string_lossy());
        assert_eq!(git_dir(&second), Ok(Some(own.clone())));
        assert_eq!(git_dir(&room.path().join("shop")), Ok(Some(main.clone())));
        points("../shop/.git/worktrees/second");
        assert!(git_dir(&second).is_ok_and(|it| it.is_some()));
        points(&far(&own));
        assert_eq!(git_dir(&second), Err(Far));
        points(&own.to_string_lossy());
        write(own.join("commondir"), &far(&main));
        assert_eq!(git_dir(&second), Err(Far));
        write(own.join("commondir"), "../..");
        write(main.join("objects/info/alternates"), &format!("/work/objects\n{}\n", far(&main)));
        assert_eq!((git_dir(&second), git_dir(&room.path().join("shop"))), (Err(Far), Err(Far)));
        write(second.join(".git"), "nothing");
        assert_eq!(git_dir(&second), Ok(None));
    }

    #[test]
    fn only_a_whole_path_to_a_file_that_is_there_is_one() {
        let me = std::env::current_exe().unwrap();
        let (url, name) = there(&me).unwrap();
        assert_eq!(file_path(&url).and_then(|it| real(it).ok()), real(&me).ok());
        assert_eq!(Some(&*name), me.file_name().and_then(|it| it.to_str()));
        assert!(there(me.parent().unwrap()).is_none() && there(&me.join("gone")).is_none());
        assert!(
            whole("src/a.md").is_none() && whole("~/a.md").is_some_and(|it| it.ends_with("a.md") && it.is_absolute())
        );
    }

    fn found<'a>(files: &'a Files, typed: &str) -> Vec<&'a str> {
        files.find(&words(typed).0, 8).into_iter().map(|it| it.1).collect()
    }

    #[test]
    fn a_file_is_found_by_the_beginning_of_any_word_in_its_path() {
        let all = [
            "docs/pay.md",
            "src/pay.test.ts",
            "src/cart/payTest.ts",
            "src/Übersicht.md",
            "店舗/日曜日の営業.md",
            "repay.rs",
            "v2/12.png",
        ];
        let files = Files::of("/shop".into(), all.map(String::from).into());
        assert_eq!(
            found(&files, "pay"),
            ["docs/pay.md", "src/pay.test.ts", "src/cart/payTest.ts"],
            "what changed last first, and not in a word"
        );
        assert_eq!(found(&files, "paytest"), ["src/pay.test.ts", "src/cart/payTest.ts"]);
        assert_eq!(found(&files, "Pay.T"), ["src/pay.test.ts", "src/cart/payTest.ts"]);
        assert_eq!(found(&files, "test"), ["src/pay.test.ts", "src/cart/payTest.ts"], "a word in the name");
        assert_eq!(found(&files, "cart/pay"), ["src/cart/payTest.ts"], "over a folder");
        assert_eq!(found(&files, "src"), all[1..4], "a folder last");
        assert_eq!(found(&files, "über"), ["src/Übersicht.md"]);
        assert_eq!(found(&files, "営業"), ["店舗/日曜日の営業.md"], "without gaps between words");
        assert_eq!(found(&files, "12"), ["v2/12.png"]);
        assert_eq!(found(&files, "zzz"), [""; 0]);
        assert_eq!(found(&files, ""), all, "and before a letter, what changed last");
        assert_eq!([files.called("docs/pay.md"), files.called("repay.rs")], ["pay.md", "repay.rs"]);
        let twice = Files::of("/shop".into(), vec!["a/mod.rs".into(), "b/mod.rs".into()]);
        assert_eq!(twice.called("b/mod.rs"), "b/mod.rs", "a name that two have says which");
    }

    #[test]
    fn files_travel_as_they_are_and_bring_their_order() {
        let sent = Files::bare("/shop".into(), vec!["src/pay.rs".into()]);
        let json = serde_json::to_string(&sent).unwrap();
        assert_eq!(json, r#"{"folder":"/shop","paths":["src/pay.rs"]}"#);
        let come: Files = serde_json::from_str(&json).unwrap();
        assert_eq!(found(&come, "pay"), ["src/pay.rs"]);
    }

    #[test]
    fn a_letter_costs_no_search_among_twenty_thousand() {
        let paths = (0..20_000).map(|n| format!("src/part{}/some_long_name_{n}.test.ts", n % 300)).collect();
        let files = Files::of("/shop".into(), paths);
        let begun = std::time::Instant::now();
        // The worst there is: a letter that every one of them has.
        for typed in ["s", "some", "somelongname", "somelongname1999", "part12", "ts", ""] {
            assert!(!found(&files, typed).is_empty(), "{typed}");
        }
        let took = begun.elapsed() / 7;
        assert!(took.as_millis() < if cfg!(debug_assertions) { 60 } else { 2 }, "{took:?} a letter");
    }

    #[test]
    fn a_site_of_this_computer_has_one_address_however_it_is_written() {
        for text in [
            "localhost:3000",
            "http://localhost:3000",
            "http://localhost:3000/",
            "0.0.0.0:3000/",
            "http://[::]:3000",
            "[::1]:3000/",
        ] {
            assert_eq!(local(text).as_deref(), Some("http://localhost:3000/"), "{text}");
        }
        assert_eq!(local("https://127.0.0.1/a?b=c").as_deref(), Some("https://127.0.0.1/a?b=c"));
        for text in [
            "localhost",
            "localhost:",
            "http://localhost:",
            "localhost:shop",
            "localhost.example:80",
            "http://example.com:3000",
            "ftp://localhost:21",
            "localhost:80 or so",
        ] {
            assert_eq!(local(text), None, "{text}");
        }
    }

    #[test]
    fn a_name_says_what_a_file_is() {
        let all = [
            ("a/Report.MD", FileKind::Markdown),
            ("C:\\x\\hall.blend", FileKind::Blender),
            ("Makefile", FileKind::Text),
            (".gltf/readme", FileKind::Text),
        ];
        for (path, kind) in all {
            assert_eq!(FileKind::of(path), kind, "{path}");
        }
    }

    #[test]
    fn one_server_is_one_site_by_whatever_name() {
        let named = [
            "127.0.0.1:4012/#project/1/training",
            "http://127.0.0.1:4012/#home/2",
            "http://localhost:4012",
            "http://[::1]:4012/",
            "http://0.0.0.0:4012/mcp",
            "http://localhost:4012/health",
            "http://localhost:3000/shop",
            "https://example.com/a",
        ];
        let all = sites(named);
        assert_eq!(all, [(4012, vec![named[2], named[0], named[1]]), (3000, vec![named[6]])]);
        assert!(one_thing(named[1], named[2]) && !one_thing(named[1], named[6]));
        assert!(one_thing("file:///a.md", "file:///a.md") && !one_thing("file:///a.md", "file:///b.md"));
        assert_eq!(
            (door("https://localhost/a"), door("http://localhost"), door("notes.md")),
            (Some(443), Some(80), None)
        );
    }
}
