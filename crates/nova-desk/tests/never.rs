//! What a person reads is everyday English (#755, `docs/words.md`): none of these words of Nova's own comes back.
//!
//! It reads the sources of all that only a person reads: the window, what it knows, the phone and the set-up. What the engine
//! says is not here, for in `nova-host` what an agent reads stands beside what a person reads.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// Each as it would stand in a sentence, whole words only. What to say instead is in the table of `docs/words.md`.
const NEVER: &[&str] = &[
    "not there any more",
    "is not there",
    "by itself",
    "by themselves",
    "take it back",
    "take that back",
    "take this back",
    "taken back",
    "bring back",
    "put away",
    "set aside",
    "goes on",
    "go on",
    "went on",
    "at work",
    "at it",
    "not answering",
    "does not answer",
    "is away",
    "lend",
    "lent",
    "bring over",
    "bring in",
    "come over",
    "key store",
    "throw away",
    "once more",
    "anew",
    "begin",
    "begins",
    "cannot",
    "could not",
    "does not",
    "do not",
    "is not",
    "are not",
    "did not",
    "will not",
    "nobody",
    "somebody",
    "whoever",
    "letter",
    "letters",
    "talk",
    "talks",
    "chats",
    "errand",
    "who helps",
    "cut off",
    "cancelled",
    "colour",
    "shorten",
    "shortening",
    "too little room",
    "let in",
    "hand back",
    "since, so",
    "until it grows",
    "plan to reset",
    "plan resets",
    "read only",
    "full size",
];

/// Files in which an agent, a log or a picture of a test reads what stands there, and no person.
const NOT_FOR_A_PERSON: &[&str] = &[
    // The tool `draw` and what an agent reads of a drawing.
    "window/src/canvas/agent.rs",
    "window/src/canvas/reads.rs",
    "window/src/canvas/sketch.rs",
    // A made-up session for pictures and for measuring.
    "window/src/scene.rs",
    "window/src/card.rs",
    // What the search of the commands understands: old words lead there, too.
    "crates/nova-desk/src/does.rs",
    // What the agent hears of a choice that the person made, and of a place.
    "crates/nova-desk/src/here.rs",
    // What other programs print, to know it by.
    "crates/nova-desk/src/first.rs",
];

/// What stands in a source and is read by no person, each with its why.
const BUT: &[(&str, &str)] = &[
    // What the person's button says to the agent. It is stored and compared, and shown in other words.
    ("You did not get to your end.", "to a helper"),
    ("Go on from where you were.", "to a helper"),
    ("I am done on the page. What I changed stays. Go on.", "to the agent"),
    ("I am done in the window. Go on.", "to the agent"),
    ("{} is connected now. Go on.", "to the agent"),
    ("How far are you, and what are you waiting for?", "to the agent"),
    ("This came into my Inbox.", "to the agent"),
    ("It is about talk {} in my inbox.", "to the agent"),
    ("The branch does not fit to {} any more.", "to the agent"),
    ("Look into this in the pull request {}", "to the agent"),
    ("The person does not lend this any more.", "to the agent"),
    ("Nothing changed yet. Only the person decides this", "to the agent"),
    ("{} is {} now, it was {}. The person sees it in your talk", "to the agent"),
    // How an engine of any age calls it. The window says it in its own words (`words::of_choice`, `words::of_note`).
    ("Go on", "a name on the wire"),
    ("Go on then", "a name on the wire"),
    ("Let them go on", "a name on the wire"),
    ("Look at it", "a name on the wire"),
    ("Throw away", "a name on the wire"),
    ("Go on with this account", "a name on the wire"),
    ("At work", "a name on the wire"),
    ("Shortening its memory", "a name on the wire"),
    ("Nova ended in the middle of this, and it goes on.", "a name on the wire"),
    ("Do not keep ", "a name on the wire"),
    // What the person types and Nova understands.
    ("do not allow", "typed"),
    // What a shop does on its own site, and that is a chat.
    ("Customer chats", "theirs"),
    ("your customer chats", "theirs"),
    ("Type its first letters, or use the arrows", "of the alphabet"),
    // What other programs say.
    ("did not answer in time", "of another program"),
    // The builder of the plan has this one (21:26Z, #755).
    ("It begins", "until then"),
    // For a programmer, in a panic or in the log.
    ("nobody waits for this", "a panic"),
    ("what is not named here", "a panic"),
    ("a row stands in the talk twice", "a panic"),
    ("what is kept beside the rows is not what they say", "a panic"),
    ("a home that is not its own", "a panic"),
    ("it lay there and nobody could start it", "a panic"),
    ("nobody knows how much there is", "a panic"),
    ("NOVA_SIGN must hold the key", "a command line"),
];

