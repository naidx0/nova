//! What a command is for, where that is sure, and whether another one does the same. Nothing here runs anything: it reads the
//! words as a shell parts them, and of whatever it does not know it says that it does not.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum For {
    Tests,
    Build,
    Packages,
    Git,
    Search,
    Script,
    #[default]
    Other,
}

/// Whether tests run in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tests {
    /// Surely none.
    #[default]
    None,
    /// A script or a program that is not known: anything can run in it.
    Unknown,
    /// Its words name some. Which of them ran, and how they ended, its line does not say.
    Named,
    /// It runs tests, and whatever else it does is not what fails.
    Sure,
}

/// What stands before a part, in the way of its shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    /// `&&`, and the first.
    Well,
    /// `||`
    Wrong,
    /// `;` or a line of its own: whatever came of the one before.
    Any,
}

/// The words of each command that hands its output to the next.
type Pipe = Vec<Vec<String>>;

/// Only what comes there is read: nothing, or how it ended.
fn is_known_value(rest: &str) -> Option<usize> {
    ["?", "{PIPESTATUS[0]}"].iter().find(|it| rest.starts_with(**it)).map(|it| it.len())
}

/// A value that only the shell knows stands here. In "foo$" there is none.
fn is_value(rest: &str) -> bool {
    rest.starts_with(|c: char| c.is_alphanumeric() || "_{(@*#!-$'\"".contains(c))
}

/// The parts of a command as a shell reads them. Nothing: something else runs within it, a file is written, a part of it runs on
/// behind, a value comes from elsewhere, or a quote never ends. `plain`: as PowerShell and cmd do, for which "\\" is a letter like
/// any other and ends no quote.
fn parts_of(command: &str, plain: bool) -> Option<Vec<(After, Pipe)>> {
    let mut all: Vec<(After, Pipe)> = vec![(After::Well, vec![vec![]])];
    let (mut word, mut rest) = (None::<String>, command);
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if !matches!(c, ' ' | '\t' | '\r' | '\n' | ';' | '|' | '&' | '>') {
            if c == '#' && word.is_none() {
                rest = rest.find('\n').map_or("", |at| &rest[at..]);
                continue;
            }
            let into = |word: &mut Option<String>, it: &str| word.get_or_insert_default().push_str(it);
            match c {
                '\\' if !plain || rest.starts_with(['\n', '\r']) => {
                    let next = rest.chars().next()?;
                    rest = &rest[next.len_utf8()..];
                    if next != '\n' {
                        into(&mut word, next.encode_utf8(&mut [0; 4]));
                    }
                }
                '\'' => {
                    let (inside, after) = rest.split_once('\'')?;
                    into(&mut word, inside);
                    rest = after;
                }
                '"' => {
                    into(&mut word, "");
                    loop {
                        let c = rest.chars().next()?;
                        rest = &rest[c.len_utf8()..];
                        match c {
                            '"' => break,
                            '`' => return None,
                            '\\' if !plain && rest.starts_with(['$', '`', '"', '\\']) => {
                                into(&mut word, &rest[..1]);
                                rest = &rest[1..];
                            }
                            '$' if let Some(long) = is_known_value(rest) => {
                                into(&mut word, &rest[..long]);
                                rest = &rest[long..];
                            }
                            // Right before its end it is only itself.
                            '$' if !rest.starts_with('"') && is_value(rest) => return None,
                            _ => into(&mut word, c.encode_utf8(&mut [0; 4])),
                        }
                    }
                }
                '`' | '(' | ')' | '<' => return None,
                '$' if let Some(long) = is_known_value(rest) => {
                    into(&mut word, &rest[..long]);
                    rest = &rest[long..];
                }
                '$' if is_value(rest) => return None,
                _ => into(&mut word, c.encode_utf8(&mut [0; 4])),
            }
            continue;
        }
        if c == '>' {
            // "2>" is no word.
            word = word.filter(|it| it != "1" && it != "2");
            rest = rest.strip_prefix('>').unwrap_or(rest);
            let to = ["&1", "&2"].iter().find_map(|it| rest.strip_prefix(it));
            let to = to.or_else(|| {
                let to = rest.trim_start_matches([' ', '\t']);
                ["/dev/null", "$null"].iter().find_map(|it| to.strip_prefix(it))
            })?;
            if !to.is_empty() && !to.starts_with([' ', '\t', '\r', '\n', ';', '|', '&', '>']) {
                return None;
            }
            rest = to;
        }
        let pipe = &mut all.last_mut()?.1;
        pipe.last_mut()?.extend(word.take());
        let is_empty = pipe.last()?.is_empty();
        let next = |after| (after, vec![vec![]]);
        match c {
            '&' if rest.starts_with('&') => {
                rest = &rest[1..];
                all.push(next(After::Well));
            }
            '&' if rest.starts_with('>') => {}
            '&' => return None,
            '|' if rest.starts_with('|') => {
                rest = &rest[1..];
                all.push(next(After::Wrong));
            }
            '|' if is_empty || rest.starts_with('&') => return None,
            '|' => pipe.push(vec![]),
            // What is handed on, or goes on in any other way, can begin on the next line.
            '\n' if is_empty => {}
            ';' | '\n' => all.push(next(After::Any)),
            _ => {}
        }
    }
    all.last_mut()?.1.last_mut()?.extend(word);
    all.retain(|it| it.1.len() > 1 || !it.1[0].is_empty());
    let whole = all.iter().all(|it| it.1.iter().all(|it| !it.is_empty()));
    whole.then_some(all)
}

/// What a command takes that changes nothing of what it is for. All else is not known.
#[derive(Default)]
struct Takes {
    /// Flags that stand alone, or have their value behind "=".
    long: &'static [&'static str],
    /// Those with their value in the next word.
    with: &'static [&'static str],
    /// The same of one letter each, which can stand together. "#" is a number.
    short: &'static str,
    short_with: &'static str,
    /// They only change what is printed.
    says: &'static [&'static str],
    says_with: &'static [&'static str],
}

impl Takes {
    /// How many words this flag is. Nothing: it is not known.
    fn flag(&self, flag: &str) -> Option<usize> {
        let (name, value) = flag.split_once('=').map_or((flag, false), |it| (it.0, true));
        let has = |all: &[&str]| all.contains(&name);
        if value && (has(self.long) || has(self.with) || has(self.says) || has(self.says_with)) {
            return Some(1);
        }
        if has(self.with) || has(self.says_with) {
            return Some(2);
        }
        if has(self.long) || has(self.says) {
            return Some(1);
        }
        let letters = flag.strip_prefix('-').filter(|it| !it.starts_with('-'))?;
        for (at, c) in letters.char_indices() {
            if self.short_with.contains(c) {
                return Some(if at + c.len_utf8() == letters.len() { 2 } else { 1 });
            }
            if c.is_ascii_digit() && self.short.contains('#') {
                continue;
            }
            // A number can stand right behind the last of them: "-j4".
            let number = at > 0 && letters[at..].bytes().all(|b| b.is_ascii_digit());
            if number {
                return Some(1);
            }
            if c == '#' || !self.short.contains(c) {
                return None;
            }
        }
        Some(1)
    }

    /// Its words without the flags. Nothing: one of these is not known.
    fn words<'a>(&self, all: &'a [String]) -> Option<Vec<&'a str>> {
        let (mut words, mut at) = (vec![], 0);
        while let Some(it) = all.get(at) {
            if it == "--" {
                words.extend(all[at + 1..].iter().map(|it| &**it));
                break;
            }
            if it.len() > 1 && it.starts_with('-') {
                at += self.flag(it)?;
                continue;
            }
            words.push(&**it);
            at += 1;
        }
        (at <= all.len()).then_some(words)
    }

    /// How many words this is that only change what is printed, or 0.
    fn prints(&self, it: &str) -> usize {
        let (name, value) = it.split_once('=').map_or((it, false), |it| (it.0, true));
        match () {
            () if self.says.contains(&name) => 1,
            () if self.says_with.contains(&name) => 2 - usize::from(value),
            () => 0,
        }
    }
}

const NOTHING: Takes = Takes { long: &[], with: &[], short: "", short_with: "", says: &[], says_with: &[] };

