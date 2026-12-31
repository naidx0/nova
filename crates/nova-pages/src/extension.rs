//! Extensions of Chrome as files: what one may do, in plain words, and a copy that the engine of a Mac can run. Nothing of
//! them runs here. Which were seen to work, and why each needs our own file first: `docs/proof/extensions.md`.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::fs;
use std::path::{Component, Path};
use std::process::Command;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// One, as its manifest says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Extension {
    /// Its folder, and its address in the engine.
    pub key: String,
    pub name: String,
    /// What it may do.
    pub may: String,
    /// What of it will not work here. Empty when nothing is known.
    pub not: String,
    pub on: bool,
    /// The owners of sites (`site_of`) where the person has it off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
}

/// Whether what is off on `off` is off on this site too: on itself, and on each that a stranger has at a host for which it was
/// switched off when Nova still took that for one site.
pub fn covers(off: &str, site: &str) -> bool {
    site.strip_suffix(off).is_some_and(|it| it.is_empty() || it.ends_with('.'))
}

/// Whether one can be off on some sites and on elsewhere. The engine of Windows has no such switch.
pub const BY_SITE: bool = cfg!(target_os = "macos");

/// One that was seen to work, where its maker puts it. This very file and no other.
pub struct Offer {
    pub name: &'static str,
    what: &'static str,
    /// Of memory in MB: on a Mac, on Windows.
    takes: [u16; 2],
    pub may: &'static str,
    /// What it asks for that not every engine has.
    asks: &'static [&'static str],
    pub from: &'static str,
    pub sum: &'static str,
}

pub const OFFERS: [Offer; 4] = [
    Offer {
        name: "uBlock Origin Lite",
        what: "Keeps ads and trackers out.",
        takes: [30, 80],
        may: "It reads and changes every page you open.",
        asks: &["userScripts"],
        from: "https://github.com/uBlockOrigin/uBOL-home/releases/download/2026.1223.54/uBOLite_2026.1223.54.chromium.zip",
        sum: "23786d6edc047dbb0705bfa23b1abaea564e0569baa8868599f858c35450ebb5",
    },
    Offer {
        name: "Dark Reader",
        what: "Makes bright pages dark.",
        takes: [35, 50],
        may: "It reads and changes every page you open.",
        asks: &["fontSettings"],
        from: "https://github.com/darkreader/darkreader/releases/download/v4.9.138/darkreader-chrome-mv3.zip",
        sum: "78670b6509aa75776e21d85d9587cb8e9c77450df98dc17d46f05e4c2ed1ab19",
    },
    Offer {
        name: "Vimium",
        what: "Goes through pages with the keyboard alone.",
        takes: [20, 30],
        may: "It reads and changes every page you open.",
        asks: &["bookmarks", "history", "sessions", "notifications"],
        from: "https://github.com/philc/vimium/archive/refs/tags/v2.4.2.zip",
        sum: "43e4eeb3b9e5ed38ae549e219fcbd883d2f6702e0d86a5923abe56283d114aad",
    },
    Offer {
        name: "Bitwarden Password Manager",
        what: "Fills in your passwords.",
        takes: [120, 100],
        may: "It reads and changes every page you open, and sees what you copied.",
        asks: &["notifications", "nativeMessaging", "sidePanel", "idle"],
        from: "https://github.com/bitwarden/clients/releases/download/browser-v2026.11.2/oss-dist-chrome-2026.11.2.zip",
        sum: "cc2b928a0eb132266b60f495a672e3f3e46b5900b0033ce13546beb49004c28d",
    },
];

/// What the engine does not have, by the word in the manifest.
const MISSING: [(&str, &str); 16] = [
    ("webRequestBlocking", "keeping things out of pages"),
    ("devtools_page", "its panel for developers"),
    ("bookmarks", "your bookmarks"),
    ("history", "your history"),
    ("sessions", "opening closed pages again"),
    ("notifications", "its notices"),
    ("nativeMessaging", "its program on this computer"),
    ("sidePanel", "its side panel"),
    ("userScripts", "scripts of your own"),
    ("fontSettings", "its list of fonts"),
    ("idle", "locking when you are away"),
    ("identity", "signing in through Google"),
    ("chrome_url_overrides", "its own new tab"),
    ("tabCapture", "recording a page"),
    ("desktopCapture", "recording the screen"),
    ("proxy", "another way to the web"),
];
/// The other managers that ask for their program have the passwords from their makers as well.
const NOTHING_ALONE: &str = "It needs its program on this computer and cannot reach it here. Save your passwords there as a CSV file, then choose Bring over from a browser and Saved passwords.";
/// Those of them that the engine of Windows has.
const WINDOWS: [&str; 4] = ["history", "fontSettings", "idle", "proxy"];
const SEES: [(&str, &str); 2] = [("cookies", "your sign-ins"), ("clipboardRead", "what you copied")];

