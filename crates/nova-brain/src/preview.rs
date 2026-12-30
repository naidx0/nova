//! What a line of the list says of a message: its first words that say something. Not the greeting, not "Web version", and
//! not the signs of Markdown.

use crate::cut;

const LINE: usize = 280;
/// A line with fewer words after the first one is a name or a sign.
const FEW: usize = 4;
const GREETS: &[&str] = &[
    "hey",
    "hi",
    "hello",
    "dear",
    "hallo",
    "hej",
    "hola",
    "bonjour",
    "ciao",
    "moin",
    "liebe",
    "lieber",
    "good morning",
    "good afternoon",
    "good evening",
    "guten morgen",
    "guten tag",
    "sehr geehrte",
    "greetings",
    "salut",
    "cher",
    "chère",
];
/// Lines that a letter has for its reader's program, or for everybody.
const NOTHING: &[&str] = &[
    "web version",
    "view in browser",
    "view in your browser",
    "view this email",
    "view this message",
    "view online",
    "view as a web",
    "read online",
    "open in browser",
    "open in your browser",
    "having trouble viewing",
    "trouble viewing",
    "email not displaying",
    "click here to view",
    "unsubscribe",
    "im browser",
    "online version",
    "webversion",
    "skip to content",
    "add us to your",
    "forwarded message",
    "original message",
    "begin forwarded",
];
/// The head of a letter that was passed on.
const HEADS: &[&str] =
    &["from:", "to:", "cc:", "date:", "sent:", "subject:", "reply-to:", "von:", "an:", "datum:", "betreff:"];

/// Without what only gives the words their look.
fn bare(line: &str) -> String {
    let line = line
        .trim()
        .trim_start_matches(['#', '>', '*', '-', '+', '=', '|', '~', '\u{2022}', '\u{200c}', '\u{feff}'])
        .trim();
    let (mut out, mut left) = (String::new(), line);
    // `[words](address)` says its words, and a picture nothing.
    while let Some(at) = left.find('[') {
        let picture = left[..at].ends_with('!');
        let Some((says, rest)) = left[at + 1..].split_once("](").filter(|it| !it.0.contains('[')) else { break };
        let Some((_, rest)) = rest.split_once(')') else { break };
        out += left[..at].trim_end_matches('!');
        out += if picture { "" } else { says };
        left = rest;
    }
    out += left;
    let out = out.replace("**", "").replace("__", "");
    let words = out.split_whitespace().filter(|it| !it.contains("://"));
    let words =
        words.map(|it| it.trim_matches(['*', '`', '\u{200c}', '\u{ad}', '\u{feff}'])).filter(|it| !it.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// "Hey Sam, the stand is ready." says that the stand is ready.
fn ungreeted(line: &str) -> &str {
    let low = line.to_lowercase();
    let greets = GREETS
        .iter()
        .any(|it| low.strip_prefix(it).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ',', '!'])));
    if !greets {
        return line;
    }
    // The name before the sign has few words. "Hi" without one is a line of its own, when it is short.
    let ends = line.find([',', '!', ':']).filter(|at| line[..*at].split_whitespace().count() <= 5);
    match ends {
        Some(at) => line[at + 1..].trim_start_matches([',', '!', ':', ' ']),
        None if line.split_whitespace().count() <= 4 => "",
        None => line,
    }
}

fn says(line: &str, title: &str) -> bool {
    let low = line.to_lowercase();
    let short = low.len() < 90;
    line.chars().any(char::is_alphanumeric)
        && !(short && NOTHING.iter().any(|it| low.contains(it)))
        && !HEADS.iter().any(|it| low.starts_with(it))
        && !(low.starts_with("[image") || low.starts_with("[cid"))
        // The subject stands before it already.
        && low.trim_end_matches(['.', '!']) != title.trim().to_lowercase().trim_end_matches(['.', '!'])
}

pub(crate) fn line(text: &str, title: &str) -> String {
    let own = || text.lines().filter(|it| !it.trim_start().starts_with('>')).map(bare);
    let mut all = own().map(|it| ungreeted(&it).to_owned()).filter(|it| says(it, title));
    let first = all.next().map(|mut words| {
        for more in all.filter(|it| it.split_whitespace().count() >= FEW) {
            if words.len() >= LINE {
                break;
            }
            words = format!("{words} {more}");
        }
        words
    });
    // A message that is only "Hi" says that.
    let words = first.or_else(|| own().find(|it| !it.is_empty())).unwrap_or_default();
    cut(&words, LINE).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_the_first_words_that_say_something() {
        for (text, title, says) in [
            ("Hey Sam,\n\nThe stand is ready.\nBo", "", "The stand is ready."),
            (
                "Hi Ada,\n\nThe press came today.\nWe can print from Monday on.\n\nBo Ek",
                "",
                "The press came today. We can print from Monday on.",
            ),
            ("Dear Max,\nThank you for your letter.", "", "Thank you for your letter."),
            ("Hey guys, we open on Monday.", "", "we open on Monday."),
            ("Hello MAXIM ORCHARD,\n\nActivate it.", "", "Activate it."),
            ("Web version\n\nYour seat is now 12A.", "Seat change", "Your seat is now 12A."),
            ("  # Task: count the crates", "", "Task: count the crates"),
            (
                "---------- Forwarded message ---------\nFrom: Bo <bo@example.com>\nDate: Mon\nSubject: Fwd\nTo: Me\n\nSee this.",
                "",
                "See this.",
            ),
            ("Sandboxes update\nThey start faster.", "Sandboxes update", "They start faster."),
            ("**New**: [the press](https://example.com/a?b=c) is here", "", "New: the press is here"),
            ("![logo](https://example.com/l.png)\nIt is out.", "", "It is out."),
            ("> Is it fine?\nIt is.", "", "It is."),
            ("Hi", "", "Hi"),
            ("Hidden costs went up.", "", "Hidden costs went up."),
            ("Hi there we have moved to the new hall", "", "Hi there we have moved to the new hall"),
            ("", "", ""),
        ] {
            assert_eq!(line(text, title), says, "{text}");
        }
    }
}
