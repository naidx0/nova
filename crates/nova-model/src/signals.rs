//! What an agent writes for the app of its own maker: `::git-push{branch="main"}` on a line of its own, or
//! `:codex-followup[Print it]{prompt="Print the letter."}` within a sentence. Codex reads them as its open source does
//! (`codex-rs/tui/src/assistant_directives.rs`): one to three colons, a name, words in brackets, and values.

use std::borrow::Cow;

/// The file an agent names in a sentence. How a link to it is made is in `nova_desk::words`.
pub const FILE: &str = "codex-file-citation";
const NEXT: &str = "codex-followup";
const COMMENT: &str = "code-comment";

#[derive(Debug, PartialEq, Eq)]
pub struct Signal<'a> {
    pub name: &'a str,
    words: &'a str,
    values: Vec<(&'a str, String)>,
}

/// What it means here.
#[derive(Debug, PartialEq, Eq)]
pub enum Means<'a> {
    /// It was done: said in a few words, with the address it leads to.
    Did {
        says: String,
        to: Option<&'a str>,
    },
    /// Something was looked at, in a browser or another program.
    Saw(&'a str),
    /// What the person could say next.
    Next {
        says: &'a str,
        whole: &'a str,
    },
    /// About a place in a file.
    Comment {
        title: &'a str,
        says: &'a str,
        file: &'a str,
        line: Option<u32>,
    },
    /// It is one that has words, and they are missing. What one can say of it all the same.
    Lacks(&'static str),
    Nothing,
}

/// What an agent says of itself. Nova saw nothing of it, and says so.
pub fn its_word(says: &str) -> String {
    format!("It says: {says}")
}

impl Signal<'_> {
    fn value(&self, name: &str) -> &str {
        self.values.iter().find(|it| it.0 == name).map_or("", |it| it.1.trim())
    }

    pub fn means(&self) -> Means<'_> {
        let did = |says: String| Means::Did { says, to: None };
        let branch = self.value("branch");
        let with = |begins: &str, else_: &str| {
            if branch.is_empty() { else_.to_owned() } else { format!("{begins} {branch}") }
        };
        match self.name {
            "git-stage" => did("Staged the changes".into()),
            "git-commit" => did("Committed the changes".into()),
            "git-create-branch" => did(with("Made the branch", "Made a branch")),
            "git-push" => did(with("Pushed", "Pushed the changes")),
            "git-create-pr" => {
                let draft = if self.value("isDraft") == "true" { "draft " } else { "" };
                let to = Some(self.value("url")).filter(|it| it.starts_with("https://"));
                Means::Did { says: format!("Opened a {draft}pull request"), to }
            }
            NEXT => match (self.words.trim(), self.value("prompt")) {
                (_, "") => Means::Lacks("It offered a next step without words"),
                ("", whole) => Means::Next { says: whole, whole },
                (says, whole) => Means::Next { says, whole },
            },
            COMMENT if !self.value("body").is_empty() || !self.value("title").is_empty() => Means::Comment {
                title: self.value("title"),
                says: self.value("body"),
                file: self.value("file"),
                line: self.value("start").parse().ok(),
            },
            COMMENT => Means::Lacks("It left a comment without words"),
            _ => match ["title", "display_name"].map(|it| self.value(it)) {
                ["", ""] => match self.name {
                    "browser-complete" => Means::Lacks("It looked at something and does not say what"),
                    "artifact-template" => Means::Lacks("It took a template and does not say which"),
                    "inbox-item" => Means::Lacks("It left a note without words"),
                    name if name.starts_with("git-") => Means::Lacks("It did something with Git and does not say what"),
                    _ => Means::Nothing,
                },
                ["", title] | [title, _] => Means::Saw(title),
            },
        }
    }

    /// Where nothing is drawn and nothing can be pressed: a line of a list, a notice, a name.
    fn plain(&self) -> String {
        match self.means() {
            _ if self.name == FILE => {
                let path = self.value("path");
                path.rsplit(['/', '\\']).next().unwrap_or(path).into()
            }
            Means::Did { says, .. } => its_word(&says),
            Means::Saw(title) => its_word(title),
            Means::Lacks(says) => says.into(),
            Means::Comment { title: "", says, .. } => says.into(),
            Means::Comment { title, .. } => title.into(),
            Means::Next { .. } | Means::Nothing => String::new(),
        }
    }
}