/// Our own file, which stands first everywhere.
#[cfg(not(windows))]
const FIRST: &str = include_str!("extension.js");
#[cfg(windows)]
const FIRST: &str = include_str!("extension-win.js");
const FILE: &str = "nova-first.js";

/// The name that the engine has for the one with this key.
#[cfg(windows)]
pub(crate) fn id_of(key: &str) -> String {
    let sum = Sha256::digest(key.as_bytes());
    sum[..16].iter().flat_map(|byte| [byte >> 4, byte & 15]).map(|half| char::from(b'a' + half)).collect()
}

/// How the addresses of its own pages begin.
pub fn door(key: &str) -> String {
    #[cfg(windows)]
    return format!("chrome-extension://{}/", id_of(key));
    #[cfg(not(windows))]
    format!("webkit-extension://{key}/")
}

fn why(why: impl Display) -> String {
    why.to_string()
}

impl Offer {
    pub fn what(&self) -> String {
        format!("{} About {} MB of memory.", self.what, self.takes[usize::from(cfg!(windows))])
    }

    /// What of it will not work here.
    pub fn not(&self) -> String {
        not(|it| self.asks.contains(&it))
    }

    /// Whether these bytes are the file that was tried.
    pub fn is(&self, bytes: &[u8]) -> bool {
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>() == self.sum
    }
}

/// Puts a copy of a folder, a .zip or a .crx at `to` that the engine can run. Whatever was there goes.
pub fn unpack(from: &Path, to: &Path) -> Result<Extension, String> {
    let loose = to.with_extension("loose");
    let clean = || [&loose, to].into_iter().filter(|it| it.exists()).try_for_each(fs::remove_dir_all).map_err(why);
    let ready = || {
        clean()?;
        fs::create_dir_all(&loose).map_err(why)?;
        if from.is_file() {
            // It reads a .crx too, which is a .zip behind a signature, and takes nothing out of the folder that it is told.
            let done = nova_first::output(tar().arg("-xf").arg(from).arg("-C").arg(&loose)).map_err(why)?;
            done.status.success().then_some(()).ok_or("It could not be unpacked.")?;
        }
        let folder = if from.is_file() { &loose } else { from };
        // It may lie in a folder of its own in there.
        let inside = fs::read_dir(folder).map_err(why)?.flatten().map(|it| it.path());
        let folder = [folder.to_owned()].into_iter().chain(inside).find(|it| it.join("manifest.json").is_file());
        copy(&folder.ok_or("There is no extension in it: it has no manifest.json.")?, to)
    };
    let done = ready();
    if done.is_err() {
        _ = clean();
    }
    _ = fs::remove_dir_all(&loose);
    done
}

/// The system's own, whatever else has that name here: not every one reads a .zip.
fn tar() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut tar =
            Command::new(Path::new(&std::env::var_os("SystemRoot").unwrap_or_default()).join("System32/tar.exe"));
        // Without a window of its own.
        tar.creation_flags(0x0800_0000);
        tar
    }
    #[cfg(not(windows))]
    Command::new(if cfg!(target_os = "macos") { "/usr/bin/tar" } else { "tar" })
}

fn copy(from: &Path, to: &Path) -> Result<Extension, String> {
    let text = fs::read_to_string(from.join("manifest.json")).map_err(why)?;
    let mut manifest: Value = serde_json::from_str(&plain(&text)).map_err(|_| "Its manifest.json cannot be read.")?;
    let it = Extension::of(&manifest, from).ok_or("Its manifest.json has no name.")?;
    let back = &manifest["background"];
    let worker = back["service_worker"].as_str().map(|at| at.trim_start_matches(['.', '/']).to_owned());
    let first = if back["type"] == "module" { format!("import '/{FILE}';\n") } else { FIRST.into() };
    files(from, to, "", &worker.map(|at| (at, first)))?;
    let all = |list: &mut Value| list.as_array_mut().into_iter().for_each(|it| it.insert(0, FILE.into()));
    manifest.pointer_mut("/background/scripts").into_iter().for_each(all);
    let pages = manifest.get_mut("content_scripts").and_then(Value::as_array_mut).into_iter().flatten();
    pages.filter(|it| it["world"] != "MAIN").filter_map(|it| it.get_mut("js")).for_each(all);
    // Of this the engine of Windows makes its name, else of the folder.
    manifest["key"] = STANDARD.encode(&it.key).into();
    fs::write(to.join(FILE), FIRST).map_err(why)?;
    fs::write(to.join("manifest.json"), manifest.to_string()).map_err(why)?;
    Ok(it)
}