const NPM: Takes = Takes {
    long: &[
        "--save-dev",
        "--save",
        "--save-exact",
        "--dev",
        "--global",
        "--frozen-lockfile",
        "--legacy-peer-deps",
        "--no-audit",
        "--no-fund",
        "--prefer-offline",
        "--workspaces",
    ],
    with: &["--workspace", "--prefix", "--filter"],
    short: "DEgr",
    short_with: "w",
    says: &["--silent", "--verbose", "-s", "--no-progress"],
    says_with: &["--loglevel"],
};
/// Of the programs that run the tests of a page or of node, whichever it is.
const JS_TESTS: Takes = Takes {
    long: &["--run", "--runInBand", "--bail", "--coverage", "--ci", "--headed", "--forceExit", "--exit"],
    with: &[
        "--testNamePattern",
        "--testPathPattern",
        "--grep",
        "--project",
        "--maxWorkers",
        "--workers",
        "--retries",
        "--config",
        "--timeout",
    ],
    short: "i",
    short_with: "tgc",
    says: &["--verbose", "--silent", "--color", "--no-color", "--colors"],
    says_with: &["--reporter", "--reporters"],
};
const CARGO: Takes = Takes {
    long: &[
        "--workspace",
        "--all",
        "--locked",
        "--offline",
        "--frozen",
        "--release",
        "--lib",
        "--bins",
        "--tests",
        "--all-targets",
        "--all-features",
        "--no-default-features",
        "--no-fail-fast",
        "--doc",
        "--keep-going",
    ],
    with: &[
        "--package",
        "--exclude",
        "--test",
        "--bin",
        "--example",
        "--features",
        "--target",
        "--target-dir",
        "--manifest-path",
        "--profile",
        "--jobs",
        "--filter-expr",
        "--test-threads",
        "--retries",
    ],
    short: "rvq",
    short_with: "pjFE",
    says: &["-v", "-vv", "--verbose", "-q", "--quiet", "--no-capture", "--nocapture"],
    says_with: &[
        "--color",
        "--message-format",
        "--status-level",
        "--final-status-level",
        "--success-output",
        "--failure-output",
    ],
};
/// Behind "--" of `cargo test`.
const CARGO_TESTS: Takes = Takes {
    long: &["--exact", "--ignored", "--include-ignored"],
    with: &["--skip", "--test-threads"],
    says: &["--nocapture", "--no-capture", "--show-output", "-q", "--quiet"],
    says_with: &["--color"],
    ..NOTHING
};
const GO: Takes = Takes {
    long: &["-race", "-short", "-failfast", "-cover", "-trimpath"],
    with: &["-run", "-count", "-timeout", "-tags", "-o", "-ldflags", "-p", "-parallel", "-skip"],
    says: &["-v", "-json"],
    ..NOTHING
};
const SWIFT: Takes = Takes {
    long: &["--parallel"],
    with: &["--filter", "--skip", "--configuration", "--package-path", "--product", "--target"],
    short_with: "c",
    says: &["-v", "--verbose", "-q", "--quiet"],
    ..NOTHING
};
const DOTNET: Takes = Takes {
    long: &["--no-restore", "--no-build"],
    with: &["--configuration", "--filter", "--framework"],
    short_with: "cf",
    says: &["--nologo"],
    says_with: &["--verbosity", "-v", "--logger"],
    ..NOTHING
};
/// `make`, `mvn` and `gradle`: another word is another thing to do.
const GOALS: Takes = Takes {
    long: &["--no-daemon"],
    with: &["-C", "--jobs"],
    short: "jkB",
    says: &["-s", "-q", "--silent", "--quiet", "--stacktrace", "--info", "--console"],
    ..NOTHING
};
const PYTEST: Takes = Takes {
    long: &["--lf", "--last-failed", "--ff", "--exitfirst", "--strict-markers"],
    with: &["--maxfail", "--ignore", "--rootdir", "--deselect"],
    short: "xvqsl",
    short_with: "kmnpc",
    says: &["-v", "-vv", "-vvv", "-q", "-s", "-l", "-ra", "-rA", "--verbose", "--quiet", "--showlocals", "--no-header"],
    says_with: &["--tb", "--color", "--durations", "--capture"],
};
const RUBY_TESTS: Takes = Takes {
    long: &["--fail-fast"],
    with: &["--example", "--tag", "--filter"],
    short_with: "e",
    says: &["--color", "--no-color", "--testdox"],
    says_with: &["--format", "-f"],
    ..NOTHING
};
const CTEST: Takes = Takes {
    with: &["--test-dir", "--parallel", "--build-config"],
    short: "j",
    short_with: "RCEL",
    says: &["--output-on-failure", "-V", "-VV", "--verbose", "-Q", "--quiet"],
    ..NOTHING
};
const XCODE: Takes = Takes {
    with: &["-scheme", "-project", "-workspace", "-configuration", "-destination", "-sdk", "-derivedDataPath", "-arch"],
    says: &["-quiet", "-verbose"],
    ..NOTHING
};
const VITE: Takes = Takes {
    with: &["--mode", "--config", "--outDir", "--base"],
    says: &["--debug"],
    says_with: &["--logLevel"],
    ..NOTHING
};
const DOCKER: Takes = Takes {
    long: &["--no-cache", "--pull", "--load"],
    with: &["--tag", "--file", "--build-arg", "--target", "--platform"],
    short_with: "tf",
    says: &["-q", "--quiet"],
    says_with: &["--progress"],
    ..NOTHING
};
const PACKAGES: Takes = Takes {
    long: &[
        "--upgrade",
        "--user",
        "--yes",
        "--cask",
        "--no-install-recommends",
        "--no-dev",
        "--dev",
        "--no-cache-dir",
        "--no-document",
    ],
    with: &["--requirement", "--editable", "--group", "--index-url"],
    short: "Uyqv",
    short_with: "re",
    says: &["-q", "-qq", "-v", "--quiet", "--verbose"],
    ..NOTHING
};
const SEARCH: Takes = Takes {
    long: &[
        "--files-with-matches",
        "--files-without-match",
        "--count",
        "--count-matches",
        "--hidden",
        "--no-ignore",
        "--ignore-case",
        "--smart-case",
        "--case-sensitive",
        "--line-number",
        "--no-line-number",
        "--fixed-strings",
        "--multiline",
        "--multiline-dotall",
        "--word-regexp",
        "--line-regexp",
        "--only-matching",
        "--recursive",
        "--extended-regexp",
        "--perl-regexp",
        "--pcre2",
        "--invert-match",
        "--no-messages",
        "--no-filename",
        "--with-filename",
        "--heading",
        "--no-heading",
        "--column",
        "--null",
        "--stats",
        "--json",
        "--trim",
        "--text",
        "--follow",
    ],
    with: &[
        "--glob",
        "--iglob",
        "--type",
        "--type-not",
        "--max-count",
        "--max-depth",
        "--max-columns",
        "--context",
        "--after-context",
        "--before-context",
        "--regexp",
        "--sort",
        "--include",
        "--exclude",
        "--exclude-dir",
        "--threads",
    ],
    short: "nilcvowEFsSuUHhLRrPpaxINqz0#",
    short_with: "ABCmegtTMj",
    says: &["--color", "--colour"],
    ..NOTHING
};
/// `rg -r` prints something else in the place of what it finds, and takes a word for that.
const NO_REPLACE: &str = "r";

