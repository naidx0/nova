//! What the engine asks Nova for when a page lies on another computer, and how it is told what came. The same on every
//! system: the engine sees the answers of a small site.

use uuid::Uuid;

/// A piece of a file beside such a page, or of the page itself. `Pages::brings` answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wants {
    /// The page's own number for it.
    pub no: u64,
    /// The folder, as `nova_model::far_page` has it.
    pub place: Uuid,
    pub name: String,
    /// From this byte on, and up to this one, that one too. None: all of the file. A film asks for the part that it plays.
    pub part: Option<(u64, Option<u64>)>,
}

/// So much of a file, and how large all of it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub size: u64,
    pub at: u64,
    pub bytes: Vec<u8>,
}

/// Why nothing comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacks {
    Gone,
    /// It is not the page's to have.
    Shut,
    TooLarge,
    /// Its computer is no longer one of this person's, or went away for good.
    Away,
}

/// Where an agent may go at all: to sites, and to what lies here or on another computer of the person.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub fn is_for_agents(address: &str) -> bool {
    let web = ["http:", "https:", "about:", "blob:", "data:", "file:"];
    web.iter().any(|it| address.starts_with(it)) || nova_model::far_page::is(address)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Says {
    pub code: u16,
    pub word: &'static str,
    pub head: Vec<(&'static str, String)>,
    pub bytes: Vec<u8>,
}

/// `bytes=0-499` or `bytes=500-`. All else is answered with the whole file, as every site may.
pub fn part(range: &str) -> Option<(u64, Option<u64>)> {
    let (from, to) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let to = to.trim();
    let to = if to.is_empty() { None } else { Some(to.parse().ok()?) };
    from.trim().parse().ok().filter(|from| to.is_none_or(|to| *from <= to)).map(|from| (from, to))
}

pub fn says(wants: &Wants, got: Result<Part, Lacks>) -> Says {
    let no = |code, word| Says { code, word, head: vec![("Cache-Control", "no-store".into())], bytes: vec![] };
    let it = match got {
        Ok(it) => it,
        Err(Lacks::Gone) => return no(404, "Not Found"),
        Err(Lacks::Shut) => return no(403, "Not beside it"),
        Err(Lacks::TooLarge) => return no(413, "Too Large"),
        Err(Lacks::Away) => return no(504, "Its computer is offline"),
    };
    let mut head = vec![
        ("Cache-Control", "no-store".into()),
        ("Accept-Ranges", "bytes".into()),
        ("Content-Length", it.bytes.len().to_string()),
    ];
    let end = end(&wants.name);
    head.extend(kind(&end).map(|it| ("Content-Type", it.into())));
    // An engine wants a word for letters from another host, and these are all it reads of them.
    if FONTS.contains(&&*end) {
        head.push(("Access-Control-Allow-Origin", "*".into()));
    }
    if wants.part.is_none() {
        return Says { code: 200, word: "OK", head, bytes: it.bytes };
    }
    if it.bytes.is_empty() {
        head.push(("Content-Range", format!("bytes */{}", it.size)));
        return Says { code: 416, word: "Behind its end", head, bytes: vec![] };
    }
    head.push(("Content-Range", format!("bytes {}-{}/{}", it.at, it.at + it.bytes.len() as u64 - 1, it.size)));
    Says { code: 206, word: "Partial Content", head, bytes: it.bytes }
}

/// What stands behind the last dot. A file that is called `woff2` has nothing there.
fn end(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').map(|it| it.1.to_ascii_lowercase()).unwrap_or_default()
}

/// Whether nothing in it can run when it stands there by itself. The engine then asks for its parts from where it lies.
#[cfg(target_os = "macos")]
pub fn is_still(name: &str) -> bool {
    let kind = kind(&end(name)).unwrap_or_default();
    ["video/", "audio/", "image/", "application/pdf"].iter().any(|it| kind.starts_with(it)) && kind != "image/svg+xml"
}

const FONTS: [&str; 4] = ["woff2", "woff", "ttf", "otf"];

/// Without one the engine looks at the file itself.
fn kind(end: &str) -> Option<&'static str> {
    Some(match end {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" | "map" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "vtt" => "text/vtt",
        "pdf" => "application/pdf",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" | "md" | "csv" | "tsv" | "log" | "xml" | "yml" | "yaml" | "toml" => "text/plain;charset=utf-8",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of another computer has a scheme of its own on a Mac, and an agent there opens its own pages.
    #[test]
    fn an_agent_goes_to_sites_and_to_pages_of_other_computers_and_to_none_of_the_engine() {
        let far = nova_model::far_page::address(Uuid::from_u128(5), "in/index.html");
        for it in [&*far, "https://shop.example/", "about:blank", "blob:https://shop.example/4"] {
            assert!(is_for_agents(it), "{it}");
        }
        for it in [
            "edge://settings",
            "chrome://version",
            "chrome-extension://abc/a.html",
            "webkit-extension://abc/a.html",
            "nova-far://abc/a.html",
            "nova-far:",
        ] {
            assert!(!is_for_agents(it), "{it}");
        }
    }

    fn wants(name: &str, part: Option<(u64, Option<u64>)>) -> Wants {
        Wants { no: 1, place: Uuid::nil(), name: name.into(), part }
    }

    fn has<'a>(it: &'a Says, name: &str) -> Option<&'a str> {
        it.head.iter().find(|it| it.0 == name).map(|it| it.1.as_str())
    }

    #[test]
    fn a_film_far_away_is_told_by_its_parts() {
        assert_eq!(part("bytes=0-1"), Some((0, Some(1))));
        assert_eq!(part("bytes=500-"), Some((500, None)));
        for other in ["", "bytes=-5", "bytes=5-1", "lines=0-1", "bytes=a-b", "bytes=0-1,4-5"] {
            assert_eq!(part(other), None, "{other}");
        }
        let film = wants("films/one.MP4", Some((4, None)));
        let it = says(&film, Ok(Part { size: 10, at: 4, bytes: vec![1, 2, 3] }));
        assert_eq!((it.code, has(&it, "Content-Range")), (206, Some("bytes 4-6/10")));
        assert_eq!((has(&it, "Content-Type"), has(&it, "Content-Length")), (Some("video/mp4"), Some("3")));
        let it = says(&film, Ok(Part { size: 3, at: 4, bytes: vec![] }));
        assert_eq!((it.code, has(&it, "Content-Range")), (416, Some("bytes */3")));
        let it = says(&wants("a.css", None), Ok(Part { size: 0, at: 0, bytes: vec![] }));
        assert_eq!((it.code, has(&it, "Content-Type")), (200, Some("text/css")));
    }

    #[test]
    fn only_letters_may_be_read_by_a_page_from_another_host() {
        let all = |name| says(&wants(name, None), Ok(Part { size: 1, at: 0, bytes: vec![1] }));
        assert_eq!(has(&all("a.woff2"), "Access-Control-Allow-Origin"), Some("*"));
        for name in ["a.png", "a.json", "index.html", "woff2", "a.woff2.txt", "notes"] {
            assert_eq!(has(&all(name), "Access-Control-Allow-Origin"), None, "{name}");
        }
    }

    #[test]
    fn what_did_not_come_says_why_and_nothing_else() {
        for (why, code) in [(Lacks::Gone, 404), (Lacks::Shut, 403), (Lacks::TooLarge, 413), (Lacks::Away, 504)] {
            let it = says(&wants("a.png", None), Err(why));
            assert!(it.code == code && it.bytes.is_empty());
        }
    }
}