/// Those that mean something to us. Any other needs a value, or `::before{}` would be one.
fn is_known(name: &str) -> bool {
    name.starts_with("git-")
        || [FILE, NEXT, COMMENT, "artifact-template", "browser-complete", "archive", "inbox-item"].contains(&name)
}

enum Read<'a> {
    /// And how many letters it has.
    Whole(Signal<'a>, usize),
    /// The words end before it does. Whether it can be nothing else any more.
    Open(bool),
    No,
}

/// Reads one from its first colon on. It ends within its line.
fn read(text: &str) -> Read<'_> {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let rest = text.trim_start_matches(':');
    let colons = text.len() - rest.len();
    let (name, mut rest) = rest.split_at(rest.find(|c| !is_name(c)).unwrap_or(rest.len()));
    if colons > 3 || name.starts_with(|c: char| !c.is_ascii_alphabetic()) {
        return Read::No;
    }
    if rest.is_empty() {
        return Read::Open(false);
    }
    let known = is_known(name);
    let sure = known && name != FILE;
    let mut words = "";
    if let Some(inside) = rest.strip_prefix('[') {
        let (mut open, mut skips) = (1, false);
        let end = inside.char_indices().find(|(_, c)| {
            if std::mem::take(&mut skips) {
                return false;
            }
            match c {
                '\\' => skips = true,
                '[' => open += 1,
                ']' => open -= 1,
                _ => {}
            }
            open == 0
        });
        let Some((end, _)) = end else { return Read::Open(sure) };
        (words, rest) = (&inside[..end], &inside[end + 1..]);
        if rest.is_empty() {
            return Read::Open(sure);
        }
    } else if colons == 1 && !known {
        return Read::No;
    }
    let Some(mut rest) = rest.strip_prefix('{') else { return Read::No };
    let mut values: Vec<(&str, String)> = vec![];
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        if let Some(after) = rest.strip_prefix('}') {
            if values.is_empty() && !known {
                return Read::No;
            }
            return Read::Whole(Signal { name, words, values }, text.len() - after.len());
        }
        let (key, after) = rest.split_at(rest.find(|c| !is_name(c)).unwrap_or(rest.len()));
        let after = after.trim_start_matches([' ', '\t']);
        if after.is_empty() {
            return Read::Open(sure);
        }
        let Some(after) = after.strip_prefix('=').filter(|_| !key.is_empty()) else { return Read::No };
        let after = after.trim_start_matches([' ', '\t']);
        let Some(first) = after.chars().next() else { return Read::Open(sure) };
        let value = if let quote @ ('"' | '\'') = first {
            // A folder on Windows can end with a stroke, which is no mark in what git did.
            let marks = !name.starts_with("git-");
            let (inside, mut value, mut skips, mut end) = (&after[1..], String::new(), false, None);
            for (at, c) in inside.char_indices() {
                if skips {
                    skips = false;
                    if c != quote {
                        value.push('\\');
                    }
                } else if c == '\\' && marks {
                    skips = true;
                    continue;
                } else if c == quote {
                    end = Some(at);
                    break;
                }
                value.push(c);
            }
            let Some(end) = end else { return Read::Open(sure) };
            rest = &inside[end + 1..];
            value
        } else {
            let end = after.find([' ', '\t', '}']);
            let Some(end) = end else { return Read::Open(sure) };
            if end == 0 {
                return Read::No;
            }
            rest = &after[end..];
            after[..end].into()
        };
        values.push((key, value));
    }
}

