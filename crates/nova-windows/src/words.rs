//! The window as short text: what a screen reader would say, with a number for each thing that can be pressed or typed
//! into. The same words as for a page, so that an agent has to learn them once.

use std::collections::HashMap;
use std::fmt::Write;

use crate::line::{No, Step};
use crate::reach::{Part, Role};

/// More than this is not a look but a book.
const MOST: usize = 15_000;

/// Something in the window that has a number.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub key: Vec<i32>,
    pub role: &'static str,
    pub name: String,
}

impl Thing {
    pub fn words(&self) -> String {
        if self.name.is_empty() {
            format!("a {}", self.role)
        } else {
            format!("{} \"{}\"", self.role, short(&self.name))
        }
    }
}

/// A number belongs to one thing for good: a thing that goes, or is called something else, takes its number with it.
#[derive(Default)]
pub struct Numbers {
    things: Vec<Thing>,
    known: HashMap<Vec<i32>, usize>,
}

impl Numbers {
    pub fn give(&mut self, thing: Thing) -> usize {
        if let Some(n) = self.known.get(&thing.key).copied().filter(|n| self.things[n - 1] == thing) {
            return n;
        }
        self.known.insert(thing.key.clone(), self.things.len() + 1);
        self.things.push(thing);
        self.things.len()
    }

    pub fn get(&self, n: usize) -> Option<&Thing> {
        self.things.get(n.checked_sub(1)?)
    }
}

pub fn thing(part: &Part) -> Option<Thing> {
    let Role::Thing(role) = part.role else { return None };
    Some(Thing { key: part.key.clone(), role, name: part.name.clone() })
}

/// The whole window in words. `all`: also what is scrolled away.
pub fn tell(parts: &[Part], numbers: &mut Numbers, title: &str, program: &str, all: bool) -> String {
    let mut lines = format!("\"{title}\" {program}");
    let mut words = String::new();
    // How far in each open group is, and the names around, which need no saying twice.
    let mut around: Vec<(usize, usize, &str)> = vec![];
    let mut left_out = 0;
    for (at, part) in parts.iter().enumerate() {
        while around.last().is_some_and(|(deep, ..)| *deep >= part.deep) {
            around.pop();
        }
        let indent = around.last().map_or(0, |(_, indent, _)| *indent);
        let n = thing(part).map(|t| numbers.give(t));
        if !(all || part.seen) {
            left_out += usize::from(n.is_some());
            continue;
        }
        let said = |name: &str| around.iter().any(|(.., around)| around.contains(name));
        match part.role {
            Role::Thing(role) => {
                flush(&mut lines, &mut words, indent);
                newline(&mut lines, indent);
                let repeated = role == "field"
                    && part.name.is_empty()
                    && around.last().is_some_and(|(.., name)| *name == part.value);
                about(&mut lines, part, role, n.unwrap_or_default(), repeated);
                around.push((part.deep, indent + 1, &part.name));
            }
            // The first line says it.
            Role::Group(_) if part.deep == 0 => {}
            Role::Group(role) if !part.name.is_empty() && !said(&part.name) => {
                flush(&mut lines, &mut words, indent);
                newline(&mut lines, indent);
                let _ = write!(lines, "{role} \"{}\"", short(&part.name));
                around.push((part.deep, indent + 1, &part.name));
            }
            Role::Group(_) if !words.is_empty() => flush(&mut lines, &mut words, indent),
            Role::Words | Role::Cell => {
                let name = if part.value.is_empty() { &part.name } else { &part.value };
                // The words beside a field are its name already.
                let label = parts[at + 1..].iter().take(3).any(|p| matches!(p.role, Role::Thing(_)) && p.name == *name);
                if name.is_empty() || said(name) || label {
                    continue;
                }
                if !words.is_empty() {
                    words.push_str(if part.role == Role::Cell { " | " } else { "\n" });
                }
                words.push_str(name);
            }
            Role::Other | Role::Group(_) => {}
        }
    }
    flush(&mut lines, &mut words, around.last().map_or(0, |(_, indent, _)| *indent));
    if left_out > 0 {
        let _ = write!(lines, "\n{left_out} more things are out of sight: scroll, or look({{ all: true }}).");
    }
    if lines.len() < MOST { lines } else { nova_program::cut(&lines, MOST) }
}

fn newline(lines: &mut String, indent: usize) {
    lines.push('\n');
    for _ in 0..indent {
        lines.push_str("  ");
    }
}

fn flush(lines: &mut String, words: &mut String, indent: usize) {
    for line in words.lines().filter(|l| !l.trim().is_empty()) {
        newline(lines, indent);
        lines.push_str(line.trim());
    }
    words.clear();
}

