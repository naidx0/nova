//! What the words of a message make a real program put along, unasked: Claude Code 2.1.358 and Grok 2.0.15 tried out, Codex
//! 0.180.0 and OMP 19.8.11 as their sources say it. All of it at once, so that nothing has to know which program it talks to.

use std::fs;

/// The skill that everybody has here.
const SKILL: &str = "zebra";

/// What the files say that are named with `@`, and the skill when one calls it.
pub fn loads(text: &str) -> Vec<String> {
    let mut all = vec![];
    for (at, _) in text.match_indices('@') {
        // Grok minds only a letter or a number before it, and takes "\@", "x/@" and what nobody sees for a beginning. A gap
        // may stand behind it. Its model did not say so once, what it keeps of the talk did.
        if text[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let rest = text[at + 1..].trim_start_matches(' ');
        let path = match rest.chars().next().filter(|it| "\"'".contains(*it)) {
            Some(quote) => rest[1..].split(quote).next(),
            None => rest.split(|c: char| c.is_whitespace() || c == '@').next(),
        };
        let path = path.unwrap_or_default().trim_end_matches(|c| ")]}>.,;:!?\"'`\\".contains(c));
        all.extend(fs::read_to_string(path).ok().map(|it| it.trim().to_owned()));
    }
    let named = |c: char| c.is_ascii_alphanumeric() || "_-:".contains(c);
    let calls = |it: &str| it.strip_prefix(SKILL).is_some_and(|more| !more.starts_with(named));
    let slash = text.split_whitespace().any(|it| it.strip_prefix("/skill:") == Some(SKILL));
    if slash || text.split('$').skip(1).any(calls) {
        all.push(SKILL.into());
    }
    all
}