/// One line that is no code. `last`: nothing is behind it, not even its end. `says`: what stands in the place of one. Whether
/// the line stops before one that is not whole yet.
fn line<'a>(line: &'a str, last: bool, live: bool, says: &impl Fn(&Signal) -> Option<String>) -> (Cow<'a, str>, bool) {
    if !line.contains(':') {
        return (Cow::Borrowed(line), false);
    }
    let begins = line.len() - line.trim_start_matches([' ', '\t', '>', '-', '*', '+']).len();
    let (mut out, mut done, mut at) = (String::new(), 0, begins);
    // Whether only others stood before it in its line, and how many ticks began the code we are in.
    let (mut fresh, mut code) = (true, 0);
    while let Some(c) = line[at..].chars().next() {
        if c == '`' {
            let ticks = line[at..].bytes().take_while(|b| *b == b'`').count();
            code = if code == 0 {
                ticks
            } else if code == ticks {
                0
            } else {
                code
            };
            (at, fresh) = (at + ticks, false);
            continue;
        }
        if c == '\\' && code == 0 {
            let colons = line[at + 1..].bytes().take_while(|b| *b == b':').count();
            at += 1 + colons.max(line[at + 1..].chars().next().map_or(0, char::len_utf8));
            fresh = false;
            continue;
        }
        if c != ':' || code > 0 {
            fresh &= c.is_whitespace();
            at += c.len_utf8();
            continue;
        }
        let colons = line[at..].bytes().take_while(|b| *b == b':').count();
        let alone = !line[..at].ends_with(char::is_alphanumeric);
        let may = alone && (colons == 1 || fresh || line[at + colons..].starts_with("git-"));
        match read(&line[at..]) {
            Read::Whole(signal, long) if may => {
                if let Some(says) = says(&signal) {
                    out += &line[done..at];
                    out += &says;
                    done = at + long;
                }
                at += long;
            }
            Read::Open(sure) if may && last && (live || sure) => {
                return (Cow::Owned(out + &line[done..at]), true);
            }
            _ => (at, fresh) = (at + colons, false),
        }
    }
    if done == 0 { (Cow::Borrowed(line), false) } else { (Cow::Owned(out + &line[done..]), false) }
}

/// The words with `says` in the place of each. `None` leaves one as it is. While more comes (`live`) nothing is seen of one
/// that is not whole. Code stays what it is.
pub fn out(text: &str, live: bool, says: impl Fn(&Signal) -> Option<String>) -> Cow<'_, str> {
    if !text.contains("::")
        && !text.contains("]{")
        && !text.contains(":codex-")
        && !text.rsplit('\n').next().is_some_and(|it| it.contains(':'))
    {
        return Cow::Borrowed(text);
    }
    let (mut out, mut done, mut at, mut fence) = (String::new(), 0, 0, None);
    for whole in text.split_inclusive('\n') {
        let (from, words) = (at, whole.trim_end_matches(['\n', '\r']));
        at += whole.len();
        let mark = ["```", "~~~"].into_iter().find(|it| words.trim_start().starts_with(it));
        if mark.is_some() && (fence.is_none() || fence == mark) {
            fence = if fence.is_none() { mark } else { None };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let (new, stops) = line(words, !whole.ends_with('\n'), live, &says);
        if stops || matches!(new, Cow::Owned(_)) {
            out += &text[done..from];
            // The point of a list says nothing by itself.
            if new.contains(|c: char| !" \t>-*+".contains(c)) {
                out += &new;
            }
            done = from + words.len();
        }
    }
    if done == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[done..]) }
}

/// One line without marks, for a list or a notice.
pub(crate) fn plain(text: &str) -> Cow<'_, str> {
    line(text, true, false, &|it| Some(it.plain())).0
}