fn top() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(at: &Path, all: &mut Vec<PathBuf>) {
    for it in fs::read_dir(at).unwrap_or_else(|why| panic!("{}: {why}", at.display())).flatten() {
        let path = it.path();
        let name = it.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                files(&path, all);
            }
        } else if [".rs", ".mjs", ".html"].iter().any(|end| name.ends_with(end)) && !name.contains("tests.") {
            all.push(path);
        }
    }
}

/// The parts that only a build for tests has, as `#[cfg(test)]` and `mod name;` say it, each at its place.
fn only_tests(path: &Path, code: &str) -> Vec<PathBuf> {
    let name = path.file_stem().unwrap_or_default();
    let here = path.parent().expect("in a folder");
    let under = if ["main", "lib", "mod"].iter().any(|it| name == *it) { here.to_owned() } else { here.join(name) };
    let parts = code.split("#[cfg(test)]").chain(code.split("#[cfg(all(test")).filter_map(|it| {
        let first = it.lines().map(str::trim).find(|it| it.contains("mod ") && !it.starts_with("//"))?;
        Some(first.split("mod ").nth(1)?.strip_suffix(';')?.to_owned())
    });
    parts.flat_map(|it| [under.join(format!("{it}.rs")), under.join(it)]).collect()
}

/// Every string of a source and its line: no comment, and nothing that is only built for tests.
fn strings(code: &str) -> Vec<(usize, String)> {
    let is = code.as_bytes();
    let (mut at, mut all, mut deep, mut test) = (0, vec![], 0_i32, None);
    let mut soon = false;
    while at < is.len() {
        let rest = &code[at..];
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            at += rest.find("*/").map_or(rest.len(), |it| it + 2);
        } else if rest.starts_with("#[cfg(test)]") || rest.starts_with("#[cfg(all(test") || rest.starts_with("#[test]")
        {
            (soon, at) = (true, at + rest.find(']').unwrap_or(0) + 1);
        } else if let Some(hashes) = raw(rest).filter(|_| at == 0 || !is[at - 1].is_ascii_alphanumeric()) {
            let (from, end) = (at + hashes + 2, format!("\"{}", "#".repeat(hashes)));
            let long = code[from..].find(&end).unwrap_or(0);
            if test.is_none() && !soon {
                all.push((line(code, at), code[from..from + long].to_owned()));
            }
            at = from + long + end.len();
        } else if is[at] == b'"' {
            let mut end = at + 1;
            while end < is.len() && is[end] != b'"' {
                end += 1 + usize::from(is[end] == b'\\');
            }
            if test.is_none() && !soon {
                all.push((line(code, at), code[at + 1..end.min(is.len())].to_owned()));
            }
            at = end + 1;
        } else if is[at] == b'\'' {
            // A letter in quotes, and not the name of a lifetime.
            let end = if rest[1..].starts_with('\\') { rest[2..].find('\'').map(|it| it + 3) } else { letter(rest) };
            at += end.unwrap_or(1);
        } else {
            match is[at] {
                b'{' => {
                    if std::mem::take(&mut soon) && test.is_none() {
                        test = Some(deep);
                    }
                    deep += 1;
                }
                b'}' => {
                    deep -= 1;
                    test = test.filter(|from| *from != deep);
                }
                b';' => soon = false,
                _ => (),
            }
            at += 1;
        }
    }
    all
}

