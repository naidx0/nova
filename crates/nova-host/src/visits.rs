//! Where the person was on the web, for an agent that is asked about it. The window of this computer writes it down, and only
//! when they let agents look there is any of it read here. Addresses and titles, never what stood on a page.

use std::collections::HashMap;
use std::path::Path;

use nova_model::Ms;
use serde::Deserialize;

use crate::tools::{ago, cut, plain};

/// The window makes this file with its switch, and takes it away with it.
const MAY: &str = "agents-see-visits";
/// Both as the window writes them: all, and what came since.
const ALL: [&str; 2] = ["sites", "sites-lately"];
const MOST: usize = 12;
/// No word is so long, but a key is.
const LONG: usize = 20;
/// In the path of an address that signs somebody in.
const SIGNING: [&str; 14] = [
    "reset", "magic", "verif", "invit", "login", "signin", "sign-in", "auth", "callback", "confirm", "token",
    "session", "password", "activat",
];
/// Words about when, which stand in no title.
const WHEN: [&str; 4] = ["today", "yesterday", "lately", "recently"];

#[derive(Deserialize)]
struct Visit {
    address: String,
    title: String,
    last: Ms,
}

/// Those with all the words, the last first. `data`: the folder of Nova.
pub fn about(data: &Path, words: &[String]) -> Vec<String> {
    let folder = data.join("window");
    let words: Vec<_> = words.iter().filter(|it| !WHEN.contains(&it.as_str())).collect();
    if words.is_empty() || !folder.join(MAY).is_file() {
        return vec![];
    }
    let mut all: HashMap<String, Visit> = HashMap::new();
    for name in ALL {
        let read = std::fs::read(folder.join(name)).ok();
        let read: Vec<Visit> = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        for it in read {
            if all.get(&it.address).is_none_or(|was| was.last <= it.last) {
                all.insert(it.address.clone(), it);
            }
        }
    }
    // A bookmark where they never were has no time. What is not given is not searched either: else it could be guessed,
    // letter by letter.
    let has = |it: &mut Visit| {
        let Some(address) = given(&it.address).map(str::to_owned) else { return false };
        it.address = address;
        let low = format!("{} {}", it.address, it.title).to_lowercase();
        it.last > 0 && words.iter().all(|word| low.contains(word.as_str()))
    };
    let mut found: Vec<_> = all.into_values().filter_map(|mut it| has(&mut it).then_some(it)).collect();
    found.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.address.cmp(&b.address)));
    let row =
        |it: &Visit| format!("{} | {} | {}", plain(cut(&it.title, 120)), plain(cut(&it.address, 200)), ago(it.last));
    found.iter().take(MOST).map(row).collect()
}

/// What an agent may know of an address. What stands behind a question mark can be a key, and nothing is left of an address
/// that is one by its path, as in a letter for a new password. The long number of a document is none.
fn given(address: &str) -> Option<&str> {
    let address = address.split(['?', '#', ';']).next()?;
    let path = address.split_once("://").map_or(address, |(_, rest)| rest);
    let mut signs = false;
    for part in path.split('/').skip(1) {
        if signs && part.chars().filter(char::is_ascii_alphanumeric).count() > LONG {
            return None;
        }
        let low = part.to_lowercase();
        // Who wrote it is nobody who signs in.
        let low = if low.starts_with("author") && !low.starts_with("authori") { "" } else { &low };
        signs |= SIGNING.iter().any(|word| low.contains(word));
    }
    Some(address)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn finds(all: &[(&str, &str)], words: &str) -> Vec<String> {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join("window");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(MAY), "1").unwrap();
        let visit =
            |(address, title): &(&str, &str)| serde_json::json!({"address": address, "title": title, "last": 5});
        let all: Vec<_> = all.iter().map(visit).collect();
        std::fs::write(folder.join(ALL[0]), serde_json::to_vec(&all).unwrap()).unwrap();
        about(data.path(), &words.split(' ').map(str::to_owned).collect::<Vec<_>>())
    }

    /// Whoever could search in what is not given would guess it letter by letter.
    #[test]
    fn nobody_finds_a_page_by_what_is_kept_back_of_its_address() {
        let all = [("https://bread.example/rye?key=abc#part", "Rye")];
        assert_eq!(finds(&all, "bread.example/rye").len(), 1);
        for guess in ["key", "key=a", "abc", "rye?", "part"] {
            assert_eq!(finds(&all, guess), Vec::<String>::new(), "{guess}");
        }
    }

    #[test]
    fn an_address_that_is_itself_a_key_is_not_given_and_a_document_is() {
        let long = "aB3dE5gH7jK9mN1pQ3sT5v";
        for word in ["reset", "Magic", "verify", "invite", "login", "auth", "callback", "confirm", "password-reset"] {
            let address = format!("https://bread.example/{word}/{long}");
            assert_eq!(finds(&[(&address, "Bread")], "bread"), Vec::<String>::new(), "{address}");
            let between = format!("https://bread.example/{word}/ada/{long}/next");
            assert_eq!(finds(&[(&between, "Bread")], "bread"), Vec::<String>::new(), "{between}");
        }
        let uuid = "https://bread.example/invite/0198c3f2-7a41-7c2e-9d10-5b6f1c2d3e4f";
        assert_eq!(finds(&[(uuid, "Bread")], "bread"), Vec::<String>::new());
        let fine = [
            "https://docs.example/document/d/1aB3dE5gH7jK9mN1pQ3sT5vX7zA9cE1gH3jK5mN7pQ",
            "https://bread.example/login",
            "https://bread.example/author/ada-who-writes-about-bread-and-salt",
        ];
        for address in fine {
            assert_eq!(finds(&[(address, "Bread")], "bread").len(), 1, "{address}");
        }
    }
}
