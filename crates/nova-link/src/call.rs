//! A tool call as a person reads it: a line, a target and what came of it.
use nova_model::{FileDiff, Kind, Line, Side};
use serde_json::Value;

/// The longest line a call or a title takes.
const LINE: usize = 160;
const TITLE: usize = 90;
const RESULT: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: Option<String>,
    kind: String,
    label: String,
    target: String,
    /// It is a question to the person.
    asks: bool,
    pub state: State,
    pub diff: Option<FileDiff>,
    at_ms: i64,
    took_ms: Option<u64>,
    /// What came of it, in a few words.
    end: String,
}

/// The engine names a call in the past tense; while it runs it reads as happening.
const NOW: &[(&str, &str)] = &[
    ("Asked", "Asking"),
    ("Browsed", "Browsing"),
    ("Called", "Calling"),
    ("Checked", "Checking"),
    ("Created", "Creating"),
    ("Delegated", "Delegating"),
    ("Deleted", "Deleting"),
    ("Edited", "Editing"),
    ("Explored", "Exploring"),
    ("Fetched", "Fetching"),
    ("Found", "Finding"),
    ("Listed", "Listing"),
    ("Looked", "Looking"),
    ("Moved", "Moving"),
    ("Opened", "Opening"),
    ("Ran", "Running"),
    ("Read", "Reading"),
    ("Renamed", "Renaming"),
    ("Searched", "Searching"),
    ("Sent", "Sending"),
    ("Started", "Starting"),
    ("Updated", "Updating"),
    ("Used", "Using"),
    ("Viewed", "Viewing"),
    ("Waited", "Waiting"),
    ("Wrote", "Writing"),
];

/// What the engine calls a tool that waits for the person's answer.
const ASKS: &[&str] = &[
    "Asked",
    "Asked the person",
    "Asked to approve",
    "Asked to sign in",
];

impl Call {
    /// A `step` event of `at_ms`. `folder` is the session's own, left out of the paths in it.
    pub fn read(step: &Value, folder: &str, at_ms: i64) -> Call {
        let text = |k: &str| step[k].as_str().unwrap_or_default().to_owned();
        let state = match step["status"].as_str() {
            Some("running") => State::Running,
            Some("failed") => State::Failed,
            _ => State::Done,
        };
        let target = below(&text("target"), folder);
        let diff = step["patch"]
            .as_str()
            .filter(|_| state != State::Failed)
            .map(|patch| FileDiff {
                path: target.clone(),
                added: count(&step["added"]),
                removed: count(&step["removed"]),
                lines: lines(patch),
            });
        let took_ms = step["duration_ms"].as_u64();
        let result = step["result"].as_str().unwrap_or_default();
        let tests = result.ends_with(" passed") || result.ends_with(" failed");
        let changed = step["added"].is_u64() || step["removed"].is_u64();
        let end = match (state, step["detail"].as_str(), step["exit_code"].as_i64()) {
            (State::Running, ..) => String::new(),
            // How the tests went says more than that the command failed.
            (State::Failed, ..) if tests => result.into(),
            (State::Failed, Some(why), _) => cut(why.lines().next().unwrap_or(""), RESULT),
            (_, _, Some(code)) if code != 0 => format!("exit {code}"),
            (State::Done, ..) if changed => {
                format!("+{} -{}", count(&step["added"]), count(&step["removed"]))
            }
            _ => cut(result, RESULT),
        };
        Call {
            // Heard only at its end, it began that much earlier.
            at_ms: at_ms - took_ms.map_or(0, |ms| ms as i64),
            took_ms: took_ms.filter(|_| state != State::Running),
            end,
            id: step["id"].as_str().map(str::to_owned),
            kind: text("kind"),
            // A connector's own tool may be called "ask" too, and it says whose it is.
            asks: step["kind"] == "tool"
                && ASKS.contains(&text("label").as_str())
                && matches!(
                    step["tool"]["server"].as_str(),
                    None | Some("seq" | "sequence")
                ),
            label: text("label"),
            target,
            state,
            diff,
        }
    }

    /// Whether `next` is news about this same call.
    pub fn same(&self, next: &Call) -> bool {
        match (&self.id, &next.id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => {
                self.state == State::Running
                    && (&self.label, &self.target) == (&next.label, &next.target)
            }
            _ => false,
        }
    }