/// `worker`: which file runs behind the pages, and what is to stand first in it.
fn files(from: &Path, to: &Path, at: &str, worker: &Option<(String, String)>) -> Result<(), String> {
    fs::create_dir_all(to).map_err(why)?;
    for it in fs::read_dir(from).map_err(why)?.flatten() {
        let (kind, name) = (it.file_type().map_err(why)?, it.file_name().to_string_lossy().into_owned());
        let (from, to, at) = (it.path(), to.join(&name), format!("{at}{name}"));
        // What lies about in the folder of somebody who writes one.
        if [".git", "node_modules"].contains(&&*name) {
            continue;
        }
        if kind.is_dir() {
            files(&from, &to, &format!("{at}/"), worker)?;
            continue;
        }
        // Through a link it could read any file of the person.
        if !kind.is_file() {
            return Err("It points to files outside of itself, so it was not added.".into());
        }
        let first = worker.as_ref().filter(|it| it.0 == at).map(|it| &it.1);
        let page = name.ends_with(".html").then(|| fs::read_to_string(&from).ok()).flatten();
        let text = match (first, page) {
            (Some(first), _) => Some(first.clone() + &fs::read_to_string(&from).map_err(why)?),
            (_, Some(mut page)) => {
                // Behind its kind, for without that it would be laid out as pages were long ago.
                let kind = page.get(..9).is_some_and(|it| it.eq_ignore_ascii_case("<!doctype"));
                let at = page.find('>').filter(|_| kind).map_or(0, |at| at + 1);
                page.insert_str(at, &format!("<script src=\"/{FILE}\"></script>"));
                Some(page)
            }
            _ => None,
        };
        text.map_or_else(|| fs::copy(&from, &to).map(|_| ()), |text| fs::write(&to, text)).map_err(why)?;
    }
    Ok(())
}

/// Chrome takes remarks in it.
fn plain(text: &str) -> String {
    let end = |line: &str| {
        let (mut words, mut last) = (false, ' ');
        for (at, c) in line.char_indices() {
            match (last, c) {
                // This one stands for itself, and so does what follows it.
                ('\\', _) => last = ' ',
                ('/', '/') if !words => return at - 1,
                (_, '"') => (words, last) = (!words, c),
                _ => last = c,
            }
        }
        line.len()
    };
    text.lines().map(|line| &line[..end(line)]).collect()
}

impl Extension {
    fn of(manifest: &Value, folder: &Path) -> Option<Self> {
        let name = manifest["name"].as_str()?;
        let named = |of: &str| {
            let file = folder.join("_locales").join(manifest["default_locale"].as_str()?).join("messages.json");
            let all: Value = serde_json::from_str(&plain(&fs::read_to_string(file).ok()?)).ok()?;
            let one = all.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(of))?.1;
            Some(one["message"].as_str()?.to_owned())
        };
        let own = name.strip_prefix("__MSG_").and_then(|it| named(it.strip_suffix("__")?));
        let name: String = own.unwrap_or_else(|| name.into()).chars().filter(|c| !c.is_control()).take(60).collect();
        // Nothing of its name, or a site could look whether it is there.
        let key = uuid::Uuid::now_v7().to_string();
        let list = |of: &Value| {
            of.as_array().into_iter().flatten().filter_map(|it| it.as_str().map(str::to_owned)).collect::<Vec<_>>()
        };
        let mut asks: BTreeSet<_> =
            [&manifest["permissions"], &manifest["host_permissions"]].into_iter().flat_map(list).collect();
        asks.extend(manifest["content_scripts"].as_array().into_iter().flatten().flat_map(|it| list(&it["matches"])));
        let may = may(&asks);
        asks.extend(list(&manifest["optional_permissions"]));
        let not = if name.starts_with("KeePassXC") {
            NOTHING_ALONE.into()
        } else {
            not(|it| asks.contains(it) || !manifest[it].is_null())
        };
        Some(Self { key, name, may, not, on: true, off: vec![] })
    }
}

