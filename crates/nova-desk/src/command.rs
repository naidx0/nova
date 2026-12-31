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

/// The command as a person reads it in one line: its first line, without the way into its folder and into a log, and without
/// what could be a key. "A command without words of its own shows itself" (#730).
pub fn itself(command: &str) -> String {
    let command = nova_model::command(command);
    // One line of a page shows no more of it, and somebody writes a whole file in one line.
    let end = command.char_indices().nth(LONGEST).map_or(command.len(), |it| it.0);
    without_keys(&command[..end])
}

/// So many letters of a command are shown in its line.
const LONGEST: usize = 400;

/// What stands in the place of a key.
const HIDDEN: &str = "***";

/// Better too careful: who opens the step sees all of it.
fn without_keys(command: &str) -> String {
    // What follows such a word is one.
    const NEAR: [&str; 13] = [
        "password",
        "passwort",
        "passwd",
        "passphrase",
        "_pass",
        "-pass",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "credential",
        "_pwd",
    ];
    let names = |it: &str| {
        let it = it.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '_').to_lowercase();
        // A file is called like one and holds it: its name says nothing.
        !it.contains(['/', '.'])
            && (NEAR.iter().any(|near| it.contains(near))
                || ["_key", "-key", "bearer", "basic"].iter().any(|end| it.ends_with(end)))
    };
    let mysql = command.split_whitespace().any(|it| ["mysql", "mysqldump", "mariadb", "sshpass"].contains(&it));
    let (mut follows, mut quote, mut hides) = (false, None, false);
    let mut said: Vec<String> = vec![];
    for word in command.split(' ') {
        for c in word.chars() {
            match quote {
                Some(open) if c == open => quote = None,
                None if c == '"' || c == '\'' => quote = Some(c),
                _ => {}
            }
        }
        // The rest of a key with a space in it, up to the end of its quotes.
        if hides {
            hides = quote.is_some();
            continue;
        }
        let core = word.trim_matches(['"', '\'', '`', ',', ';', '(', ')']);
        let (before, after) = word.split_once(core).unwrap_or(("", ""));
        let value = std::mem::take(&mut follows);
        let shown = match core.split_once('=') {
            _ if core.is_empty() => {
                follows = value;
                core.into()
            }
            // "$TOKEN" is where it stands and not what it is.
            _ if value && !core.starts_with(['-', '$', '|', '&', '>', '<']) && !names(core) => HIDDEN.into(),
            Some((name, it))
                if names(name) && !it.trim_start_matches(['"', '\'']).starts_with('$') && !it.is_empty() =>
            {
                format!("{name}={HIDDEN}")
            }
            _ if let Some((name, it)) = core.split_once(':').filter(|it| names(it.0)) => {
                follows = it.is_empty();
                if follows { core.into() } else { format!("{name}:{HIDDEN}") }
            }
            _ if names(core) => {
                follows = true;
                core.into()
            }
            _ if mysql && core.len() > 2 && core.starts_with("-p") => format!("-p{HIDDEN}"),
            _ if let Some((scheme, rest)) = core.split_once("://")
                && let Some((who, place)) = rest.split_once('@')
                && who.contains(':') =>
            {
                format!("{scheme}://{HIDDEN}@{place}")
            }
            _ if core.split(['=', ':', ',', '"', '\'', '@']).any(looks_like_a_key) => HIDDEN.into(),
            _ => core.into(),
        };
        // `curl -u name:password`.
        follows |= ["-u", "--user"].contains(&core) && command.contains("curl") || core == "-p" && mysql;
        hides = quote.is_some() && shown.ends_with(HIDDEN);
        let before = if hides && shown == HIDDEN { "" } else { before };
        said.push(format!("{before}{shown}{after}"));
    }
    said.join(" ")
}

/// Letters and digits in no order, as nobody names a file.
fn looks_like_a_key(word: &str) -> bool {
    const BEGIN: [&str; 14] = [
        "sk-",
        "sk_",
        "pk_",
        "rk_",
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xox",
        "akia",
        "aiza",
        "eyj",
        "npm_",
    ];
    let small = word.to_lowercase();
    if word.len() >= 12 && BEGIN.iter().any(|it| small.starts_with(it)) {
        return true;
    }
    let count = |is: fn(&char) -> bool| word.chars().filter(is).count();
    let (digits, low, high) =
        (count(char::is_ascii_digit), count(char::is_ascii_lowercase), count(char::is_ascii_uppercase));
    // A path has its folders, and what stands in none of them is as long as a commit at most.
    word.len() >= 16
        && !word.contains(['/', '\\', '.'])
        && digits >= 3
        && low + high >= 3
        && (low > 0 && high > 0 || word.len() > 40)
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
    let mut all = parts.iter().filter_map(one);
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
}