const GIT_LOOKS: Takes = Takes {
    long: &[
        "--short",
        "--branch",
        "--porcelain",
        "--untracked-files",
        "--stat",
        "--shortstat",
        "--numstat",
        "--name-only",
        "--name-status",
        "--cached",
        "--staged",
        "--check",
        "--oneline",
        "--graph",
        "--all",
        "--decorate",
        "--patch",
        "--no-patch",
        "--word-diff",
        "--summary",
        "--abbrev-commit",
        "--abbrev-ref",
        "--first-parent",
        "--no-merges",
        "--merges",
        "--reverse",
        "--follow",
        "--pretty",
        "--format",
        "--diff-filter",
        "--ignore-all-space",
        "--no-ext-diff",
        "--exit-code",
        "--show-toplevel",
        "--verify",
        "--show-current",
    ],
    with: &["--since", "--until", "--author", "--grep", "--max-count", "--unified"],
    short: "pwbsu#",
    short_with: "nUSGL",
    says: &["--color", "--no-color"],
    ..NOTHING
};
const GIT_ADD: Takes = Takes { long: &["--all", "--update"], short: "Auv", says: &["-v", "--verbose"], ..NOTHING };
const GIT_COMMIT: Takes = Takes {
    long: &["--all", "--signoff", "--allow-empty"],
    with: &["--message", "--file", "--author"],
    short: "asqv",
    short_with: "mF",
    says: &["-q", "--quiet", "-v", "--verbose"],
    ..NOTHING
};
const GIT_SENDS: Takes = Takes {
    long: &["--set-upstream", "--rebase", "--no-rebase", "--ff-only", "--no-ff", "--no-edit", "--tags", "--all"],
    with: &["--depth"],
    short: "uqv",
    says: &["-q", "--quiet", "-v", "--verbose", "--progress", "--porcelain"],
    ..NOTHING
};

/// These values change nothing of what a command does, and the first of them only what it prints.
const PRINT_VALUES: [&str; 7] =
    ["FORCE_COLOR", "NO_COLOR", "CLICOLOR_FORCE", "CARGO_TERM_COLOR", "RUST_BACKTRACE", "RUST_LOG", "TERM"];
const VALUES: [&str; 5] = ["CI", "NODE_ENV", "TZ", "LANG", "LC_ALL"];

/// `uv run pytest`, `bundle exec rspec`.
const BEGINS: [(&str, &str); 6] =
    [("uv", "run"), ("poetry", "run"), ("pipenv", "run"), ("pdm", "run"), ("bundle", "exec"), ("pnpm", "exec")];
/// They stand in the folder of a project and are the program that they are called after.
const OF_THE_PROJECT: [(&str, &str); 2] = [("gradlew", "gradle"), ("mvnw", "mvn")];

/// The name of a value that is set there: `CI=1`.
fn value(word: &str) -> Option<&str> {
    let name = word.split_once('=')?.0;
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(name)
}

/// A command without what is only before it, and by what it is known. Nothing: a value before it can change what it does.
fn program(words: &[String]) -> Option<(&str, &[String])> {
    let mut words = words;
    loop {
        let first = words.first()?;
        match value(first) {
            Some(name) if PRINT_VALUES.contains(&name) || VALUES.contains(&name) => words = &words[1..],
            Some(_) => return None,
            None if ["env", "time", "bunx", "uvx"].contains(&&**first) => words = &words[1..],
            // They begin another program with the packages of the project.
            None if words.get(1).is_some_and(|it| BEGINS.contains(&(first, it))) => words = &words[2..],
            None if first == "npx" => {
                words = &words[1..];
                if words.first().is_some_and(|it| it == "-y" || it == "--yes") {
                    words = &words[1..];
                }
            }
            None => break,
        }
    }
    let (first, mut rest) = words.split_first()?;
    let (folder, mut name) = first.rsplit_once('/').unwrap_or(("bin", first));
    if let Some((_, own)) = OF_THE_PROJECT.iter().find(|it| it.0 == name) {
        return Some((own, rest));
    }
    // Anything can be called like one of these. Those that were installed lie in such a folder.
    if !["bin", ".bin"].contains(&folder.rsplit('/').next().unwrap_or_default()) {
        return None;
    }
    if ["python", "python3"].contains(&name)
        && let [m, module, more @ ..] = rest
        && m == "-m"
    {
        (name, rest) = (module, more);
    }
    Some((name, rest))
}

/// What it does, what it takes for that, and which of its words come behind those that say so.
struct Knows {
    what: For,
    takes: &'static Takes,
    /// What stands behind "--" is for another program, which takes these.
    behind: Option<&'static Takes>,
}

/// Names of what a project can run, where they say enough: `test:unit`, and not `test:reset-db`.
fn of_script(name: &str) -> For {
    let (first, more) = name.split_once([':', '.']).unwrap_or((name, ""));
    match first {
        "test" | "tests" if ["", "unit", "e2e", "integration", "ci", "all"].contains(&more) => For::Tests,
        "build" if ["", "prod", "production", "release", "all"].contains(&more) => For::Build,
        _ => For::Script,
    }
}

const fn knows(what: For, takes: &'static Takes) -> Knows {
    Knows { what, takes, behind: None }
}

/// Only what is known for sure. `rest`: the words behind the name.
fn of_program(name: &str, rest: &[String]) -> Option<Knows> {
    let sub = rest.first().map_or("", |it| &**it);
    // All words, with none of the flags among them.
    let words = |takes: &Takes, from: usize| takes.words(rest.get(from..)?);
    let none = |takes: &'static Takes, from: usize| words(takes, from).filter(Vec::is_empty).map(|_| takes);
    let any = |takes: &'static Takes, from: usize| words(takes, from).map(|_| takes);
    let some = |takes: &'static Takes, from: usize| words(takes, from).filter(|it| !it.is_empty()).map(|_| takes);
    Some(match (name, sub) {
        ("npm" | "pnpm" | "yarn" | "bun", _) => return of_npm(name, rest),
        ("cargo", _) => {
            let rest = if sub.starts_with('+') { &rest[1..] } else { rest };
            let (what, from) = match rest.first().map_or("", |it| &**it) {
                "test" => (For::Tests, 1),
                "nextest" if rest.get(1).is_some_and(|it| it == "run" || it == "r") => (For::Tests, 2),
                "build" => (For::Build, 1),
                _ => return None,
            };
            let at = rest.iter().position(|it| it == "--").unwrap_or(rest.len());
            let filters = CARGO.words(&rest[from..at])?;
            CARGO_TESTS.words(rest.get(at + 1..).unwrap_or_default())?;
            if what == For::Build && (!filters.is_empty() || at < rest.len()) {
                return None;
            }
            Knows { what, takes: &CARGO, behind: Some(&CARGO_TESTS) }
        }
        ("go", "test") => knows(For::Tests, any(&GO, 1)?),
        ("go", "build") => knows(For::Build, any(&GO, 1)?),
        ("swift", "test") => knows(For::Tests, none(&SWIFT, 1)?),
        ("swift", "build") => knows(For::Build, none(&SWIFT, 1)?),
        ("dotnet", "test") => knows(For::Tests, any(&DOTNET, 1)?),
        ("dotnet", "build") => knows(For::Build, any(&DOTNET, 1)?),
        ("make" | "mvn" | "gradle", "test") => knows(For::Tests, none(&GOALS, 1)?),
        ("make" | "gradle", "build") => knows(For::Build, none(&GOALS, 1)?),
        ("xcodebuild", _) => match words(&XCODE, 0)?[..] {
            [] | ["build"] => knows(For::Build, &XCODE),
            ["test"] => knows(For::Tests, &XCODE),
            _ => return None,
        },
        ("vite", "build") => knows(For::Build, any(&VITE, 1)?),
        ("docker", "build") => knows(For::Build, some(&DOCKER, 1)?),
        ("pytest", _) => knows(For::Tests, any(&PYTEST, 0)?),
        // "mocha init" makes a page.
        ("mocha", _) if words(&JS_TESTS, 0)?.first() == Some(&"init") => return None,
        ("jest" | "mocha", _) => knows(For::Tests, any(&JS_TESTS, 0)?),
        ("vitest", _) => {
            // "vitest list" only lists.
            let is_file = |it: &&str| it.contains(['.', '/']);
            let all = words(&JS_TESTS, 0)?;
            let runs = all.first().is_none_or(|it| *it == "run" || is_file(it));
            knows(For::Tests, runs.then_some(&JS_TESTS)?)
        }
        ("playwright", "test") => knows(For::Tests, any(&JS_TESTS, 1)?),
        ("rspec" | "phpunit", _) => knows(For::Tests, any(&RUBY_TESTS, 0)?),
        ("ctest", _) => knows(For::Tests, none(&CTEST, 0)?),
        ("pip" | "pip3" | "brew" | "apt" | "apt-get" | "gem", "install") | ("uv" | "poetry", "add") => {
            let takes = any(&PACKAGES, 1)?;
            // "pip install -r list.txt" has no other word.
            knows(For::Packages, (rest.len() > 1).then_some(takes)?)
        }
        ("composer", "install") => knows(For::Packages, none(&PACKAGES, 1)?),
        ("rg" | "grep" | "egrep" | "fgrep" | "ag", _) => {
            let replaces =
                |it: &String| name == "rg" && it.starts_with('-') && !it.starts_with("--") && it.contains(NO_REPLACE);
            let flags = rest.iter().take_while(|it| *it != "--");
            let has = SEARCH.words(rest)?.len() + flags.clone().filter(|it| it.starts_with("-e")).count();
            knows(For::Search, (has > 0 && !flags.clone().any(replaces)).then_some(&SEARCH)?)
        }
        ("git", _) => return of_git(rest),
        ("node" | "python" | "python3" | "bash" | "sh" | "ruby", file)
            if [".js", ".mjs", ".cjs", ".ts", ".py", ".sh", ".rb"].iter().any(|it| file.ends_with(it)) =>
        {
            knows(For::Script, &NOTHING)
        }
        _ => return None,
    })
}