fn raw(rest: &str) -> Option<usize> {
    let hashes = rest.strip_prefix('r')?.bytes().take_while(|it| *it == b'#').count();
    rest[1 + hashes..].starts_with('"').then_some(hashes)
}

fn letter(rest: &str) -> Option<usize> {
    let one = rest[1..].chars().next()?;
    rest[1 + one.len_utf8()..].starts_with('\'').then_some(2 + one.len_utf8())
}

fn line(code: &str, at: usize) -> usize {
    code[..at].matches('\n').count() + 1
}

/// Whether somebody could read it: a sentence, a label or a part of one, and no class, place or name within the code.
fn is_read(says: &str) -> bool {
    let words: Vec<_> = says.split_whitespace().collect();
    let code = |it: &&str| it.contains(['.', '#', '=', '_', '<', '>', '[', '(']) && !it.ends_with(['.', ',', ')', ':']);
    let small = says.trim_start().starts_with(|it: char| it.is_lowercase());
    // Words to search by, and classes, are small words in a row. A part of a sentence has one of these.
    let tied =
        || words.iter().any(|it| ["a", "the", "is", "this", "it", "you", "your", "to", "and", "of"].contains(it));
    !says.is_empty()
        && !words.iter().any(code)
        && (!small || tied() && !words.iter().any(|it| it.contains('-')))
        && !(words.len() == 1 && small)
}

fn has(says: &str, word: &str) -> bool {
    let says = says.to_lowercase();
    let whole = |at: Option<char>| at.is_none_or(|it| !it.is_alphanumeric() && it != '-' && it != '{');
    says.match_indices(word)
        .any(|(at, _)| whole(says[..at].chars().next_back()) && whole(says[at + word.len()..].chars().next()))
}

fn wrong(name: &str, code: &str) -> Vec<String> {
    let all = strings(code).into_iter().filter(|(_, says)| is_read(says));
    let all =
        all.filter(|(_, says)| !BUT.iter().any(|(it, _)| if it.len() < 26 { says == it } else { says.contains(it) }));
    let found = all.filter_map(|(at, says)| {
        let word = NEVER.iter().find(|word| has(&says, word))?;
        Some(format!("{name}:{at}: \"{word}\" in \"{says}\""))
    });
    found.collect()
}

#[test]
fn what_a_person_reads_has_none_of_the_words_that_only_nova_used() {
    let planted = "fn a() { say(\"Nova cannot open it\"); } // \"cannot\"\n#[cfg(test)]\nmod tests { fn b() { c(\"It cannot\") } }\n\
        fn d<'a>() { e('\"', \"The talk is open\", \"talk-row\", \"Go on\", r#\"Nobody is \"here\"\"#) }";
    assert_eq!(
        wrong("x", planted),
        [
            "x:1: \"cannot\" in \"Nova cannot open it\"",
            "x:4: \"talk\" in \"The talk is open\"",
            "x:4: \"nobody\" in \"Nobody is \"here\"\"",
        ]
    );
    let mut all = vec![];
    for of in [
        "window/src",
        "crates/nova-desk/src",
        "crates/nova-setup/src",
        "crates/nova-call/src",
        "crates/nova-server/src",
        "crates/nova-keys/src",
        "crates/nova-road/web",
    ] {
        files(&top().join(of), &mut all);
    }
    assert!(all.len() > 200, "they were found: {}", all.len());
    let all: Vec<_> = all.into_iter().map(|it| (fs::read_to_string(&it).expect("a source"), it)).collect();
    let tests: Vec<_> = all.iter().flat_map(|(code, it)| only_tests(it, code)).collect();
    let mut found = vec![];
    for (code, it) in all.iter().filter(|(_, it)| !tests.iter().any(|of| it.starts_with(of))) {
        let name = it.strip_prefix(top()).expect("below it").to_string_lossy().replace('\\', "/");
        if !NOT_FOR_A_PERSON.contains(&&*name) {
            found.extend(wrong(&name, code));
        }
    }
    assert!(found.is_empty(), "say it as in docs/words.md:\n{}", found.join("\n"));
}