/// The sign of the one in this folder, as a file of its own.
pub fn sign_in(folder: &Path) -> Option<Vec<u8>> {
    let manifest = serde_json::from_str(&fs::read_to_string(folder.join("manifest.json")).ok()?).ok()?;
    let file = folder.join(sign(&manifest, folder)?);
    let small = fs::metadata(&file).is_ok_and(|it| it.len() < 1 << 20);
    small.then(|| fs::read(file).ok()).flatten()
}

/// The smallest of its pictures that is sharp at 16 points, or the largest there is. Only a file of its own.
fn sign(manifest: &Value, folder: &Path) -> Option<String> {
    let action = ["action", "browser_action"].map(|it| &manifest[it]["default_icon"]);
    let sets = action.into_iter().chain([&manifest["icons"]]);
    let one = |set: &Value| {
        if let Some(name) = set.as_str() {
            return Some(name.to_owned());
        }
        let all = set.as_object()?.iter();
        let mut all: Vec<_> =
            all.filter_map(|(size, name)| Some((size.parse::<u32>().ok()?, name.as_str()?))).collect();
        all.sort_unstable();
        all.iter().find(|it| it.0 >= 32).or(all.last()).map(|it| it.1.to_owned())
    };
    let own = |name: &String| {
        let path = Path::new(name);
        let inside = path.components().all(|it| matches!(it, Component::Normal(_)));
        inside && path.extension().is_some_and(|it| it.eq_ignore_ascii_case("png")) && folder.join(path).is_file()
    };
    let names = sets.filter_map(one).map(|name| {
        let name = name.strip_prefix("./").unwrap_or(&name);
        name.strip_prefix('/').unwrap_or(name).to_owned()
    });
    names.into_iter().find(own)
}

fn not(asks: impl Fn(&str) -> bool) -> String {
    let lacks = MISSING.iter().filter(|(it, _)| asks(it) && !(cfg!(windows) && WINDOWS.contains(it)));
    let lacks: Vec<_> = lacks.map(|it| it.1).collect();
    if lacks.is_empty() { String::new() } else { format!("Parts of it will not work: {}.", lacks.join(", ")) }
}