    /// Takes the news of this same call at `at_ms`.
    pub fn update(&mut self, mut next: Call, at_ms: i64) {
        if next.state == State::Running && self.state != State::Running {
            return;
        }
        if self.state == State::Running && next.state != State::Running {
            next.took_ms = next.took_ms.filter(|ms| *ms > 0);
            next.took_ms = next.took_ms.or(u64::try_from(at_ms - self.at_ms).ok());
        }
        next.at_ms = self.at_ms;
        let diff = self.diff.take().filter(|_| next.state != State::Failed);
        next.diff = next.diff.or(diff);
        *self = next;
    }

    pub fn kind(&self) -> Kind {
        match self.kind.as_str() {
            "think" => Kind::Think,
            "read" | "search" | "web" => Kind::Read,
            "edit" => Kind::Edit,
            _ if self.asks => Kind::Ask,
            _ => Kind::Run,
        }
    }

    /// `over_ms`: when its turn ended, for a call whose own end was never heard.
    pub fn shown(&self, over_ms: Option<i64>) -> nova_model::Call {
        let target = match self.target() {
            "" => &self.label,
            target => target,
        };
        let since = |over: i64| u64::try_from(over - self.at_ms).unwrap_or(0);
        nova_model::Call {
            kind: self.kind(),
            target: cut(target, LINE),
            result: self.end.clone(),
            at_ms: self.at_ms,
            took_ms: match self.state {
                State::Running => over_ms.map(since),
                _ => self.took_ms,
            },
            running: self.state == State::Running && over_ms.is_none(),
            failed: self.state == State::Failed,
        }
    }

    /// "Ran npm test".
    pub fn said(&self) -> String {
        let line = self.line(&self.label);
        if self.state == State::Failed {
            return line + ", failed";
        }
        line
    }

    /// "Running npm test".
    pub fn doing(&self) -> String {
        let (word, rest) = self.label.split_once(' ').unwrap_or((&self.label, ""));
        match NOW.iter().find(|(past, _)| *past == word) {
            Some((_, now)) => self.line(format!("{now} {rest}").trim_end()),
            None => self.line(&self.label),
        }
    }

    fn line(&self, label: &str) -> String {
        cut(format!("{label} {}", self.target()).trim(), LINE)
    }

    fn target(&self) -> &str {
        let target = match self.kind.as_str() {
            "term" => bare(&self.target),
            _ => &self.target,
        };
        target.trim().lines().next().unwrap_or("")
    }
}

/// What a run of calls did: "Read 4 files, ran 2 commands".
pub fn tally(calls: &[&Call]) -> String {
    let count = |kinds: &[&str]| {
        (calls.iter())
            .filter(|c| kinds.contains(&c.kind.as_str()))
            .count()
    };
    let some = |n: usize, verb: &str, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("{verb} 1 {one}")),
        n => Some(format!("{verb} {n} {many}")),
    };
    let known = ["read", "search", "edit", "term", "web"];
    let asked = calls.iter().filter(|c| c.asks).count();
    let parts: Vec<String> = [
        some(count(&["read"]), "read", "file", "files"),
        some(count(&["search"]), "searched", "time", "times"),
        some(count(&["edit"]), "edited", "file", "files"),
        some(count(&["term"]), "ran", "command", "commands"),
        some(count(&["web"]), "browsed", "page", "pages"),
        some(calls.len() - count(&known) - asked, "used", "tool", "tools"),
        some(asked, "asked", "question", "questions"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let line = parts.join(", ");
    let mut chars = line.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => line,
    }
}

/// The first sentence of a thought, as its title.
pub fn title(text: &str) -> String {
    let marks: &[char] = &['#', '*', '_', '`', '>', '-', ' '];
    let line = (text.lines())
        .map(|l| l.trim_matches(marks))
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let end = [". ", "? ", "! "]
        .iter()
        .filter_map(|stop| line.find(stop))
        .min()
        .unwrap_or(line.len());
    let line = line[..end].trim_end_matches(['.', ':', ',', ';']);
    cut(&line.replace("**", "").replace('`', ""), TITLE)
}

/// At most `most` characters, cut between words.
fn cut(line: &str, most: usize) -> String {
    let Some((end, _)) = line.char_indices().nth(most) else {
        return line.to_owned();
    };
    let end = line[..end].rfind(' ').unwrap_or(end);
    format!("{}\u{2026}", line[..end].trim_end())
}