/// `npm test -- receipt`, `yarn build`, `bun install`.
fn of_npm(name: &str, rest: &[String]) -> Option<Knows> {
    let at = rest.iter().position(|it| it == "--").unwrap_or(rest.len());
    let (own, behind) = (&rest[..at], rest.get(at + 1..).unwrap_or_default());
    // What it does stands before what its own runner takes. Some hand that on without "--".
    let says = |takes: &Takes, all: &[String]| takes.words(all).is_some();
    let (mut words, mut from) = (vec![], 0);
    while let Some(it) = own.get(from) {
        if it.len() > 1 && it.starts_with('-') {
            from += NPM.flag(it).or_else(|| JS_TESTS.flag(it).filter(|_| !words.is_empty()))?;
        } else {
            words.push(&**it);
            from += 1;
        }
    }
    let run = match words[..] {
        ["run", it, ..] => Some(it),
        ["test" | "t", ..] => Some("test"),
        ["build", ..] if name != "npm" => Some("build"),
        _ => None,
    };
    if let Some(run) = run {
        let what = of_script(run);
        let more = words.len() - if words[0] == "run" { 2 } else { 1 };
        let sure = match what {
            For::Tests => says(&JS_TESTS, behind),
            For::Build => behind.is_empty() && more == 0 && says(&NPM, own),
            // What it is given is its own.
            _ => true,
        };
        let behind = (what == For::Tests).then_some(&JS_TESTS);
        return sure.then_some(Knows { what, takes: &NPM, behind });
    }
    let packages = match words[..] {
        ["install" | "i" | "add", ..] => true,
        ["ci"] => name == "npm",
        _ => false,
    };
    (packages && at == rest.len() && says(&NPM, own)).then_some(knows(For::Packages, &NPM))
}

fn of_git(rest: &[String]) -> Option<Knows> {
    let mut rest = rest;
    loop {
        match rest {
            [c, _, more @ ..] if c == "-C" => rest = more,
            [it, more @ ..] if it == "--no-pager" => rest = more,
            _ => break,
        }
    }
    let (sub, rest) = rest.split_first()?;
    // What a "+" or a ":" stands before is thrown away there.
    let sends = |all: &Vec<&str>| !all.iter().any(|it| it.starts_with(['+', ':']));
    let takes = match &**sub {
        "status" | "diff" | "log" | "show" | "blame" | "rev-parse" => &GIT_LOOKS,
        "branch" if rest == ["--show-current"] => &GIT_LOOKS,
        "add" => &GIT_ADD,
        "commit" => &GIT_COMMIT,
        "push" | "pull" | "fetch" | "merge" => {
            GIT_SENDS.words(rest).filter(sends)?;
            &GIT_SENDS
        }
        "switch" | "checkout" => match rest {
            [new, name, from @ ..]
                if *new == if sub == "switch" { "-c" } else { "-b" }
                    && from.len() < 2
                    && !from.iter().chain([name]).any(|it| it.starts_with('-')) =>
            {
                return Some(knows(For::Git, &NOTHING));
            }
            _ => return None,
        },
        _ => return None,
    };
    takes.words(rest)?;
    Some(knows(For::Git, takes))
}

/// It only shows what it is given, less of it or in another order, and writes nothing.
fn shows(command: &[String]) -> bool {
    const HEAD: Takes = Takes { short: "#q", short_with: "nc", ..NOTHING };
    const SORT: Takes = Takes { short: "unrhVfbgMsz", short_with: "kt", ..NOTHING };
    const UNIQ: Takes = Takes { short: "cdui", ..NOTHING };
    const COUNT: Takes = Takes { short: "lwcmL", ..NOTHING };
    const CUT: Takes = Takes { short: "s", short_with: "dfcb", ..NOTHING };
    const LETTERS: Takes = Takes { short: "dscC", ..NOTHING };
    const CAT: Takes = Takes { short: "nAbsvetTE", ..NOTHING };
    const COLUMN: Takes = Takes { short: "t", short_with: "s", ..NOTHING };
    const SED: Takes = Takes { short: "nEr", ..NOTHING };
    let Some((name, rest)) = program(command) else { return false };
    let takes = match name {
        "grep" | "rg" | "egrep" | "fgrep" => return of_program(name, rest).is_some(),
        "head" | "tail" => &HEAD,
        "sort" => &SORT,
        "uniq" => return UNIQ.words(rest).is_some_and(|it| it.is_empty()),
        "wc" => &COUNT,
        "cut" => &CUT,
        "tr" => &LETTERS,
        "cat" => &CAT,
        "column" => &COLUMN,
        "sed" => return SED.words(rest).is_some_and(|it| it.first().is_some_and(|it| edits_nothing(it))),
        _ => return false,
    };
    takes.words(rest).is_some()
}

/// What `sed` does there writes no file and runs nothing: `1,20p`, or `s/old/new/g`.
fn edits_nothing(script: &str) -> bool {
    if script.ends_with(['p', 'd', 'q']) && script[..script.len() - 1].bytes().all(|b| b"0123456789,$;pd".contains(&b))
    {
        return true;
    }
    let Some(rest) = script.strip_prefix('s') else { return false };
    let Some(mark) = rest.chars().next().filter(char::is_ascii_punctuation) else { return false };
    let all: Vec<_> = rest.split(mark).collect();
    matches!(all[..], ["", _, _, how] if how.chars().all(|c| "gpI0123456789".contains(c))) && !rest.contains('\n')
}

/// It only goes somewhere, waits, says something or sets what changes nothing.
fn is_nothing(words: &[String]) -> bool {
    let (first, rest) = (&*words[0], &words[1..]);
    let sets = |it: &String| value(it).is_some_and(|it| PRINT_VALUES.contains(&it) || VALUES.contains(&it));
    match first {
        "cd" => rest.len() < 2,
        "echo" | "sleep" | "true" => true,
        "export" => rest.iter().all(sets),
        // "set -n" runs nothing any more.
        "set" => rest
            .iter()
            .all(|it| it == "pipefail" || it.starts_with('-') && it[1..].bytes().all(|b| b"euxo".contains(&b))),
        _ => false,
    }
}

/// It only puts the lines of the code in order: `cargo fmt`.
fn puts_in_order(words: &[String]) -> bool {
    let words: Vec<&str> = words.iter().map(|it| &**it).collect();
    matches!(
        words[..],
        ["cargo", "fmt"] | ["cargo", "fmt", "--all"] | ["go", "fmt", ..] | ["gofmt", "-w", _] | ["ruff", "format", ..]
    )
}