/// Of these words nothing is seen.
pub fn is_silent(text: &str, live: bool) -> bool {
    let text = text.trim_start();
    text.is_empty()
        || text.starts_with(':')
            && out(text, live, |it| {
                Some(if it.name != FILE && it.means() == Means::Nothing { String::new() } else { "x".into() })
            })
            .trim()
            .is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(text: &str) -> String {
        out(text, false, |it| Some(format!("<{}>", it.plain()))).into_owned()
    }

    #[test]
    fn what_an_agent_signals_to_its_makers_app_is_read_as_what_it_means() {
        for (written, is) in [
            (r#"::browser-complete{title="Checked the shop in Finder"}"#, "<It says: Checked the shop in Finder>"),
            (
                r#"::git-stage{cwd="C:\work\"} ::git-push{cwd="/work" branch="feat/x"}"#,
                "<It says: Staged the changes> <It says: Pushed feat/x>",
            ),
            (r#"Done. ::git-commit{cwd="/work"}"#, "Done. <It says: Committed the changes>"),
            (
                r#"::git-create-pr{cwd="/w" branch="b" url="https://a.test/1" isDraft=true}"#,
                "<It says: Opened a draft pull request>",
            ),
            (
                r#"- ::code-comment{title="Never ends" body="Keep \"x}\" as it is." file="src/a.ts" start=4}"#,
                "- <Never ends>",
            ),
            (r#"Or :codex-followup[Print [it]]{prompt="Print the letter."} now"#, "Or <> now"),
            (r#"See :codex-file-citation{path="/work/May total.xlsx"}."#, "See <May total.xlsx>."),
            (r#"::something-new{title='Two left' n=2}"#, "<It says: Two left>"),
            (r#"::something-new{n=2}"#, "<>"),
            (r#":new-one[These words]{a="b"}"#, "<>"),
            ("::archive{}", "<>"),
            // One that has words and came without them is not taken out in silence.
            ("::browser-complete{}", "<It looked at something and does not say what>"),
            (r#"::code-comment{file="src/a.ts"}"#, "<It left a comment without words>"),
            (r#":codex-followup[Print it]{prompt=" "}"#, "<It offered a next step without words>"),
            ("::git-new{n=1}", "<It did something with Git and does not say what>"),
        ] {
            assert_eq!(says(written), is, "{written}");
            assert_eq!(says(&format!("One\n{written}\nTwo")), format!("One\n{is}\nTwo"));
        }
    }

    #[test]
    fn what_only_looks_like_one_stays_as_it_is() {
        for text in [
            "use std::fs{File, Dir}",
            "std::fs::read{path=\"a\"}",
            "::before{content: \"x\"}",
            "::before{}",
            "::fs::read",
            "Note: this{a=1}",
            "At 10:30 and :smile: and a::b{c=\"d\"}",
            "In a sentence ::other{title=\"x\"} it stays",
            "`::browser-complete{title=\"x\"}`",
            "\\::browser-complete{title=\"x\"}",
            "```md\n::browser-complete{title=\"x\"}\n```",
            "~~~\n```\n::browser-complete{title=\"x\"}\n~~~",
            ":::cards\n:::card Fly\n- **Price** 7\n:::\n:::",
            "::::browser-complete{title=\"x\"}",
            "::browser-complete{title=\"x\"\nNext",
            "::other{title",
            "Lasts:",
        ] {
            assert_eq!(says(text), text);
            assert!(matches!(out(text, false, |_| Some(String::new())), Cow::Borrowed(_)), "{text}: it was made anew");
        }
    }

    #[test]
    fn however_it_is_cut_nothing_of_it_is_seen_on_the_way() {
        for (before, signal) in [
            ("Good.\n\n", r#"::browser-complete{title="It's {open} [now]"}"#),
            ("Good.\n", r#"::unknown-one{title="A" b=2}"#),
            ("Take ", r#":codex-followup[Print `it`]{prompt="Print \"it\"."}"#),
            ("- ", r#"::code-comment{title="A" body="B" file="c.rs" start="1"}"#),
        ] {
            let all = format!("{before}{signal}");
            for (at, _) in signal.char_indices().skip(1) {
                let now = out(&all[..before.len() + at], true, |_| Some("<>".into()));
                assert_eq!(
                    now.trim_end_matches([' ', '-']),
                    before.trim_end_matches([' ', '-']),
                    "{signal} cut at {at}"
                );
            }
            assert_eq!(out(&all, true, |_| Some("<>".into())), format!("{before}<>"));
        }
        // What cannot become one any more is there at once.
        assert_eq!(out("a\n::fs::", true, |_| None), "a\n::fs::");
        assert_eq!(out("Good.\n::browser-complete{title=\"It", false, |_| None), "Good.\n", "it was stopped there");
    }

    #[test]
    fn words_of_which_nothing_is_seen_are_none() {
        for (text, silent) in [
            ("", true),
            (" \n", true),
            ("::archive{reason=\"over\"}\n", true),
            ("::browser-complete{title=\"A\"}", false),
            (":codex-file-citation{path=\"a.md\"}", false),
            ("::archive{}\nGood", false),
        ] {
            assert_eq!(is_silent(text, false), silent, "{text}");
        }
        assert!(is_silent("::brow", true) && !is_silent("::brow", false));
    }
}