/// A path below `folder`, with `/` between names. Anything else is as it was.
fn below(target: &str, folder: &str) -> String {
    let folder = folder.trim_end_matches(['/', '\\']);
    match target.strip_prefix(folder).filter(|_| !folder.is_empty()) {
        Some(rest) if rest.starts_with(['/', '\\']) => rest[1..].replace('\\', "/"),
        _ => target.to_owned(),
    }
}

/// A command without the shell an agent wraps it in.
fn bare(command: &str) -> &str {
    let command = command.trim();
    let Some((shell, rest)) = command.split_once(' ') else {
        return command;
    };
    let shell = shell.rsplit(['/', '\\']).next().unwrap_or(shell);
    let shell = shell.trim_end_matches(".exe");
    let flags: &[&str] = match shell {
        "sh" | "bash" | "zsh" => &["-lc ", "-c "],
        "powershell" | "pwsh" => &["-NoProfile -Command ", "-Command "],
        _ => return command,
    };
    let Some(inner) = flags.iter().find_map(|f| rest.trim_start().strip_prefix(f)) else {
        return command;
    };
    let inner = inner.trim();
    ['"', '\'']
        .iter()
        .find_map(|q| inner.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(inner)
}

pub fn count(n: &Value) -> u32 {
    u32::try_from(n.as_u64().unwrap_or(0)).unwrap_or(u32::MAX)
}

/// A patch's lines. They have numbers only where its `@@` headers say so.
pub fn lines(patch: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut at: Option<(u32, u32)> = None;
    for raw in patch.lines() {
        if raw.starts_with("@@") {
            at = hunk(raw);
            if !out.is_empty() {
                out.push(Line {
                    number: None,
                    side: Side::Same,
                    text: "\u{2026}".into(),
                });
            }
            continue;
        }
        if raw.starts_with("\\ ") {
            continue; // "No newline at end of file" is Git's word, not the file's.
        }
        let (side, text) = match raw.split_at_checked(1) {
            Some(("+", text)) => (Side::Added, text),
            Some(("-", text)) => (Side::Removed, text),
            Some((" ", text)) => (Side::Same, text),
            _ => (Side::Same, raw),
        };
        let number = at.as_mut().map(|(old, new)| {
            let now = if side == Side::Removed { *old } else { *new };
            *old += u32::from(side != Side::Added);
            *new += u32::from(side != Side::Removed);
            now
        });
        out.push(Line {
            number,
            side,
            text: text.to_owned(),
        });
    }
    out
}

/// The first old and new line of `@@ -a,b +c,d @@`.
fn hunk(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split(' ').skip(1);
    let mut first = |sign: char| {
        let part = parts.next()?.strip_prefix(sign)?;
        part.split(',').next()?.parse().ok()
    };
    Some((first('-')?, first('+')?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(kind: &str, label: &str, target: &str, status: &str) -> Call {
        let step = json!({"kind":kind,"label":label,"target":target,"status":status});
        Call::read(&step, "C:\\work\\studio", 0)
    }

    #[test]
    fn a_call_reads_as_done_or_as_happening() {
        let read = call("read", "Read", "C:\\work\\studio\\src\\lib.rs", "running");
        assert_eq!(read.doing(), "Reading src/lib.rs");
        assert_eq!(read.said(), "Read src/lib.rs");
        let near = call("read", "Read", "C:\\work\\studio-two\\a.rs", "done");
        assert_eq!(near.said(), "Read C:\\work\\studio-two\\a.rs");
        let run = call("term", "Ran", "/bin/zsh -lc 'npm test'", "failed");
        assert_eq!(run.said(), "Ran npm test, failed");
        assert_eq!(call("tool", "Lookup", "x", "running").doing(), "Lookup x");
    }

    #[test]
    fn a_call_says_its_kind_what_came_of_it_and_how_long_it_took() {
        let read = |step: Value| Call::read(&step, "/s", 5000).shown(None);
        let edit = read(
            json!({"kind":"edit","label":"Edited","target":"/s/a.rs","status":"done",
            "added":9,"removed":8,"duration_ms":40}),
        );
        assert_eq!((edit.kind, edit.target.as_str()), (Kind::Edit, "a.rs"));
        assert_eq!(edit.result, "+9 -8");
        assert_eq!((edit.at_ms, edit.took_ms), (4960, Some(40)));
        let failed = read(
            json!({"kind":"tool","label":"Called","target":"","status":"failed",
            "detail":"No such page\nmore"}),
        );
        assert_eq!((failed.kind, failed.failed), (Kind::Run, true));
        assert_eq!(
            (failed.target.as_str(), failed.result.as_str()),
            ("Called", "No such page")
        );
        for (kind, want) in [
            ("search", Kind::Read),
            ("web", Kind::Read),
            ("new", Kind::Run),
        ] {
            assert_eq!(read(json!({"kind":kind})).kind, want);
        }

        let untimed = read(json!({"kind":"term","label":"Ran","target":"ls","status":"done"}));
        assert_eq!((untimed.took_ms, untimed.running), (None, false));
        let mut run = call("term", "Ran", "npm test", "running");
        assert!(run.shown(None).running && !run.shown(Some(900)).running);
        assert_eq!(run.shown(None).took_ms, None);
        assert_eq!(run.shown(Some(900)).took_ms, Some(900), "its turn is over");
        let mut end = call("term", "Ran", "npm test", "failed");
        end.end = "exit 1".into();
        run.update(end, 1200);
        let got = run.shown(None);
        assert_eq!(
            (got.at_ms, got.took_ms, got.result.as_str()),
            (0, Some(1200), "exit 1")
        );
        let tests = read(
            json!({"kind":"term","label":"Ran","target":"npm test","status":"failed",
            "exit_code":1,"detail":"exit 1","result":"2 failed, 46 passed"}),
        );
        assert_eq!(tests.result, "2 failed, 46 passed");
        let build = read(
            json!({"kind":"term","label":"Ran","target":"make","status":"failed",
            "exit_code":2,"detail":"exit 2","result":"14 lines"}),
        );
        assert_eq!(build.result, "exit 2");
    }

    #[test]
    fn a_question_to_the_person_is_an_ask() {
        let own = call("tool", "Asked", "Which runtime?", "running");
        let seq = call("tool", "Asked the person", "Ship?", "done");
        let mut far =
            json!({"type":"step","kind":"tool","label":"Asked","target":"","status":"done"});
        far["tool"] = json!({"server":"wiki","tool":"ask"});
        let far = Call::read(&far, "", 0);
        assert_eq!(
            [&own, &seq, &far].map(Call::kind),
            [Kind::Ask, Kind::Ask, Kind::Run]
        );
        assert_eq!(own.doing(), "Asking Which runtime?");
        assert_eq!(tally(&[&own, &seq, &far]), "Used 1 tool, asked 2 questions");
    }

    #[test]
    fn many_calls_are_counted() {
        let calls = [
            call("read", "Read", "a", "done"),
            call("read", "Read", "b", "done"),
            call("term", "Ran", "ls", "done"),
            call("computer", "Clicked", "", "done"),
        ];
        let calls: Vec<_> = calls.iter().collect();
        assert_eq!(tally(&calls), "Read 2 files, ran 1 command, used 1 tool");
    }

    #[test]
    fn a_title_is_the_first_sentence() {
        assert_eq!(
            title("**Checking the parser**\n\nIt may"),
            "Checking the parser"
        );
        assert_eq!(
            title("Let me look first. Then I go on."),
            "Let me look first"
        );
        assert_eq!(
            title("Found it: the parser drops the last row. I fix that."),
            "Found it: the parser drops the last row"
        );
        assert_eq!(title("Now I run the tests:\n"), "Now I run the tests");
        assert_eq!(title("  \n"), "");
        let long = title(&"word ".repeat(60));
        assert!(long.ends_with("word\u{2026}") && long.chars().count() <= TITLE + 1);
    }

    #[test]
    fn a_patch_with_headers_has_line_numbers() {
        let got = lines("@@ -3,2 +3,3 @@ fn a\n one\n-two\n+2\n+three\n@@ -9 +10 @@\n-x\n");
        let at: Vec<_> = got.iter().map(|l| (l.number, l.side)).collect();
        use Side::*;
        assert_eq!(
            at,
            [
                (Some(3), Same),
                (Some(4), Removed),
                (Some(4), Added),
                (Some(5), Added),
                (None, Same),
                (Some(9), Removed),
            ]
        );
        assert!(lines(" a\n+b\n").iter().all(|l| l.number.is_none()));
    }
}