/// These only look, write down, or carry files about.
const LOOKS: [&str; 74] = [
    "cat",
    "ls",
    "cd",
    "pwd",
    "echo",
    "printf",
    "sed",
    "awk",
    "head",
    "tail",
    "wc",
    "sort",
    "uniq",
    "cut",
    "tr",
    "column",
    "tree",
    "stat",
    "file",
    "du",
    "df",
    "which",
    "type",
    "whereis",
    "mkdir",
    "rmdir",
    "rm",
    "mv",
    "cp",
    "ln",
    "touch",
    "chmod",
    "chown",
    "diff",
    "cmp",
    "patch",
    "jq",
    "yq",
    "xxd",
    "md5",
    "md5sum",
    "shasum",
    "sha256sum",
    "date",
    "sleep",
    "true",
    "false",
    "test",
    "[",
    "[[",
    "export",
    "set",
    "unset",
    "ps",
    "kill",
    "lsof",
    "curl",
    "wget",
    "open",
    "tar",
    "zip",
    "unzip",
    "gzip",
    "basename",
    "dirname",
    "realpath",
    "readlink",
    "tee",
    "uname",
    "whoami",
    "id",
    "clear",
    "gh",
    "less",
];
/// They look through the code or put its lines in order, and run none of it.
const READS_CODE: [&str; 13] = [
    "rustfmt",
    "prettier",
    "eslint",
    "tsc",
    "biome",
    "black",
    "ruff",
    "isort",
    "gofmt",
    "mypy",
    "pyright",
    "oxlint",
    "shellcheck",
];
/// What a project calls such a thing among its scripts, up to the first ":".
const QUIET_SCRIPTS: [&str; 17] = [
    "build",
    "lint",
    "format",
    "fmt",
    "bench",
    "benchmark",
    "dev",
    "start",
    "serve",
    "preview",
    "watch",
    "typecheck",
    "types",
    "tsc",
    "clean",
    "docs",
    "storybook",
];
const CARGO_QUIET: [&str; 15] = [
    "fmt", "clippy", "check", "bench", "build", "doc", "add", "remove", "tree", "metadata", "update", "clean", "fix",
    "install", "fetch",
];
/// Programs that run tests and do not say so in their name.
const RUNNERS: [&str; 31] = [
    "ci",
    "e2e",
    "cypress",
    "rspec",
    "pytest",
    "jest",
    "vitest",
    "mocha",
    "playwright",
    "phpunit",
    "pest",
    "ctest",
    "tox",
    "nox",
    "karma",
    "ava",
    "tap",
    "minitest",
    "behave",
    "cucumber",
    "detox",
    "maestro",
    "bats",
    "nextest",
    "junit",
    "unittest",
    "doctest",
    "jasmine",
    "wdio",
    "nightwatch",
    "pre-commit",
];
/// What stands around commands in a script.
const AROUND: [&str; 16] = [
    "then", "do", "else", "elif", "if", "while", "until", "!", "{", "sudo", "nohup", "exec", "command", "env", "time",
    "npx",
];

/// Its words name tests: `test:e2e`, `testDebugUnitTest`, `run-tests.sh`.
pub(crate) fn names_tests(words: &[String]) -> bool {
    words.iter().any(|word| {
        let low = word.to_lowercase();
        let has = |it: &str| {
            ["test", "spec", "check", "verif"].iter().any(|word| it.starts_with(word)) || RUNNERS.contains(&it)
        };
        RUNNERS.contains(&&*low) || low.split(|c: char| !c.is_alphanumeric()).any(has)
    })
}

/// Whether one command of all that stand there runs tests.
fn does(words: &[String]) -> Tests {
    let mut words = words;
    while words.first().is_some_and(|it| value(it).is_some() || AROUND.contains(&&**it)) {
        words = &words[1..];
    }
    let Some(first) = words.first() else { return Tests::None };
    if ["for", "case", "in", "done", "fi", "esac", "}", "]", "]]", "&"].contains(&&**first) {
        return Tests::None;
    }
    let named = || if names_tests(words) { Tests::Named } else { Tests::Unknown };
    if let Some((name, rest)) = program(words) {
        let goal = |of: &[&str]| rest.iter().any(|it| of.contains(&it.rsplit(':').next().unwrap_or(it)));
        match (name, of_program(name, rest).map(|it| it.what)) {
            (_, Some(For::Tests)) => return Tests::Named,
            // Their build runs the tests too, when there are some.
            ("gradle" | "mvn", _) => {
                let tests = goal(&["build", "check", "package", "install", "verify", "assemble"]) || names_tests(rest);
                return if tests { Tests::Named } else { Tests::Unknown };
            }
            ("make" | "docker", Some(For::Build)) => return Tests::Unknown,
            (_, Some(For::Build | For::Packages | For::Search | For::Git)) => return Tests::None,
            _ => {}
        }
    }
    let name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let sub = words.get(1).map_or("", |it| &**it);
    match name {
        "find" | "fd" if words.iter().any(|it| it.starts_with("-exec") || it == "-x") => named(),
        "find" | "fd" | "rg" | "grep" | "egrep" | "fgrep" | "ag" | "git" => Tests::None,
        "cargo" if CARGO_QUIET.contains(&sub) => Tests::None,
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = words[1..].iter().find(|it| !it.starts_with('-') && *it != "run" && *it != "run-script");
            let part = script.map_or("", |it| it.split([':', '.']).next().unwrap_or(it));
            if QUIET_SCRIPTS.contains(&part) && !names_tests(script.map_or(&[], std::slice::from_ref)) {
                return Tests::None;
            }
            named()
        }
        _ if READS_CODE.contains(&name) => Tests::None,
        _ if LOOKS.contains(&name) => Tests::None,
        _ => named(),
    }
}

/// The commands in something that `parts_of` does not follow: loops, texts that are handed on, values from elsewhere. Rather one
/// too many, which nobody knows then, than one that is not seen.
fn roughly(command: &str) -> Vec<Vec<String>> {
    let (mut all, mut ends) = (vec![], None::<String>);
    for line in command.lines() {
        if let Some(end) = &ends {
            if line.trim() == end {
                ends = None;
            }
            continue;
        }
        if let Some((_, rest)) = line.split_once("<<").filter(|it| !it.1.starts_with('<')) {
            let word = rest.trim_start_matches(['-', ' ', '\'', '"', '\\', '~']);
            let word: String = word.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            ends = Some(word).filter(|it| !it.is_empty());
        }
        for part in line.replace("$(", ";").split([';', '|', '&', '(', ')', '`']) {
            let words = part.split_whitespace().map(|it| it.trim_matches(['\'', '"']).to_owned());
            let words: Vec<_> = words.filter(|it| !it.is_empty() && !it.starts_with(['>', '<', '#'])).collect();
            if !words.is_empty() {
                all.push(words);
            }
        }
    }
    all
}

/// What it is for. All parts of it are for the same, or nobody can say it in a word.
fn of(parts: &[(After, Pipe)]) -> For {
    let one = |(after, pipe): &(After, Pipe)| {
        let (first, more) = (&pipe[0], &pipe[1..]);
        // What takes what came out can do anything with it.
        match () {
            () if !more.iter().all(|it| shows(it)) => Some(For::Other),
            () if is_nothing(first) => None,
            // Nobody knows whether it ran.
            () if *after == After::Wrong => Some(For::Other),
            () => Some(program(first).and_then(|it| of_program(it.0, it.1)).map_or(For::Other, |it| it.what)),
        }
    };
    // Who puts its lines in order before the tests still runs the tests.
    let from = parts.iter().position(|it| one(it) == Some(For::Tests)).unwrap_or(0);
    let orders = |(at, it): &(usize, &(After, Pipe))| *at < from && it.1.len() == 1 && puts_in_order(&it.1[0]);
    let mut all = parts.iter().enumerate().filter(|it| !orders(it)).filter_map(|it| one(it.1));
    let first = all.next().unwrap_or(For::Other);
    if all.all(|it| it == first) { first } else { For::Other }
}

fn parts(command: &str) -> Option<Vec<(After, Pipe)>> {
    parts_of(command, false)
}

/// The same, where every shell reads it so. Which one it was nobody says.
fn named(command: &str, parts: &[(After, Pipe)]) -> For {
    let what = of(parts);
    let other = || parts_of(command, true).map_or(For::Other, |it| of(&it));
    if !command.contains('\\') || other() == what { what } else { For::Other }
}

/// It goes to another folder, in which its shell may stay.
fn goes(words: &[String]) -> bool {
    ["cd", "chdir", "pushd", "popd", "sl", "Set-Location", "Push-Location", "Pop-Location"].contains(&&*words[0])
}

