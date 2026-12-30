//! What a page that is a file may take of this computer: what lies in its folder. The engine asks nobody when a picture, a
//! script or a style is a file, and follows every link. It only takes a list of rules beforehand, by how an address is
//! written, and one name can be written in many ways. So the list says what is let in, and never what is not.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use nova_model::files::{inside, real};
use serde_json::{Value, json};

/// So much of a folder is looked through, what is nearest first, and so many rules at most. The rest is not let in.
const LOOKS: usize = 20_000;
const RULES: usize = 2_000;
/// What macOS asks the person about when a program looks into it. A page that lies above them does not get to that.
const ASKED: [&str; 7] = ["Desktop", "Documents", "Downloads", "Library", "Movies", "Music", "Pictures"];

struct Room {
    at: PathBuf,
    /// How its address begins, as a rule.
    its: String,
    above: usize,
    /// Nothing in it leads out, as far down as it goes.
    whole: bool,
    files: Vec<String>,
    /// Links to other folders in here.
    leads: Vec<(String, PathBuf)>,
}

/// The rules for this folder, whose address begins with `its`.
pub fn rules(folder: &Path, its: &str) -> Value {
    let rooms = looks_through(folder, its.chars().map(|it| sign(it, "/%:-_")).collect());
    let lets = |its: String| json!({ "trigger": { "url-filter": its }, "action": { "type": "ignore-previous-rules" } });
    let shuts = |what: &str| json!({ "trigger": { "url-filter": what }, "action": { "type": "block" } });
    let whole: HashMap<_, _> = rooms.iter().map(|it| (it.at.as_path(), it.whole)).collect();
    let mut all = vec![shuts("^file:")];
    for (n, room) in rooms.iter().enumerate() {
        if room.whole {
            // The one above it says so already.
            if n == 0 || !rooms[room.above].whole {
                all.push(lets(format!("^{}", room.its)));
            }
            continue;
        }
        all.extend(room.files.iter().map(|it| lets(format!("^{}{it}([?#].*)?$", room.its))));
        let leads = room.leads.iter().filter(|it| whole.get(it.1.as_path()) == Some(&true));
        all.extend(leads.map(|it| lets(format!("^{}{}/", room.its, it.0))));
    }
    all.truncate(RULES);
    // The engine takes this for a line between two names only when it reads the file.
    all.push(shuts("^file:[^?#]*%2f"));
    Value::Array(all)
}

fn looks_through(folder: &Path, its: String) -> Vec<Room> {
    let room = |at, its, above| Room { at, its, above, whole: true, files: vec![], leads: vec![] };
    let mut rooms = vec![room(folder.into(), its, 0)];
    let Ok(top) = real(folder) else {
        rooms[0].whole = false;
        return rooms;
    };
    rooms[0].at = top.clone();
    let disk = |at: &Path| at.symlink_metadata().ok().map(|it| it.dev());
    let (here, own) = (disk(&top), std::env::home_dir());
    let asked = |at: &Path| at != top && own.as_deref().is_some_and(|own| ASKED.iter().any(|it| at == own.join(it)));
    let (mut n, mut left) = (0, LOOKS);
    while n < rooms.len() {
        let at = rooms[n].at.clone();
        let list = if disk(&at) == here && !asked(&at) { at.read_dir().ok() } else { None };
        rooms[n].whole = list.is_some();
        for it in list.into_iter().flatten() {
            let (Ok(it), true) = (it, left > 0) else {
                rooms[n].whole = false;
                break;
            };
            left -= 1;
            let (path, name) = (it.path(), written(&it.file_name().to_string_lossy()));
            match it.file_type() {
                Ok(kind) if kind.is_dir() => {
                    let its = format!("{}{name}/", rooms[n].its);
                    rooms.push(room(path, its, n));
                }
                Ok(kind) if kind.is_symlink() => match inside(&top, &path.to_string_lossy()) {
                    Some(to) if to.is_dir() => rooms[n].leads.push((name, to)),
                    Some(_) => rooms[n].files.push(name),
                    None => rooms[n].whole = false,
                },
                Ok(_) => rooms[n].files.push(name),
                Err(_) => rooms[n].whole = false,
            }
        }
        n += 1;
    }
    // What leads out makes all those less than whole through which one gets there.
    let by: HashMap<_, _> = rooms.iter().enumerate().map(|(n, it)| (it.at.clone(), n)).collect();
    loop {
        let mut more = false;
        for n in (0..rooms.len()).rev() {
            let leads = |it: &(String, PathBuf)| by.get(&it.1).is_some_and(|to| rooms[*to].whole);
            if rooms[n].whole && !rooms[n].leads.iter().all(leads) {
                rooms[n].whole = false;
                more = true;
            }
            let above = rooms[n].above;
            if !rooms[n].whole && rooms[above].whole {
                rooms[above].whole = false;
                more = true;
            }
        }
        if !more {
            return rooms;
        }
    }
}

/// A name as the engine writes it into an address, for a rule.
fn written(name: &str) -> String {
    let sign = |it: char| match it {
        '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}' | '^' | '%' | '\\' | '\0'..=' ' | '\x7f'.. => {
            it.encode_utf8(&mut [0; 4]).bytes().map(|it| format!("%{it:02X}")).collect()
        }
        _ => sign(it, "-_"),
    };
    name.chars().map(sign).collect()
}

/// A letter that a rule takes for itself. All others could mean something there.
fn sign(it: char, plain: &str) -> String {
    if it.is_ascii_alphanumeric() || plain.contains(it) { it.to_string() } else { format!("\\{it}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lets(folder: &Path) -> Vec<String> {
        let all = rules(folder, "file:///w/");
        let all = all.as_array().expect("a list").iter();
        let lets = all.filter(|it| it["action"]["type"] == "ignore-previous-rules");
        lets.map(|it| it["trigger"]["url-filter"].as_str().expect("a rule").into()).collect()
    }

    #[test]
    fn a_folder_without_a_way_out_is_let_in_with_one_rule() {
        let data = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(data.path().join("work/a/b")).expect("a folder");
        std::os::unix::fs::symlink("..", data.path().join("work/a/round")).expect("a link");
        let work = data.path().join("work");
        assert_eq!(lets(&work), ["^file:///w/"]);
        // One link, and only the way to it is told name by name.
        std::fs::create_dir_all(work.join("c")).expect("a folder");
        std::fs::write(work.join("a/x y.png"), "").expect("a file");
        std::os::unix::fs::symlink("../..", work.join("a/out")).expect("a link");
        let mut is = lets(&work);
        is.sort();
        assert_eq!(is, ["^file:///w/a/b/", "^file:///w/a/x%20y\\.png([?#].*)?$", "^file:///w/c/"]);
    }

    #[test]
    fn a_folder_that_is_too_large_or_gone_lets_in_only_what_was_seen() {
        let data = tempfile::tempdir().expect("a folder");
        for n in 0..=LOOKS {
            std::fs::write(data.path().join(n.to_string()), "").expect("a file");
        }
        let is = lets(data.path());
        assert_eq!(is.len(), RULES - 1);
        assert!(is.iter().all(|it| it.ends_with("([?#].*)?$")));
        assert!(lets(&data.path().join("gone")).is_empty());
    }
}
