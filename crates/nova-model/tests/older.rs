//! A person updates one of two computers first, and sometimes goes back. So everything that travels or is kept has to read
//! in both directions with the versions that people have. `older.jsonl` holds the shape of all of it in the first one, 0.0.1,
//! and `older-0.0.10.jsonl` in the one that most have now, one type a line. They are made of its source, never by hand. The
//! second is made anew when most people have a newer one:
//!
//!     OLDER=<folder with its source> cargo test -p nova-model --test older the_versions
//!
//! What goes red here goes red for a person as an empty terminal or a session that is not there. Keep the old field, or
//! give the new one a default. If only the name of a type in Rust changed, change it in the record too.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, fs, path::Path};
use syn::{Attribute, Fields, Item, ext::IdentExt, punctuated::Punctuated, spanned::Spanned};

/// What stands on the wire: a field `.name` or a kind `name`, `name.field` within a kind, and of what type. After the type,
/// `?`: it may be missing when it is read. `~`: it can be left out when it is written. `*`: any other kind reads as well.
type Shape = BTreeMap<String, String>;
/// By file and name: there are two called `Step`.
type All = BTreeMap<String, Shape>;

const RECORDS: [&str; 2] = [
    concat!(env!("CARGO_MANIFEST_DIR"), "/tests/older.jsonl"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/tests/older-0.0.10.jsonl"),
];

/// One line of source, without what only Rust sees.
fn text(of: &impl Spanned) -> String {
    let words = of.span().source_text().unwrap_or_default().replace("crate::", "").replace("Box<", "<");
    words.split_whitespace().collect()
}

#[derive(Default)]
struct Serde(BTreeMap<String, String>);

impl Serde {
    fn of(attrs: &[Attribute]) -> Self {
        let mut all = BTreeMap::new();
        for it in attrs.iter().filter(|it| it.path().is_ident("serde")) {
            let read = it.parse_nested_meta(|it| {
                let value = it.value().and_then(|v| v.parse::<syn::LitStr>()).map_or(String::new(), |v| v.value());
                all.insert(it.path.require_ident()?.to_string(), value);
                Ok(())
            });
            read.expect("a serde attribute");
        }
        Self(all)
    }
    fn has(&self, what: &str) -> bool {
        self.0.contains_key(what)
    }
    fn name(&self, ident: &syn::Ident, all: Option<&String>) -> String {
        let ident = ident.unraw().to_string();
        self.0.get("rename").cloned().unwrap_or_else(|| match all.map(String::as_str) {
            None => ident,
            Some("lowercase") => ident.to_lowercase(),
            Some("snake_case") => ident.char_indices().fold(String::new(), |all, (at, c)| {
                all + if at > 0 && c.is_uppercase() { "_" } else { "" } + &c.to_lowercase().to_string()
            }),
            Some(other) => panic!("nobody taught this test {other}"),
        })
    }
}

fn put(shape: &mut Shape, before: &str, fields: &Fields, default: bool) {
    for (at, field) in fields.iter().enumerate() {
        let (serde, mut is) = (Serde::of(&field.attrs), text(&field.ty));
        if serde.has("skip") {
            continue;
        }
        let own = serde.has("with") || serde.has("deserialize_with");
        if default || serde.has("default") || is.starts_with("Option<") && !own {
            is += "?";
        }
        if serde.has("skip_serializing_if") {
            is += "~";
        }
        let name = field.ident.as_ref().map_or(at.to_string(), |it| serde.name(it, None));
        shape.insert(format!("{before}.{name}"), is);
    }
}

/// `places`: written by postcard, which knows no names, only places. There a type stays as it is.
fn shape(item: &Item, places: bool, model: bool) -> Option<(String, Shape)> {
    let (ident, attrs) = match item {
        Item::Struct(it) => (&it.ident, &it.attrs),
        Item::Enum(it) => (&it.ident, &it.attrs),
        Item::Type(it) if model => return Some((it.ident.to_string(), [("=".into(), text(&it.ty))].into())),
        _ => return None,
    };
    let derives = attrs.iter().filter(|it| it.path().is_ident("derive"));
    let derives: Vec<_> = derives
        .flat_map(|it| it.parse_args_with(Punctuated::<syn::Path, syn::Token![,]>::parse_terminated).unwrap())
        .collect();
    if !["Serialize", "Deserialize"].iter().all(|it| derives.iter().any(|path| path.is_ident(it))) {
        return None;
    }
    let (serde, mut shape) = (Serde::of(attrs), Shape::new());
    if let Some(from) = serde.0.get("from").filter(|_| serde.has("into")) {
        shape.insert("=".into(), from.split_whitespace().collect());
    } else if let Item::Struct(it) = item {
        put(&mut shape, "", &it.fields, serde.has("default"));
    } else if let Item::Enum(it) = item {
        for kind in &it.variants {
            let own = Serde::of(&kind.attrs);
            if own.has("untagged") || own.has("other") {
                shape.insert("*".into(), String::new());
            }
            // One that is skipped is never written.
            if own.has("untagged") || own.has("skip") {
                continue;
            }
            let name = own.name(&kind.ident, serde.0.get("rename_all"));
            put(&mut shape, &name, &kind.fields, false);
            shape.insert(name, String::new());
        }
    }
    if places {
        let order = |fields: &Fields| fields.iter().map(|it| text(&it.ty)).collect::<Vec<_>>().join(",");
        let order = match item {
            Item::Struct(it) => order(&it.fields),
            Item::Enum(it) => it.variants.iter().map(|it| format!("{}({})", it.ident, order(&it.fields))).collect(),
            _ => String::new(),
        };
        shape = [("=".into(), order)].into();
    }
    Some((ident.to_string(), shape))
}

fn files(folder: &Path, all: &mut Vec<std::path::PathBuf>) {
    for it in fs::read_dir(folder).unwrap().flatten().map(|it| it.path()) {
        if it.is_dir() {
            files(&it, all)
        } else if it.extension().is_some_and(|e| e == "rs") {
            all.push(it)
        }
    }
}

/// Everything in the source below `root` that is both written and read.
fn read(root: &Path) -> All {
    let mut found = vec![];
    files(&root.join("window/src"), &mut found);
    for it in fs::read_dir(root.join("crates")).unwrap().flatten() {
        files(&it.path().join("src"), &mut found);
    }
    let one = |file: &Path| {
        let source = fs::read_to_string(file).unwrap();
        let name = file.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        // The tests in it are its larger half. The page of a phone brings its own other half.
        if !source.contains("Deserialize") && !name.starts_with(MODEL) || name.ends_with("tests.rs") {
            return All::new();
        }
        let source = source.split("\nmod tests {").next().unwrap().to_owned() + "\nmod tests {}";
        let items = syn::parse_file(&source).unwrap_or_else(|e| panic!("{name}: {e}")).items;
        let shapes = items.iter().filter_map(|it| shape(it, name.contains("nova-road"), name.starts_with(MODEL)));
        shapes.map(|(it, shape)| (format!("{name} {it}"), shape)).collect()
    };
    let one = &one;
    // What stands in the tables stays, and more may come.
    let tables = fs::read_to_string(root.join("crates/nova-store/src/schema.sql")).unwrap();
    let tables: String = tables.lines().filter(|it| !it.starts_with("--")).flat_map(|it| [it.trim(), " "]).collect();
    let tables = tables.split(';').map(|it| (format!(".{}", it.trim()), "?".into())).collect();
    let mut found: All = std::thread::scope(|all| {
        let all: Vec<_> = found
            .chunks(found.len() / 8 + 1)
            .map(|some| all.spawn(move || some.iter().flat_map(|it| one(it)).collect::<All>()))
            .collect();
        all.into_iter().flat_map(|it| it.join().unwrap()).collect()
    });
    found.insert("schema.sql".into(), tables);
    found
}

/// What a host does not know of these it refuses whole, in words. A window keeps such an act as it is.
const REFUSED: [&str; 2] = ["crates/nova-model/src/act.rs Act", "crates/nova-model/src/link.rs Get"];

/// Each question of these has a line of its own, from a window to the engine of the same computer. An older engine ends that
/// one line when it does not know the question, and whoever asked goes on without an answer. So new ones may come at the end.
const HANGS_UP: [&str; 1] = ["crates/nova-road/src/control.rs Ask"];

/// All types that can come within one of `roots`, but not what is refused before that.
fn within<'a>(all: &'a All, roots: &[&'a str]) -> Vec<&'a str> {
    let mut seen = roots.to_vec();
    for at in 0.. {
        let Some(key) = seen.get(at) else { break };
        let file = key.split(' ').next().unwrap();
        let words = all[*key].values().flat_map(|it| it.split(|c: char| !c.is_alphanumeric()));
        for word in words.filter(|it| !it.is_empty()) {
            let named = |it: &&String| it.split(' ').nth(1) == Some(word);
            let mine = all.get_key_value(&format!("{file} {word}")).map(|it| it.0);
            let more: Vec<_> = mine
                .map_or_else(|| all.keys().filter(|it| it.starts_with(MODEL)).filter(named).collect(), |it| vec![it]);
            for it in more {
                if !seen.contains(&it.as_str()) && !REFUSED.contains(&it.as_str()) {
                    seen.push(it);
                }
            }
        }
    }
    seen
}

const MODEL: &str = "crates/nova-model/";

/// What goes wrong between the two, whichever of them speaks.
fn wrong(old: &All, new: &All) -> Vec<String> {
    let link = |it: &str| format!("{MODEL}src/link.rs {it}");
    // A window passes over a whole word it does not know, and hears new answers only to what it asked itself.
    let (up, down, got) = (link("Up"), link("Down"), link("Got"));
    let passed: Vec<_> = within(old, &[&got])
        .into_iter()
        .filter(|it| old[&got].values().any(|is| it.ends_with(&format!(" {}", is.rsplit("::").next().unwrap_or(is)))))
        .chain([&*up, &down, &got])
        .collect();
    let refused = within(old, &REFUSED);
    let heard: Vec<_> = old.keys().map(String::as_str).filter(|it| !refused.contains(it)).collect();
    let heard = within(old, &heard);
    let mut bad = vec![];
    for (key, was) in old {
        let Some(is) = new.get(key) else {
            bad.push(format!("{key} is gone"));
            continue;
        };
        for (name, was) in was {
            let plain = |it: &str| it.trim_end_matches(['?', '~']).to_owned();
            match is.get(name) {
                // Without it the older one reads its default.
                None if name.contains('.') && was.contains('?') => {}
                None if name.contains('.') || !is.contains_key("*") => {
                    bad.push(format!("{key}: {name} is taken out, and the older one looks for it"))
                }
                Some(is) if HANGS_UP.contains(&key.as_str()) && is.starts_with(was.as_str()) => {}
                Some(is) if plain(is) != plain(was) => bad.push(format!("{key}: {name} was {was} and is {is}")),
                Some(is) if is.contains('~') && !was.contains('?') => {
                    bad.push(format!("{key}: {name} can be left out, and the older one needs it"))
                }
                Some(is) if was.contains('~') && !is.contains('?') => {
                    bad.push(format!("{key}: {name} is needed, and the older one leaves it out"))
                }
                _ => {}
            }
        }
        for (name, now) in is.iter().filter(|it| !was.contains_key(it.0)) {
            let kind = name.split('.').next().unwrap();
            if name.contains('.') {
                if (kind.is_empty() || was.contains_key(kind)) && !now.contains('?') {
                    bad.push(format!("{key}: {name} is new and has no default, and the older one does not say it"));
                }
            } else if !was.contains_key("*")
                && !passed.contains(&key.as_str())
                && (heard.contains(&key.as_str()) || !refused.contains(&key.as_str()))
            {
                bad.push(format!("{key}: {name} is a new kind, and the older one cannot pass over it"));
            }
        }
    }
    bad
}

fn today() -> All {
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

#[test]
fn the_versions_that_people_have_and_this_one_understand_each_other() {
    if let Some(older) = std::env::var_os("OLDER") {
        let lines: Vec<_> =
            read(Path::new(&older)).iter().map(|it| serde_json::to_string(&it).unwrap() + "\n").collect();
        fs::write(RECORDS[1], lines.concat()).unwrap();
    }
    let now = today();
    let mut bad = vec![];
    for record in RECORDS {
        let older: All = fs::read_to_string(record)
            .unwrap()
            .lines()
            .map(|it| serde_json::from_str::<(String, Shape)>(it).unwrap())
            .collect();
        assert!(older.len() > 200, "{record}");
        bad.extend(wrong(&older, &now).into_iter().map(|it| format!("{}: {it}", record.rsplit('/').next().unwrap())));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A new answer is only heard by whoever asked for it, and no older one does. A new kind within an answer comes to all.
#[test]
fn only_what_the_older_one_can_do_without_or_never_hears_is_no_harm() {
    let today = today();
    let harm = |ends: &str, change: &dyn Fn(&mut Shape)| {
        let mut new = today.clone();
        change(new.iter_mut().find(|it| it.0.ends_with(ends)).unwrap().1);
        wrong(&today, &new).len()
    };
    let without = |ends: fn(&str) -> bool| {
        harm("thing.rs Thing", &|thing| {
            let name = thing.iter().find(|it| ends(it.1)).unwrap().0.clone();
            thing.remove(&name);
        })
    };
    assert_eq!((without(|is| is.contains('?')), without(|is| !is.contains('?'))), (0, 1));
    let with = |ends: &str| harm(ends, &|all| _ = all.insert("quite_new".into(), String::new()));
    assert_eq!((with("brain.rs GotBrain"), with("brain.rs Stand")), (0, 1));
    // Where only the place of a kind says which it is: one more question at the end, one before the others, and a changed one.
    let places = |ends: &str, change: &dyn Fn(&str) -> String| {
        harm(ends, &|all| _ = all.entry("=".into()).and_modify(|it| *it = change(it)))
    };
    let asks = |change: &dyn Fn(&str) -> String| places("control.rs Ask", change);
    assert_eq!(asks(&|it| format!("{it}New(EndpointId)")), 0);
    assert_eq!((asks(&|it| format!("New(){it}")), asks(&|it| it.replacen("String", "u8", 1))), (1, 1));
    assert_eq!(places("control.rs Answer", &|it| format!("{it}New()")), 1, "nobody hangs up on an answer");
}