/// Its words without those that only change what is printed.
fn bare(words: &[String]) -> Vec<&str> {
    let prints = |it: &&String| !value(it).is_some_and(|it| PRINT_VALUES.contains(&it));
    let values = words.iter().take_while(|it| value(it).is_some()).count();
    let mut all: Vec<&str> = words[..values].iter().filter(prints).map(|it| &**it).collect();
    let words = &words[values..];
    let known = program(words).and_then(|it| of_program(it.0, it.1));
    let (mut takes, mut behind) = known.as_ref().map_or((&NOTHING, None), |it| (it.takes, it.behind));
    let mut at = 0;
    while let Some(it) = words.get(at) {
        if it == "--" {
            takes = behind.take().unwrap_or(&NOTHING);
        }
        let more = behind.map_or(0, |to| to.prints(it));
        // Everybody means the same with this one.
        match takes.prints(it).max(more).max(usize::from(it == "--verbose")) {
            0 => {
                all.push(it);
                at += 1;
            }
            long => at += long,
        }
    }
    if all.last() == Some(&"--") {
        all.pop();
    }
    all
}

/// A command, read once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Read {
    pub what: For,
    /// The same for two that do the same: how much they print does not count.
    pub does: String,
    /// How it ended does not say whether all of it went well: `npm test | tail`.
    pub hides: bool,
    /// Where it stands before it does anything, when it says so: `cd shop && npm test`.
    pub stands: Option<String>,
    /// It goes to other places than that, or nobody knows where it goes.
    pub goes: bool,
    pub tests: Tests,
    /// What it prints does not say how all of it went either: lines were picked out of it, its beginning alone is there, or it
    /// went on after tests that failed.
    pub blind: bool,
    /// `does` without what stands around its tests.
    pub tries: String,
    /// It says itself that it does this in another folder: `cd ../other && npm test`, `npm --prefix ../other test`.
    pub elsewhere: bool,
    /// It reads, searches, or lets git show or keep what is there. Nothing that tests see is another one after it.
    pub looks: bool,
    /// The same, with checks among them that write nothing into the sources: `cargo clippy`, `tsc`. The settings of a project can
    /// let them do so all the same.
    pub checks: bool,
}

/// How each of these does it, and whether it needs what came before.
fn says_what(parts: &[&(After, Pipe)]) -> String {
    let mut does = String::new();
    for (after, pipe) in parts {
        does += match after {
            After::Well => "\u{1}&&",
            After::Wrong => "\u{1}||",
            After::Any => "\u{1};",
        };
        for (at, command) in pipe.iter().enumerate().filter(|it| it.0 == 0 || !shows(it.1)) {
            does += if at == 0 { "" } else { "\u{1}|" };
            for word in bare(command) {
                does += "\u{2}";
                does += word;
            }
        }
    }
    does
}

/// The end of what tests print says how all of them went. No other piece of it does.
fn is_blind(parts: &[(After, Pipe)]) -> bool {
    let tests = |it: &&(After, Pipe)| all_do(&it.1) != Tests::None;
    let picks = |it: &(After, Pipe)| it.1.iter().skip(1).any(|it| !["tail", "cat"].contains(&&*it[0]));
    let goes_on = |it: &String| ["--no-fail-fast", "--keep-going", "--no-bail", "--workspaces"].contains(&&**it);
    let cut = |it: &(After, Pipe)| it.1.len() > 1 && it.1[0].iter().any(goes_on);
    // A script can begin many of them, one after the other, and nobody sees whether the ends of all are there.
    let all_there = |it: &(After, Pipe)| it.1.iter().skip(1).all(|it| it[0] == "cat");
    parts.iter().any(|it| picks(it) || cut(it) || is_script(&it.1[0]) && !all_there(it))
        // One that failed does not hold the next one back.
        || parts.iter().filter(tests).skip(1).any(|it| it.0 != After::Well)
        // A pipe hides how the first of two ended, and with that the next one begins all the same.
        || parts.iter().filter(tests).rev().skip(1).any(|it| it.1.len() > 1)
}

/// What a project calls its tests, and what goes through all of its parts. All others here run the tests themselves.
fn is_script(words: &[String]) -> bool {
    program(words).is_some_and(|(name, rest)| match name {
        "npm" | "pnpm" | "yarn" | "make" | "mvn" | "gradle" | "docker" => true,
        "bun" => rest.first().is_some_and(|it| it == "run"),
        _ => false,
    })
}

/// Whether one command only looks at what is there, or puts it into git as it is.
fn only_looks(words: &[String]) -> bool {
    const NAMES: [&str; 25] = [
        "ls",
        "pwd",
        "which",
        "whereis",
        "true",
        "test",
        "[",
        "stat",
        "du",
        "df",
        "basename",
        "dirname",
        "realpath",
        "readlink",
        "uname",
        "whoami",
        "diff",
        "cmp",
        "nl",
        "dir",
        "type",
        "get-content",
        "get-childitem",
        "select-string",
        "test-path",
    ];
    if is_nothing(words) || shows(words) {
        return true;
    }
    let Some((name, rest)) = program(words) else { return false };
    let known = || of_program(name, rest).map(|it| it.what);
    match name {
        "git" => {
            const SHOW: [&str; 8] = ["status", "diff", "log", "show", "blame", "rev-parse", "add", "commit"];
            let own = if rest.first().is_some_and(|it| it == "-C") { 2 } else { 0 };
            let sub = rest.iter().skip(own).find(|it| *it != "--no-pager");
            sub.is_some_and(|it| SHOW.contains(&&**it)) && known() == Some(For::Git)
        }
        "find" => {
            const DOES: [&str; 4] = ["-exec", "-ok", "-delete", "-f"];
            // "-fprint", "-fls". What only follows links or asks for the kind of a system is not used here.
            !rest.iter().any(|it| DOES.iter().any(|does| it.starts_with(does)))
        }
        "gh" => {
            const SHOWS: [&str; 5] = ["view", "list", "status", "diff", "checks"];
            rest.get(1).is_some_and(|it| SHOWS.contains(&&**it))
        }
        _ => NAMES.contains(&&*name.to_lowercase()) || known() == Some(For::Search),
    }
}

/// Programs that check the sources: what they are called with, what has to stand there too, and with which beginnings of a word
/// they write, take other settings or run something else.
const CHECKS: [(&str, &str, &[&str], &[&str]); 13] = [
    ("cargo", "check", &[], &["--fix", "--config"]),
    ("cargo", "build", &[], &["--fix", "--config"]),
    ("cargo", "clippy", &[], &["--fix", "--config"]),
    ("cargo", "fmt", &["--check"], &["--emit", "--config"]),
    ("tsc", "", &[], &["--init", "--build", "-b", "--out", "--declarationdir", "--generate"]),
    ("eslint", "", &[], &["--fix", "--init", "-o", "--output"]),
    ("biome", "check", &[], &["--fix", "--write", "--apply"]),
    ("ruff", "check", &[], &["--fix", "--config", "--add-noqa", "-o", "--output-file"]),
    ("prettier", "", &["--check", "-c"], &["--write", "-w", "-cw"]),
    ("mypy", "", &[], &["--install", "--junit"]),
    ("pyright", "", &[], &["--createstub", "--writebaseline"]),
    ("go", "build", &[], &["-mod", "--mod", "-toolexec", "--toolexec", "-o", "--o"]),
    ("go", "vet", &[], &["-mod", "--mod", "-fix", "--fix", "-vettool", "--vettool", "-toolexec", "--toolexec"]),
];

/// Only when the program itself stands there: what `npm run lint` begins nobody knows.
fn only_checks(words: &[String]) -> bool {
    let Some((name, rest)) = program(words) else { return false };
    let rest = if name == "cargo" && rest.first().is_some_and(|it| it.starts_with('+')) { &rest[1..] } else { rest };
    CHECKS.iter().any(|(its, sub, needs, writes)| {
        // Some of them read their flags however they are written.
        let writes = |it: &String| writes.iter().any(|flag| it.to_lowercase().starts_with(flag));
        *its == name
            && (sub.is_empty() || rest.first().is_some_and(|it| it == sub))
            && (needs.is_empty() || rest.iter().any(|it| needs.contains(&&**it)))
            && !rest.iter().any(writes)
    })
}