/// What it asks for and gets, for somebody who never wrote one.
fn may(asks: &BTreeSet<String>) -> String {
    let every = asks.iter().any(|it| it == "<all_urls>" || it.contains("://*/"));
    let site = |it: &String| Some(it.split_once("://")?.1.split('/').next()?.trim_start_matches("*.").to_owned());
    let sites: BTreeSet<_> = asks.iter().filter_map(site).filter(|it| !it.is_empty()).collect();
    let sites: Vec<_> = sites.into_iter().collect();
    let what = match &*sites {
        _ if every => "It reads and changes every page you open".into(),
        [] if asks.contains("activeTab") => "It reads and changes a page only when you press its name there".into(),
        [] => "It reads none of your pages".into(),
        [one, two, _, _, ..] => {
            format!("It reads and changes pages of {one}, {two} and {} more sites", sites.len() - 2)
        }
        few => format!("It reads and changes pages of {}", few.join(", ")),
    };
    let sees: Vec<_> = SEES.iter().filter(|(it, _)| asks.contains(*it)).map(|it| it.1).collect();
    if sees.is_empty() { format!("{what}.") } else { format!("{what}, and sees {}.", sees.join(" and ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(manifest: &str) -> Extension {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("from");
        fs::create_dir(&from).unwrap();
        fs::write(from.join("manifest.json"), manifest).unwrap();
        unpack(&from, &folder.path().join("to")).unwrap()
    }

    #[test]
    fn one_that_was_off_for_a_whole_host_is_off_on_each_site_there_and_nowhere_else() {
        assert!(covers("onrender.com", "mine.onrender.com") && covers("shop.example", "shop.example"));
        for other in ["render.com", "myonrender.com", "onrender.com.example"] {
            assert!(!covers("onrender.com", other), "{other}");
        }
        assert!(!covers("mine.onrender.com", "onrender.com") && !covers("mine.onrender.com", "yours.onrender.com"));
    }

    #[test]
    fn its_sign_is_a_picture_of_its_own_that_is_sharp_and_never_another_file() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["s16.png", "s48.png", "s128.png"] {
            fs::write(folder.path().join(name), "a picture").unwrap();
        }
        let sign = |words: &str| sign(&serde_json::from_str(words).unwrap(), folder.path());
        let all = r#""16": "s16.png", "48": "/s48.png", "128": "s128.png""#;
        assert_eq!(sign(&format!(r#"{{"icons": {{{all}}}}}"#)).as_deref(), Some("s48.png"));
        assert_eq!(
            sign(r#"{"action": {"default_icon": "s16.png"}, "icons": {"48": "s48.png"}}"#).as_deref(),
            Some("s16.png")
        );
        assert_eq!(sign(r#"{"icons": {"48": "gone.png", "16": "s16.png"}}"#), None);
        for out in ["../s48.png", "a/../../s48.png", "https://a.example/s48.png"] {
            assert_eq!(sign(&format!(r#"{{"icons": {{"48": "{out}"}}}}"#)), None, "{out}");
        }
    }

    #[test]
    fn what_one_may_do_is_said_in_plain_words() {
        let with = |more: &str| read(&format!(r#"{{"name": "It", {more}}}"#));
        let every = "It reads and changes every page you open.";
        assert_eq!(with(r#""host_permissions": ["<all_urls>"]"#).may, every);
        assert_eq!(with(r#""permissions": ["https://*/*"]"#).may, every);
        assert_eq!(with(r#""content_scripts": [{"matches": ["*://*/*"], "js": ["a.js"]}]"#).may, every);
        assert_eq!(with(r#""permissions": ["storage"]"#).may, "It reads none of your pages.");
        assert_eq!(
            with(r#""permissions": ["activeTab"]"#).may,
            "It reads and changes a page only when you press its name there."
        );
        let some =
            |sites: &[&str]| with(&format!(r#""host_permissions": {:?}, "permissions": ["cookies"]"#, sites)).may;
        assert_eq!(
            some(&["https://*.b.example/*", "http://b.example/x"]),
            "It reads and changes pages of b.example, and sees your sign-ins."
        );
        let many = ["https://a.example/*", "https://b.example/*", "https://c.example/*", "https://d.example/*"];
        assert_eq!(
            some(&many),
            "It reads and changes pages of a.example, b.example and 2 more sites, and sees your sign-ins."
        );
    }

    #[test]
    fn what_will_not_work_is_said_before_it_is_added() {
        let it = read(
            r#"{"name": "It", "devtools_page": "a.html", "permissions": ["bookmarks", "tabs"], "optional_permissions": ["nativeMessaging"]}"#,
        );
        assert_eq!(
            it.not,
            "Parts of it will not work: its panel for developers, your bookmarks, its program on this computer."
        );
        // Windows has these.
        let it = read(r#"{"name": "It", "permissions": ["history", "fontSettings", "idle", "proxy"]}"#);
        let not = "Parts of it will not work: your history, its list of fonts, locking when you are away, another way to the web.";
        assert_eq!(it.not, if cfg!(windows) { "" } else { not });
        assert_eq!(read(r#"{"name": "It", "permissions": ["tabs"]}"#).not, "");
    }

    #[test]
    fn our_file_stands_first_in_every_part_of_it() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir_all(from.join("dist/pages")).unwrap();
        let write = |name: &str, words: &str| fs::write(from.join("dist").join(name), words).unwrap();
        write(
            "manifest.json",
            r#"{"name": "A // \"b\", c", "background": {"service_worker": "./back.js", "type": "module"}, // "x"
            // y
            "content_scripts": [{"js": ["a.js"]}, {"js": ["a.js"], "world": "MAIN"}, {"css": ["a.css"]}]}"#,
        );
        write("back.js", "own");
        write("pages/one.html", "<!DOCTYPE html><html lang=en><head><script src=a.js></script>");
        write("pages/two.html", "words alone");
        // As the store packs it, in a folder of its own.
        let zip = folder.path().join("it.zip");
        let packed =
            tar().args(["--format", "zip", "-cf"]).arg(&zip).arg("-C").arg(&from).arg("dist").output().unwrap();
        assert!(packed.status.success(), "{packed:?}");
        let crx = folder.path().join("it.crx");
        let signed =
            [b"Cr24".as_slice(), &3_u32.to_le_bytes(), &5_u32.to_le_bytes(), b"signs", &fs::read(&zip).unwrap()]
                .concat();
        fs::write(&crx, signed).unwrap();
        for from in [&from.join("dist"), &from, &zip, &crx] {
            assert_eq!(unpack(from, &to).unwrap().name, "A // \"b\", c", "{}", from.display());
            let read = |name: &str| fs::read_to_string(to.join(name)).unwrap();
            assert_eq!(read("back.js"), "import '/nova-first.js';\nown");
            assert_eq!(
                read("pages/one.html"),
                "<!DOCTYPE html><script src=\"/nova-first.js\"></script><html lang=en><head><script src=a.js></script>"
            );
            assert_eq!(read("pages/two.html"), "<script src=\"/nova-first.js\"></script>words alone");
            let manifest: Value = serde_json::from_str(&read("manifest.json")).unwrap();
            assert_eq!(
                manifest["content_scripts"].to_string(),
                r#"[{"js":["nova-first.js","a.js"]},{"js":["a.js"],"world":"MAIN"},{"css":["a.css"]}]"#
            );
            assert_eq!(read(FILE), FIRST);
            assert!(!to.with_extension("loose").exists());
        }
    }

    /// Chrome does not start one with a part that is nothing.
    #[test]
    fn what_it_does_not_have_is_not_added_to_it_and_its_name_is_found() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir_all(from.join("_locales/en")).unwrap();
        fs::write(from.join("manifest.json"), r#"{"name": "__MSG_its__", "default_locale": "en"}"#).unwrap();
        let words =
            r#"{"more": {"message": "<a href=\"https://a.example\">\\"}, "its": {"message": "Its // name"}} // Ours."#;
        fs::write(from.join("_locales/en/messages.json"), words).unwrap();
        assert_eq!(unpack(&from, &to).unwrap().name, "Its // name");
        let manifest: Value = serde_json::from_str(&fs::read_to_string(to.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest.as_object().unwrap().keys().collect::<Vec<_>>(), ["default_locale", "key", "name"]);
    }

    /// Without its program it has no password at all, so that is no part of it that will not work.
    #[test]
    fn one_that_is_nothing_without_its_program_says_so_and_names_another_way() {
        let folder = tempfile::tempdir().unwrap();
        let says = |name: &str| {
            let words = format!(r#"{{"name": "{name}", "permissions": ["nativeMessaging", "notifications"]}}"#);
            fs::write(folder.path().join("manifest.json"), words).unwrap();
            unpack(folder.path(), &folder.path().with_extension("to")).unwrap().not
        };
        let it = says("KeePassXC-Browser");
        assert!(it.starts_with("It needs its program") && it.contains("Saved passwords"), "{it}");
        // This one has its passwords from its maker too.
        assert!(
            says("1Password – Password Manager").starts_with("Parts of it will not work: its notices, its program")
        );
    }

    #[test]
    fn what_is_none_or_reaches_out_of_itself_is_not_added() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::create_dir_all(&from).unwrap();
        let no = |from: &Path| unpack(from, &to).unwrap_err();
        assert_eq!(no(&from), "There is no extension in it: it has no manifest.json.");
        fs::write(folder.path().join("no.zip"), "words").unwrap();
        assert_eq!(no(&folder.path().join("no.zip")), "It could not be unpacked.");
        fs::write(from.join("manifest.json"), "words").unwrap();
        assert_eq!(no(&from), "Its manifest.json cannot be read.");
        fs::write(from.join("manifest.json"), r#"{"name": "It"}"#).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", from.join("more")).unwrap();
            assert_eq!(no(&from), "It points to files outside of itself, so it was not added.");
        }
        assert!(!to.exists() && !to.with_extension("loose").exists(), "nothing of it stays");
    }

    /// The four themselves, by hand: `NOVA_OFFERS` is a folder with their files as they came, in the order of the list.
    #[test]
    #[ignore = "needs files that are not in this repository"]
    fn the_four_say_of_themselves_what_we_say() {
        let folder = std::path::PathBuf::from(std::env::var("NOVA_OFFERS").unwrap());
        for (n, it) in OFFERS.iter().enumerate() {
            let file = folder.join(format!("{n}.zip"));
            assert!(it.is(&fs::read(&file).unwrap()), "{}", it.name);
            let to = tempfile::tempdir().unwrap();
            let read = unpack(&file, &to.path().join("to")).unwrap();
            assert_eq!((&*read.name, &*read.may, &*read.not), (it.name, it.may, &*it.not()));
        }
    }
}