/// One that starts at the top: every shell gets there from anywhere.
pub(crate) fn is_whole(folder: &str) -> bool {
    folder.starts_with(['/', '~', '\\']) || folder.as_bytes().get(1) == Some(&b':')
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
        };
    };
    let mut does = String::new();
    for (after, pipe) in &parts {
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
    let hides = parts.iter().any(|it| it.1.len() > 1) || parts.iter().skip(1).any(|it| it.0 != After::Well);
    // In a pipe each part has a shell of its own.
    let moves = |it: &(After, Pipe)| it.1.len() == 1 && goes(&it.1[0]);
    let first = parts.iter().position(|it| !is_nothing(&it.1[0]) || moves(it)).filter(|at| moves(&parts[*at]));
    let stands = first.and_then(|at| match &parts[at].1[0][..] {
        [cd, to] if cd == "cd" && to != "-" => Some(to.clone()),
        _ => None,
    });
    let many = parts.iter().filter(|it| moves(it)).count();
    Read { what: named(command, &parts), does, hides, goes: many > usize::from(stands.is_some()), stands }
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

    /// "Nothing that looks like a key stands in it" (LEAD, 31 December, #730).
    #[test]
    fn a_command_shows_itself_without_what_could_be_a_key() {
        let mut wrong = vec![];
        for (command, says) in [
            ("cd /home/shop && npx prettier --check src/prices 2>&1", "npx prettier --check src/prices"),
            ("\n  sort a.txt | uniq -c > /tmp/a.log\nrm b", "sort a.txt | uniq -c"),
            ("git show 4f0c1d2e8a9b7c6d5e4f3a2b1c0d9e8f7a6b5c4d", "git show 4f0c1d2e8a9b7c6d5e4f3a2b1c0d9e8f7a6b5c4d"),
            ("cat src/token.rs secrets/a.pem", "cat src/token.rs secrets/a.pem"),
            ("mkdir -p a/b", "mkdir -p a/b"),
            // What is given to a name.
            (
                "curl -H \"Authorization: Bearer abc\" https://a.example/x",
                "curl -H \"Authorization: Bearer ***\" https://a.example/x",
            ),
            ("curl -H 'X-Api-Key: abc' a.example", "curl -H 'X-Api-Key: ***' a.example"),
            ("curl -H 'X-Api-Key:abc' a.example", "curl -H 'X-Api-Key:***' a.example"),
            ("curl -H X-Api-Key:abc a.example", "curl -H X-Api-Key:*** a.example"),
            ("curl -H \"Cookie: sid=abc; b=c\" a.example", "curl -H \"Cookie: ***\" a.example"),
            ("curl -b 'sid=abc' a.example", "curl -b *** a.example"),
            ("curl --cookie sid=abc a.example", "curl --cookie *** a.example"),
            ("curl -u me:abc a.example", "curl -u *** a.example"),
            ("curl -ume:abc a.example", "curl -u*** a.example"),
            ("curl -d 'user=me&password=abc&n=1' a.example", "curl -d 'user=me&password=***&n=1' a.example"),
            ("curl -d '{\"token\":\"abc\",\"n\":1}' a.example", "curl -d '{\"token\":\"***\",\"n\":1}' a.example"),
            ("curl -d '{\"token\": \"a b", "curl -d '{\"token\": \"***\""),
            ("curl -d \"{\\\"token\\\":\\\"abc\\\"}\" a.example", "curl -d \"{\\\"token\\\":\"***\"}\" a.example"),
            ("API_KEY=abc node a.mjs", "API_KEY=*** node a.mjs"),
            ("export OPENAI_API_KEY=\"abc\"", "export OPENAI_API_KEY=***"),
            ("DB_PASSWORD=\"a b\" ./run", "DB_PASSWORD=*** ./run"),
            ("docker run -e \"DB_PASSWORD=a b\" shop", "docker run -e \"DB_PASSWORD=***\" shop"),
            ("./run --password 'a b c' --all", "./run --password *** --all"),
            ("./run --token abc --all", "./run --token *** --all"),
            ("./run --password=abc", "./run --password=***"),
            ("./run --password='a b' --all", "./run --password=*** --all"),
            ("./run --token $TOKEN", "./run --token $TOKEN"),
            ("./run --token \"$TOKEN\" --all", "./run --token \"$TOKEN\" --all"),
            ("./run --token '$abc'", "./run --token ***"),
            ("echo \"//a.example/:_authToken=abc\" > .npmrc", "echo \":_authToken=***\" > .npmrc"),
            ("sh -c \"docker login -p abc && ./run --token abc\"", "sh -c \"docker login && ./run --token ***\""),
            ("echo sk-ant-abcdefghijkl", "echo ***"),
            ("echo aB3dE5fG7hI9jK1l", "echo ***"),
            // Found by trying others.
            (
                "curl --header='Authorization: Bearer abc' a.example",
                "curl --header='Authorization: Bearer ***' a.example",
            ),
            ("curl --user=me:abc a.example", "curl --user=*** a.example"),
            ("curl -sSu me:abc a.example", "curl -sSu *** a.example"),
            ("http -a me:abc a.example", "http -a *** a.example"),
            ("twine upload -u me -p abc dist/*", "twine upload -u me -p *** dist/*"),
            ("setx API_KEY abc", "setx API_KEY ***"),
            ("$env:API_KEY = 'abc'; node a.mjs", "$env:API_KEY = ***; node a.mjs"),
            ("vercel env add A <<< abc", "vercel env add A <<< ***"),
            ("python3 -c \"os.environ['TOKEN']='abc'\"", "python3 -c \"os.environ['TOKEN']='***'\""),
            (
                "git config --global http.extraheader \"AUTHORIZATION: basic abc\"",
                "git config --global http.extraheader \"AUTHORIZATION: basic ***\"",
            ),
            ("git -c http.extraheader=\"Authorization: Bearer abc\" fetch", "git -c http.extraheader=*** fetch"),
            ("ssh a@b \"mysql -pabc shop\"", "ssh a@b \"mysql\""),
            ("ssh a@b 'export TOKEN=abc; ./run'", "ssh a@b 'export TOKEN=***; ./run'"),
            ("ngrok config add-authtoken abc", "ngrok config add-authtoken"),
            ("npm publish --otp=123456", "npm publish --otp=***"),
            // An address: nobody before the @, of the query only the names, and no part that looks like one.
            ("git clone https://abc@github.com/a/b", "git clone https://***@github.com/a/b"),
            ("psql postgres://me:abc@db.example/shop", "psql postgres://***@db.example/shop"),
            ("psql \"postgres://me:a@b@db.example/shop\"", "psql \"postgres://***@db.example/shop\""),
            ("curl \"https://a.example/x?api_key=abc&b=1\"", "curl \"https://a.example/x?api_key=***&b=***\""),
            ("curl https://a.example/x?key=abc", "curl https://a.example/x?key=***"),
            ("curl 'https://a.example/x?access_token=abc#top'", "curl 'https://a.example/x?access_token=***#top'"),
            ("curl https://a.example/x?abc", "curl https://a.example/x?***"),
            ("open localhost:3000/a?token=abc", "open localhost:3000/a?token=***"),
            ("curl https://hooks.slack.com/services/T0/B0/abc", "curl https://hooks.slack.com/services/***"),
            ("curl https://discord.com/api/webhooks/12/abc", "curl https://discord.com/api/webhooks/***"),
            ("curl https://a.example/bot12:aB3dE5fG7hI9jK1l/send", "curl https://a.example/***/send"),
            ("curl https://a.example/shop/orders", "curl https://a.example/shop/orders"),
            // Who signs in or writes one shows its first words alone.
            ("npm config set //registry.npmjs.org/:_authToken=abc", "npm config set"),
            ("npm config set //registry.npmjs.org/:_authToken abc", "npm config set"),
            ("aws configure set aws_secret_access_key abc", "aws configure set"),
            ("docker login -u me -p abc", "docker login"),
            ("docker --context a login -p abc", "docker login"),
            ("sudo docker login -p abc", "docker login"),
            ("az login --service-principal -u me -p abc", "az login"),
            ("redis-cli -a abc get b", "redis-cli"),
            ("redis-cli auth abc", "redis-cli auth"),
            ("openssl enc -aes-256-cbc -k abc -in a", "openssl enc"),
            ("mysql -uroot -pabc shop", "mysql"),
            ("vault kv put secret/shop value=abc", "vault kv put"),
            ("gh secret set A --body abc", "gh secret set"),
            ("echo abc | docker login --password-stdin", "echo | docker login"),
            (
                "echo abc | tr a b | gh auth login --with-token && npm run build",
                "echo | tr | gh auth login && npm run build",
            ),
            ("echo abc | ./push --key-stdin", "echo | push"),
            ("gh auth status", "gh auth status"),
            ("7z x a.7z -pabc", "7z"),
            ("zip -P abc a.zip b", "zip"),
            ("zip -r a.zip src", "zip -r a.zip src"),
            ("openssl rand -hex 32", "openssl rand"),
            // What is searched for, a test, a file and a number are none.
            ("rg \"password\" src", "rg \"password\" src"),
            ("rg password src/login.ts", "rg password src/login.ts"),
            ("grep -rn token: src", "grep -rn token: src"),
            ("npm run build:tokens src/tokens.css", "npm run build:tokens src/tokens.css"),
            ("npm run token:check src", "npm run token:check src"),
            ("npx vitest token secret.test.ts", "npx vitest token secret.test.ts"),
            ("./ask --max-tokens 100 --token-file a.txt", "./ask --max-tokens 100 --token-file a.txt"),
            ("git commit -m \"fix the token: rename it\"", "git commit -m \"fix the token: rename it\""),
        ] {
            let shown = itself(command);
            if shown != says {
                wrong.push(format!("{command}\n    shows {shown}\n    not   {says}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        let long = format!("printf '{}' > a.txt", "\u{e4} ".repeat(100_000));
        assert!((LONGEST - 1..=LONGEST).contains(&itself(&long).chars().count()));
    }

    /// Of each program what is known, and beside it what looks nearly the same and is something else.
    #[test]
    fn only_what_is_known_for_sure_has_a_name() {
        let mut wrong = vec![];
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
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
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