fn all_look(parts: &[(After, Pipe)], or: fn(&[String]) -> bool) -> bool {
    parts.iter().all(|it| (only_looks(&it.1[0]) || or(&it.1[0])) && it.1[1..].iter().all(|it| shows(it)))
}

/// One of its words says another place than that where it stands.
fn says_a_place(words: &[String]) -> bool {
    const TAKES: [&str; 9] =
        ["-C", "--prefix", "--cwd", "--dir", "--manifest-path", "--rootdir", "--rootDir", "--root", "--package-path"];
    words.iter().any(|it| {
        let (name, value) = it.split_once('=').unwrap_or((it, ""));
        TAKES.contains(&name) || it.starts_with("..") && !it.starts_with("...") || value.starts_with("..")
    })
}

/// One that starts at the top: every shell gets there from anywhere.
pub(crate) fn is_whole(folder: &str) -> bool {
    folder.starts_with(['/', '~', '\\']) || folder.as_bytes().get(1) == Some(&b':')
}

fn all_do(commands: &[Vec<String>]) -> Tests {
    commands.iter().map(|it| does(it)).max().unwrap_or_default()
}

/// Whether the second one tries no more than the first: the same, or a part of it, which is said with more words after it.
pub(crate) fn tries_all(whole: &Read, part: &Read) -> bool {
    /// With these it tries others, or tries them in another way.
    const OTHERS: [&str; 15] = [
        "ignored",
        "features",
        "workspace",
        "--all",
        "config",
        "project",
        "release",
        "profile",
        "--prefix",
        "--cwd",
        "...",
        "--target",
        "--env",
        "--mode",
        "--dir",
    ];
    let Some(more) = part.tries.strip_prefix(&whole.tries) else { return false };
    let other = |it: &str| OTHERS.iter().any(|word| it.contains(word)) || ["-c", "-C", "-w", "-m", "-r"].contains(&it);
    // Another command after it is no part of it.
    let words = more.starts_with('\u{2}') && !more.contains('\u{1}');
    more.is_empty() || whole.what == For::Tests && words && !more.split('\u{2}').any(other)
}

pub(crate) fn read(command: &str) -> Read {
    let Some(parts) = parts(command) else {
        let command = command.trim();
        // What is between "(" and ")" goes there alone.
        let alone =
            command.strip_prefix('(').and_then(|it| it.strip_suffix(')')).is_some_and(|it| !it.contains(['(', ')']));
        let word = |it: &str| goes(&[it.to_owned()]);
        return Read {
            what: For::Other,
            does: command.into(),
            hides: command.contains(['|', ';', '\n', '&']),
            stands: None,
            goes: !alone && command.split(|c: char| c.is_whitespace() || ";&|(){}".contains(c)).any(word),
            tests: all_do(&roughly(command)),
            blind: true,
            tries: command.into(),
            elsewhere: false,
            looks: false,
            checks: false,
        };
    };
    let what = named(command, &parts);
    let tests = all_do(&parts.iter().flat_map(|it| it.1.iter().cloned()).collect::<Vec<_>>());
    let hides = parts.iter().any(|it| it.1.len() > 1) || parts.iter().skip(1).any(|it| it.0 != After::Well);
    // In a pipe each part has a shell of its own.
    let moves = |it: &(After, Pipe)| it.1.len() == 1 && goes(&it.1[0]);
    let first = parts.iter().position(|it| !is_nothing(&it.1[0]) || moves(it)).filter(|at| moves(&parts[*at]));
    let stands = first.and_then(|at| match &parts[at].1[0][..] {
        [cd, to] if cd == "cd" && to != "-" => Some(to.clone()),
        _ => None,
    });
    let many = parts.iter().filter(|it| moves(it)).count();
    let stood = first.filter(|_| stands.is_some());
    let tried = |(at, it): &(usize, &(After, Pipe))| {
        Some(*at) != stood && (moves(it) || !is_nothing(&it.1[0]) && !puts_in_order(&it.1[0]))
    };
    let tries: Vec<_> = parts.iter().enumerate().filter(tried).map(|it| it.1).collect();
    // A "\\" ends no word in every shell. It only looks where all of them read it so.
    let other = command.contains('\\').then(|| parts_of(command, true));
    let looks = |or| all_look(&parts, or) && other.iter().all(|it| it.as_ref().is_some_and(|it| all_look(it, or)));
    Read {
        what,
        looks: looks(|_| false),
        checks: looks(only_checks),
        elsewhere: first.is_some() || parts.iter().any(|it| moves(it) || says_a_place(&it.1[0])),
        does: says_what(&parts.iter().collect::<Vec<_>>()),
        hides,
        goes: many > usize::from(stands.is_some()),
        stands,
        tests: if what == For::Tests { Tests::Sure } else { tests },
        blind: is_blind(&parts),
        // What stands before the first of them is no part of it.
        tries: says_what(&tries).trim_start_matches(['\u{1}', '&', '|', ';']).into(),
    }
}