fn about(words: &mut String, part: &Part, role: &str, n: usize, repeated: bool) {
    let _ = write!(words, "[{n}] {role}");
    if !part.name.is_empty() {
        let _ = write!(words, " \"{}\"", short(&part.name));
    }
    if part.hidden {
        words.push_str(" = (hidden)");
    } else if !repeated && !part.value.is_empty() && part.value != part.name {
        let _ = write!(words, " = \"{}\"", short(&part.value));
    }
    if !part.states.is_empty() {
        let _ = write!(words, " ({})", part.states.join(", "));
    }
}

/// Everything that can be read, without numbers.
pub fn plain(parts: &[Part]) -> String {
    let mut lines: Vec<&str> = vec![];
    for part in parts.iter().filter(|p| p.seen) {
        for words in [&part.name, &part.value] {
            if !words.is_empty() && lines.last() != Some(&words.as_str()) {
                lines.push(words);
            }
        }
    }
    lines.join("\n")
}

/// The one thing with this name, or `button "Save"` when the name alone is not enough.
pub fn find<'a>(parts: &'a [Part], numbers: &mut Numbers, words: &str) -> Step<&'a Part> {
    let (role, name) = split_role(words);
    let wanted = even(name);
    let things = || parts.iter().filter(|p| matches!(p.role, Role::Thing(r) if role.is_none_or(|w| w == r)));
    let mut found: Vec<_> = things().filter(|p| even(&p.name) == wanted).collect();
    if found.is_empty() {
        found = things().filter(|p| even(&p.name).contains(&wanted)).collect();
    }
    match found[..] {
        [] => Err(No::Why(format!("There is nothing called \"{name}\" to press or type into."))),
        [one] => Ok(one),
        _ => {
            let mut list = vec![];
            for part in found.iter().take(8) {
                if let Some(thing) = thing(part) {
                    let words = thing.words();
                    list.push(format!("{} {words}", numbers.give(thing)));
                }
            }
            let list = list.join(", ");
            Err(No::Why(format!("{} things are called \"{name}\": {list}. Use the number.", found.len())))
        }
    }
}

/// `button "Save"` is a role and a name; everything else is a name.
fn split_role(words: &str) -> (Option<&str>, &str) {
    let words = words.trim();
    match words.strip_suffix('"').and_then(|w| w.split_once(" \"")) {
        Some((role, name)) => (Some(role), name),
        None => (None, words),
    }
}

/// How two pieces of text are compared: without case, spaces and the dots of "Save...".
pub fn even(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    words.trim_end_matches(['.', '\u{2026}', ':']).to_owned()
}

/// Whether something of this name goes to other people or is gone for good. Better once too often: it costs three seconds.
pub fn is_final(name: &str) -> bool {
    const FINAL: &str = "send submit post publish share reply pay buy order purchase checkout book transfer delete erase \
                         remove discard empty unsubscribe senden absenden abschicken veröffentlichen teilen antworten \
                         zahlen bezahlen kaufen bestellen buchen überweisen löschen entfernen verwerfen leeren kündigen";
    name.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|word| FINAL.split(' ').any(|it| it == word))
}

/// Where things go that somebody throws away.
pub fn is_bin(name: &str) -> bool {
    name.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|it| ["trash", "bin", "papierkorb"].contains(&it))
}

/// What is held for the usual keys of a program.
pub const HELD: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

pub fn upper(key: &str) -> String {
    if key.len() == 1 { key.to_uppercase() } else { key.into() }
}

/// "Ctrl+S" and "Cmd+S" are the same here: each system holds its own. Gives the key, and whether Shift is held too.
pub fn held(keys: &str) -> Step<(String, bool)> {
    let no = |why: &str| Err(No::Why(format!("\"{}\" {why}", short(keys))));
    let mut all: Vec<&str> = keys.split('+').map(str::trim).collect();
    let last = all.pop().unwrap_or_default();
    let is = |names: &[&str], it: &str| names.iter().any(|name| name.eq_ignore_ascii_case(it));
    let (mut main, mut shift) = (false, false);
    for it in all {
        if is(&["ctrl", "control", "cmd", "command"], it) {
            main = true;
        } else if is(&["shift"], it) {
            shift = true;
        } else {
            return no("cannot be pressed in the background. Only Ctrl or Cmd, and Shift with it, can go along.");
        }
    }
    let named = crate::reach::KEYS.split(' ').find(|it| it.eq_ignore_ascii_case(last)).map(str::to_owned);
    let one = || Some(last.to_lowercase()).filter(|it| it.len() == 1 && it.chars().all(|c| c.is_ascii_alphanumeric()));
    if is(&["escape", "esc", "tab", "space"], last) {
        return no("belongs to the system.");
    }
    let Some(key) = named.or_else(one).filter(|_| main) else {
        return no("cannot be pressed in the background. Say one letter, one digit, or a key as Enter or Home.");
    };
    match &*key {
        "q" | "w" => no("closes or quits, and that is for the person. Use yourTurn(\"why\")."),
        "c" | "x" | "v" => no("uses the clipboard, and that is the person's. Use read() and type()."),
        _ => Ok((key, shift)),
    }
}

/// Long names are cut for reading; the whole one stays with the number.
pub fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(100) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    }
}

/// For what takes a number.
pub fn number(words: &str) -> Step<f64> {
    words.trim().parse().map_err(|_| No::Why(format!("\"{}\" is no number, and this takes one.", short(words))))
}

/// The one of them with this name. None when there is nothing to choose from.
pub fn pick<T>(option: &str, all: impl IntoIterator<Item = (String, T)>) -> Step<Option<T>> {
    let mut there = vec![];
    for (name, one) in all {
        if even(&name) == even(option) {
            return Ok(Some(one));
        }
        there.push(name);
    }
    if there.is_empty() { Ok(None) } else { Err(none_of(option, &there)) }
}

/// What one could choose, when what was asked for is not there.
pub fn none_of(option: &str, there: &[String]) -> No {
    let more = if there.len() > 30 { ", and more" } else { "" };
    let list = there.iter().take(30).map(|one| format!("\"{one}\"")).collect::<Vec<_>>().join(", ");
    No::Why(format!("There is no \"{option}\". There is {list}{more}."))
}

pub fn other_words(now: &str) -> No {
    No::Why(format!("The words were typed, and now \"{}\" stands there: the program changed them.", short(now)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(deep: usize, role: Role, name: &str, value: &str) -> Part {
        Part {
            key: vec![deep as i32, name.len() as i32, value.len() as i32],
            deep,
            role,
            name: name.into(),
            value: value.into(),
            seen: true,
            ..Default::default()
        }
    }

    fn window() -> Vec<Part> {
        let mut password = part(1, Role::Thing("password"), "Password", "");
        password.hidden = true;
        let mut away = part(2, Role::Thing("option"), "Pear", "");
        away.seen = false;
        vec![
            part(0, Role::Group("window"), "Shop", ""),
            part(1, Role::Words, "Name", ""),
            part(1, Role::Thing("field"), "Name", "Ada"),
            password,
            part(1, Role::Words, "3 left", ""),
            part(1, Role::Thing("list"), "Fruits", ""),
            part(2, Role::Thing("option"), "Apple", ""),
            away,
            part(1, Role::Thing("button"), "Save", ""),
            part(1, Role::Thing("button"), "Save as...", ""),
        ]
    }

    #[test]
    fn a_window_reads_like_a_page() {
        let said = tell(&window(), &mut Numbers::default(), "Shop", "Shop program", false);
        let wanted = "\"Shop\" Shop program\n[1] field \"Name\" = \"Ada\"\n\
            [2] password \"Password\" = (hidden)\n3 left\n[3] list \"Fruits\"\n  [4] option \"Apple\"\n\
            [6] button \"Save\"\n[7] button \"Save as...\"\n1 more things are out of sight: scroll, or look({ all: true }).";
        assert_eq!(said, wanted);
    }

    #[test]
    fn a_name_finds_one_thing_or_says_which_there_are() {
        let (parts, mut numbers) = (window(), Numbers::default());
        assert_eq!(find(&parts, &mut numbers, "save").unwrap().name, "Save");
        assert_eq!(find(&parts, &mut numbers, "Save as").unwrap().name, "Save as...");
        assert_eq!(find(&parts, &mut numbers, "field \"Name\"").unwrap().value, "Ada");
        let No::Why(why) = find(&parts, &mut numbers, "a").unwrap_err() else { panic!() };
        assert!(why.contains("things are called \"a\"") && why.contains("Use the number"), "{why}");
        let No::Why(why) = find(&parts, &mut numbers, "Gone").unwrap_err() else { panic!() };
        assert!(why.contains("nothing called \"Gone\""), "{why}");
    }

    #[test]
    fn what_goes_out_or_is_gone_for_good_is_known_by_its_name() {
        for name in [
            "Send",
            "Send to 3 people",
            "Yes, delete",
            "Delete...",
            "Place order",
            "Jetzt bezahlen",
            "Nachricht senden",
        ] {
            assert!(is_final(name), "{name}");
        }
        for name in ["Save", "Sender", "Next", "Postpone", "Orders", "Show details", "", "Cancel"] {
            assert!(!is_final(name), "{name}");
        }
    }

    #[test]
    fn a_number_goes_with_its_thing() {
        let mut numbers = Numbers::default();
        let thing = |key, name: &str| Thing { key: vec![key], role: "button", name: name.into() };
        assert_eq!((numbers.give(thing(1, "Yes")), numbers.give(thing(2, "No"))), (1, 2));
        assert_eq!(numbers.give(thing(1, "Yes")), 1);
        assert_eq!(numbers.give(thing(1, "Pay")), 3, "it is not the same any more");
        assert_eq!(numbers.get(1).unwrap().name, "Yes");
        assert!(numbers.get(0).is_none() && numbers.get(9).is_none());
    }
}