/// Where it ends with 1 that says only that there was nothing to find: whatever could end so searches. How a pipe ends is how
/// its last part does.
pub(crate) fn only_searches(command: &str) -> bool {
    let Some(parts) = parts(command) else { return false };
    let Some((last, before)) = parts.split_last() else { return false };
    // What goes somewhere can fail with 1 as well, and says so. Unless its words go nowhere.
    let goes = parts.iter().any(|it| it.1[0][0] == "cd") && command.contains("/dev/null");
    let sets = parts.iter().any(|it| is_nothing(&it.1[0]) && it.1[0][0] != "cd" && it.1[0][0] != "echo");
    let searches = |pipe: &Pipe| {
        let last = pipe.last().and_then(|it| program(it)).and_then(|it| of_program(it.0, it.1));
        last.is_some_and(|it| it.what == For::Search)
    };
    // Those without which it did not begin: one of them can be what ended so.
    let from = parts.iter().rposition(|it| it.0 != After::Well).unwrap_or(0);
    let sure = before.iter().skip(from).all(|it| searches(&it.1) || it.1.len() == 1 && is_nothing(&it.1[0]));
    let all = of(&parts) == For::Search || searches(&last.1) && sure;
    all && !goes && !sets && named(command, &parts) == of(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of each program what is known, and beside it what looks nearly the same and is something else.
    #[test]
    fn only_what_is_known_for_sure_has_a_name() {
        let (mut wrong, mut unseen) = (vec![], Vec::<&str>::new());
        for (what, all) in [
            (
                For::Tests,
                &[
                    "npm test",
                    "npm t",
                    "npm test receipt",
                    "npm test -- receipt --runInBand",
                    "npm run test:unit -- -t 'adds up'",
                    "npm --prefix shop test",
                    "npm -w shop run test",
                    "pnpm test --run",
                    "yarn test src/a.test.ts",
                    "bun test",
                    "npx --yes jest src",
                    "./node_modules/.bin/jest",
                    "npx vitest run",
                    "npx vitest src/a.test.ts",
                    "npx playwright test --project=chromium tests/a.spec.ts",
                    "cargo test",
                    "cargo +nightly test -p till adds -- --nocapture --test-threads=1",
                    "cargo nextest run --locked -p till -E 'test(a)'",
                    "RUST_BACKTRACE=1 cargo test 2>&1 | tail -20",
                    "go test ./... -run TestA -count=1 -v",
                    "pytest -xvk price tests/test_a.py",
                    "python3 -m pytest -q",
                    "venv/bin/pytest",
                    "swift test --filter Till",
                    "make test -j4",
                    "xcodebuild test -scheme Shop -destination 'platform=iOS Simulator,name=iPhone 15'",
                    "# All of them\nnpm test",
                    "set -euo pipefail\nnpm test",
                    "export CI=1 && npm test",
                    "npm test; echo \"ended with $?\"",
                    "npm test 2>&1 | grep -E 'passed|failed' | sort -u",
                    "npm test > /dev/null 2>&1",
                    "npm test &> /dev/null",
                    "npm test |\n  tail -5",
                    "npm \\\n  test",
                    "npx mocha src/init.js",
                    "npm test || true",
                    "npm test || echo 'some failed'",
                ][..],
            ),
            (
                For::Build,
                &[
                    "npm run build",
                    "yarn build",
                    "cargo build --release -p till",
                    "xcodebuild -scheme Shop -quiet",
                    "xcodebuild -project a.xcodeproj build",
                    "docker build -t shop .",
                    "go build -o shop ./cmd",
                    "npx vite build",
                    "make build",
                ],
            ),
            (
                For::Packages,
                &[
                    "npm ci",
                    "npm install",
                    "npm i -D vitest",
                    "pnpm add zod",
                    "pip install -r list.txt",
                    "python -m pip install flask",
                    "brew install jq",
                    "apt-get install -y -qq jq",
                    "uv add flask",
                ],
            ),
            (
                For::Git,
                &[
                    "git status -sb",
                    "git -C shop log --oneline -5",
                    "git log -n 5 --since='2 days ago'",
                    "git add -A && git commit -qm 'All; and | more -n'",
                    "git push -u origin main",
                    "git checkout -b mend",
                    "git --no-pager diff --stat HEAD~1 -- src",
                ],
            ),
            (
                For::Search,
                &[
                    "rg -n 'a b' src",
                    "rg \"foo$\" src",
                    "rg -e -a src",
                    "grep -rn --include='*.ts' old .",
                    "cd shop && rg -l old | wc -l",
                    "rg old | sed 's/a/b/g'",
                    "grep -A3 old a.ts",
                    "rg \"say \\\"hi\\\"\" src",
                    "rg old src\\till",
                ],
            ),
            (For::Script, &["node a.mjs --list", "npm run deploy", "npm run test:reset-db", "bash a.sh"]),
            (
                For::Other,
                &[
                    "",
                    "make -j4 test",
                    "make -n test",
                    "make test install",
                    "npm test -- --listTests",
                    "npm test -- -u",
                    "npm test -- --some-new-flag",
                    "npm_config_dry_run=1 npm ci",
                    "NODE_OPTIONS=--check npm test",
                    "npm test $FLAGS",
                    "npm test \"$WHICH\"",
                    "npm test --if-present",
                    "npm run",
                    "npm install --package-lock-only",
                    "npm uninstall zod",
                    "npx vitest list",
                    "npx vitest bench",
                    "npx playwright install",
                    "cargo test -- --list",
                    "cargo build --build-plan",
                    "cargo clean",
                    "cargo nextest archive",
                    "go test -list .",
                    "go test -c ./a",
                    "go build -n",
                    "swift test list",
                    "ctest -N",
                    "mvn clean test",
                    "xcodebuild clean build",
                    "docker build --check .",
                    "pip install --dry-run flask",
                    "pip install",
                    "apt-get install -s jq",
                    "brew uninstall jq",
                    "git clean -fdx",
                    "git push --force",
                    "git push origin :old",
                    "git push origin +main",
                    "git push --dry-run",
                    "git reset --hard",
                    "git checkout src/a.ts",
                    "git branch -D old",
                    "git diff --output=a.txt",
                    "git diff > a.patch",
                    "git -c core.pager=./a.sh log",
                    "git stash drop",
                    "rg --files",
                    "rg --pre ./a.sh old",
                    "rg old -r new",
                    "rg old | sort -o list.txt",
                    "rg old | uniq - list.txt",
                    "rg old | tee list.txt",
                    "rg old | sed 's/a/b/w list.txt'",
                    "rg old | sed 'w list.txt'",
                    "rg old | sed 's/a/date/e'",
                    "rg old 2> list.txt",
                    "rg old >| list.txt",
                    "rg old >&list.txt",
                    "rg old > /dev/nullx",
                    "npm test && echo x >> list.txt",
                    "(npm test)",
                    "npm test <<EOF\na\nEOF",
                    "npm test\nrm -rf dist",
                    "npm test || rm -rf dist",
                    "for a in b; do npm test; done",
                    "set -n; npm test",
                    "./npm test",
                    "tools/git status",
                    "bash -n a.sh",
                    // Only one shell of the two takes `\"` for a quote within a text.
                    "rg \"a\\\"; rm -rf dist; echo \\\"b\" src",
                    "rg a\\;rm b",
                    "npx mocha init shop",
                    "mocha --config a.json init shop",
                    // It ran only if the first failed.
                    "npm run lint || npm test",
                    "true || npm test",
                    "npm test || npm test",
                    "npm test |",
                    "npm test '",
                    "env -i npm test",
                ],
            ),
        ] {
            wrong.extend(all.iter().map(|it| (*it, read(it).what, what)).filter(|it| it.1 != it.2));
            unseen.extend(all.iter().filter(|it| read(it).what == For::Tests && !nova_model::runs_tests(it)));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert!(unseen.is_empty(), "what tests say counts there: {unseen:#?}");
    }

    /// Where the row says "Ran the tests", what those said is believed.
    #[test]
    fn what_is_known_as_a_run_of_tests_is_one_for_its_numbers_too() {
        let programs = [
            "npm test",
            "npm t",
            "npm -w shop t",
            "npm run test",
            "npm run tests:all",
            "npm run test.unit",
            "pnpm test:ci",
            "pnpm run test:e2e",
            "yarn t",
            "bun test",
            "cargo test",
            "cargo +nightly nextest r",
            "go test ./...",
            "swift test",
            "dotnet test",
            "make test",
            "mvn test",
            "gradle test",
            "xcodebuild -scheme Shop test",
            "pytest",
            "python -m pytest",
            "python3 -m jest",
            "jest",
            "mocha src",
            "vitest",
            "vitest run",
            "playwright test",
            "rspec",
            "phpunit",
            "ctest -j4",
        ];
        let mut known = 0;
        for program in programs {
            for before in
                ["", "CI=1 ", "env TZ=UTC ", "time ", "npx -y ", "cd shop && ", "set -e\n", "# don't\n", ".bin/"]
            {
                for after in ["", " 2>&1 | tail -5", " > /dev/null", "; echo $?", " || true", " \\\n"] {
                    let command = format!("{before}{program}{after}");
                    let is = read(&command).what == For::Tests;
                    known += usize::from(is);
                    assert!(!is || nova_model::runs_tests(&command), "{command}");
                }
            }
        }
        assert!(known > 1_000, "only {known} of them are known at all");
    }

    #[test]
    fn two_commands_are_the_same_when_only_what_they_print_differs() {
        for (a, b, same) in [
            ("npm test", "npm test -- --verbose", true),
            ("npm test", "npm test --silent 2>&1 | tail -40", true),
            ("cargo test -p till", "RUST_BACKTRACE=1 cargo test -p till -- --nocapture", true),
            ("cargo test -p till a", "cargo test -p till a --color always -v", true),
            ("pytest a.py", "pytest a.py -vv --tb=short -s", true),
            ("node scripts/deploy.mjs", "node scripts/deploy.mjs --verbose", true),
            ("npm run build", "npm  run 'build'", true),
            ("npm run deploy", "npm run deploy --silent", true),
            ("npm run deploy", "npm run deploy -- --silent", false),
            ("npm test", "npm test -- pay", false),
            ("npm test -- pay", "npm test", false),
            ("npm run build", "npm run lint", false),
            ("cargo test -p till", "cargo test -p shop", false),
            ("cargo build", "cargo build --release", false),
            ("cd shop && npm test", "cd till && npm test", false),
            ("cd shop && npm test", "npm test", false),
            ("CI=1 npm test", "npm test", false),
            ("node a.mjs -v", "node a.mjs", false),
            ("grep -v old a.ts", "grep old a.ts", false),
            ("npm test | tee a", "npm test | tee b", false),
            ("npm test || true", "npm test", false),
            ("a 'b c'", "a b c", false),
            ("a $X", "a $Y", false),
        ] {
            assert_eq!(read(a).does == read(b).does, same, "{a} / {b}");
        }
        for (command, hides) in
            [("npm test", false), ("cd a && npm test", false), ("npm test | tail", true), ("a; b", true)]
        {
            assert_eq!(read(command).hides, hides, "{command}");
        }
    }
}
