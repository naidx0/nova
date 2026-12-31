//! A command as it may stand in a talk, where somebody looks over a shoulder, films or shares a screen: without its keys. Who
//! opens the step sees all of it. It is better too careful than to know each option of each program (#730).

mod said;
pub use said::{shown_line, shown_lines};

/// The command as a person reads it in one line: its first line, without the way into its folder and into a log, and without
/// what could be a key. Wherever a command stands without that somebody opened it, it stands so.
pub fn shown_command(command: &str) -> String {
    let command = crate::command(command);
    // One line of a page shows no more of it, and somebody writes a whole file in one line.
    let end = command.char_indices().nth(LONGEST).map_or(command.len(), |it| it.0);
    without_keys(&command[..end])
}

/// So many letters of a command are shown in its line.
const LONGEST: usize = 400;

/// What stands in the place of a key.
const HIDDEN: &str = "***";

/// They get a password in options of their own, or in none. Of these stand so many words beside their name.
const TAKE_KEYS: [(&str, usize); 16] = [
    ("supabase", 1),
    ("sqlcmd", 0),
    ("openssl", 1),
    ("vault", 1),
    ("op", 1),
    ("security", 1),
    ("redis-cli", 0),
    ("mysql", 0),
    ("mysqldump", 0),
    ("mysqladmin", 0),
    ("mariadb", 0),
    ("mongosh", 0),
    ("sshpass", 0),
    ("ldapsearch", 0),
    ("htpasswd", 0),
    ("chpasswd", 0),
];

/// These get one only in `-p`, `-P` or `-N`, and what they do otherwise is worth reading.
const TAKE_KEYS_IN_P: [&str; 5] = ["zip", "unzip", "7z", "7za", "ssh-keygen"];

/// Their words are what is searched for or said, and nothing is given to a name there.
const ONLY_SAY: [&str; 8] = ["rg", "grep", "egrep", "fgrep", "ag", "ack", "find", "fd"];

/// And so do these of git. Its settings can hold a header with a key.
const GIT_SAYS: [&str; 9] = ["commit", "grep", "log", "tag", "show", "diff", "notes", "stash", "merge"];

/// What is done with a secret or a sign-in.
const DOES: [&str; 14] = [
    "set", "put", "create", "add", "generic", "list", "get", "delete", "remove", "edit", "login", "logout", "status",
    "refresh",
];

const WEB: [&str; 5] = ["curl", "wget", "http", "https", "xh"];

/// Others run behind them.
const BEFORE: [&str; 9] = ["sudo", "env", "time", "npx", "bunx", "exec", "command", "nohup", "doas"];

/// `command`: one line.
fn without_keys(command: &str) -> String {
    let parts = parts(command);
    let all: Vec<_> = parts.iter().map(|it| Part::of(it.0)).collect();
    let mut said = String::new();
    for (n, (text, end)) in parts.iter().enumerate() {
        // What is piped into a sign-in is the key.
        let piped = parts[n..].iter().zip(&all[n + 1..]).take_while(|it| it.0.1.trim_matches(' ') == "|");
        let first = if piped.map(|it| it.1).any(|it| it.signs_in.is_some()) {
            Some(all[n].signs_in.clone().unwrap_or_else(|| all[n].program.to_owned()))
        } else {
            all[n].signs_in.clone()
        };
        match first {
            Some(first) => said.push_str(&first),
            None => said.push_str(&all[n].cleaned(text)),
        }
        match end.trim() {
            "" => {}
            ";" => said.push_str("; "),
            end => said.push_str(&format!(" {end} ")),
        }
    }
    said.trim_end().into()
}

/// The commands of a line, each with what stands between it and the next one.
fn parts(line: &str) -> Vec<(&str, &str)> {
    let (mut all, mut from, mut quote, mut skips) = (vec![], 0, None, 0);
    for (at, c) in line.char_indices() {
        if at < skips {
            continue;
        }
        match quote {
            Some('"') if c == '\\' => skips = at + 1 + line[at + 1..].chars().next().map_or(0, char::len_utf8),
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '\\' => skips = at + 1 + line[at + 1..].chars().next().map_or(0, char::len_utf8),
            None if c == '"' || c == '\'' => quote = Some(c),
            None if matches!(c, '|' | ';' | '&') => {
                // `2>&1` and `&>` say where words go.
                if c == '&' && (line[..at].ends_with('>') || line[at + 1..].starts_with('>')) {
                    continue;
                }
                let end = at + line[at..].find(|it| !matches!(it, '|' | ';' | '&')).unwrap_or(line.len() - at);
                all.push((line[from..at].trim(), &line[at..end]));
                (from, skips) = (end, end);
            }
            None => {}
        }
    }
    all.push((line[from..].trim(), ""));
    all
}

/// The words of one command as they were typed, with their quotes.
fn words(text: &str) -> Vec<&str> {
    let (mut all, mut from, mut quote, mut skips) = (vec![], None, None, 0);
    for (at, c) in text.char_indices() {
        if c == ' ' && quote.is_none() && at >= skips {
            all.extend(from.take().map(|from| &text[from..at]));
            continue;
        }
        from.get_or_insert(at);
        if at < skips {
            continue;
        }
        match quote {
            Some(open) if c == open => quote = None,
            Some('\'') => {}
            _ if c == '\\' => skips = at + 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8),
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
    }
    all.extend(from.map(|from| &text[from..]));
    all
}

struct Part<'a> {
    program: &'a str,
    /// Nothing in it is given to a name.
    says: bool,
    /// It signs in or writes a key: these words of it can be shown.
    signs_in: Option<String>,
}

impl<'a> Part<'a> {
    fn of(text: &'a str) -> Self {
        let all = words(text);
        let sets = |it: &&&str| {
            BEFORE.contains(*it)
                || it.starts_with('-')
                || it.split_once('=').is_some_and(|it| it.0.chars().all(|c| c.is_alphanumeric() || c == '_'))
        };
        let behind = all.iter().take_while(sets).count().min(all.len().saturating_sub(1));
        let Some(first) = all.get(behind) else { return Self { program: "", says: false, signs_in: None } };
        let program = first.rsplit(['/', '\\']).next().unwrap_or(first).trim_end_matches(".exe");
        let says = ONLY_SAY.contains(&program)
            || program == "git"
                && all.iter().any(|it| GIT_SAYS.contains(it))
                && !text.to_lowercase().contains("extraheader");
        let mut it = Self { program, says, signs_in: None };
        if says {
            return it;
        }
        let rest = &all[behind + 1..];
        // Only plain words: one after an option can be what is given to it.
        let plain =
            |it: &&&str| it.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == ':') && !it.starts_with('-');
        let names: Vec<_> = rest.iter().take_while(plain).copied().collect();
        let bare: Vec<_> = rest.iter().filter(plain).copied().collect();
        let is = |n: usize| {
            let next = bare.get(n + 1).copied().unwrap_or_default();
            match bare[n] {
                "login" | "log-in" | "signin" | "sign-in" | "logon" | "config:set" => 1,
                "auth" | "configure" => 1 + usize::from(DOES.contains(&next)),
                "config" | "credentials" if ["set", "add", "create"].contains(&next) => 2,
                "kv" if ["put", "patch"].contains(&next) => 2,
                it if ["secret", "password", "authtoken"].iter().any(|one| it.contains(one)) => {
                    1 + usize::from(DOES.contains(&next))
                }
                _ => 0,
            }
        };
        let signs = (0..bare.len()).map(|n| (n, is(n))).find(|it| it.1 > 0);
        let pipes = rest.iter().any(|it| it.starts_with("--") && (it.ends_with("-stdin") || *it == "--with-token"));
        let known = TAKE_KEYS.iter().find(|it| it.0 == program);
        let in_p = TAKE_KEYS_IN_P.contains(&program)
            && rest.iter().any(|it| it.starts_with('-') && it[1..].starts_with(['p', 'P', 'N']));
        let shows = |more: &[&str]| Some([&[program], more].concat().join(" "));
        it.signs_in = match (signs, known) {
            // With an option between them only those that say what it does.
            (Some((n, long)), _) if names.len() >= n + long => shows(&names[..n + long]),
            (Some((n, long)), _) => shows(&bare[n..n + long]),
            (None, Some((_, many))) => shows(&names[..names.len().min(*many)]),
            (None, None) if in_p => shows(&[]),
            (None, None) if pipes => shows(&names),
            _ => None,
        };
        it
    }

    fn cleaned(&self, text: &str) -> String {
        let (web, says) = (WEB.contains(&self.program), self.says);
        let all = words(text);
        // Who gives a name gives a password beside it.
        let with_name = all.iter().any(|it| ["-u", "-U", "--user", "--username"].contains(it));
        let (mut said, mut follows, mut runs, mut equals) = (vec![], false, false, false);
        for (n, word) in all.iter().copied().enumerate() {
            let bare = word.trim_matches(['"', '\'']);
            // `$TOKEN` is where it stands and not what it is.
            let stands = bare.starts_with('$') && !word.starts_with('\'');
            if std::mem::take(&mut follows) && !stands && !word.starts_with('-') {
                said.push(HIDDEN.into());
                continue;
            }
            // `sh -c "…"` has another command in it.
            let there = self.program == "ssh" && word.contains(' ');
            if (std::mem::take(&mut runs) || there) && word.starts_with(['"', '\'']) {
                said.push(quoted(word, without_keys));
                continue;
            }
            let option = word.starts_with('-') && !word.contains(['=', ' ', '"', '\'']);
            if option && !says {
                follows = names_a_key(word)
                    || with_name && ["-p", "-P"].contains(&word)
                    || web
                        && (["--user", "--proxy-user"].contains(&word)
                            || !word.starts_with("--") && word.ends_with(['u', 'U', 'b']))
                    || web && self.program != "curl" && word == "-a";
                runs = word.ends_with('c') && !word.starts_with("--");
                // `-uname:password`.
                if web && word.len() > 2 && ["-u", "-U", "-b"].iter().any(|it| word.starts_with(it)) {
                    said.push(format!("{}{HIDDEN}", &word[..2]));
                    continue;
                }
            }
            // `token: abc`, and the text of an object that lost its own quotes.
            let name = word.trim_matches(|c: char| !c.is_alphanumeric());
            let name = name.rsplit([':', '.']).next().unwrap_or(name);
            // `$env:A_KEY = "…"`, `setx A_KEY …`, and the words after `<<<`.
            let gives = all.get(n + 1) == Some(&"=") && names_a_key(name);
            if gives {
                said.push(word.into());
                (follows, equals) = (false, true);
                continue;
            }
            if std::mem::take(&mut equals) {
                said.push(word.into());
                follows = true;
                continue;
            }
            follows |= word == "<<<"
                || !says
                    && names_a_key(word)
                    && word.contains('_')
                    && word.chars().all(|c| c.is_ascii_uppercase() || c == '_');
            follows |= !says && bare.trim_end_matches(['"', '\'']).ends_with([':', '=']) && names_a_key(name);
            if web && let Some((name, _)) = word.split_once('=').filter(|it| ["--user", "--proxy-user"].contains(&it.0))
            {
                said.push(format!("{name}={HIDDEN}"));
                continue;
            }
            said.push(quoted(word, |it| {
                let whole = it.len() == word.len();
                cleaned(it, says, !whole || web)
            }));
        }
        said.join(" ")
    }
}

/// What `does` makes of what stands in the quotes around all of it.
fn quoted(word: &str, does: impl Fn(&str) -> String) -> String {
    let Some(open) = word.chars().next().filter(|it| ['"', '\''].contains(it)) else { return does(word) };
    let within = &word[1..];
    match within.strip_suffix(open).filter(|it| open == '\'' || !it.contains('"') || it.contains("\\\"")) {
        Some(within) => format!("{open}{}{open}", does(within)),
        None if within.contains(open) => does(word),
        // Its end was cut off.
        None => format!("{open}{}", does(within)),
    }
}

/// `says`: nothing in it is given to a name. `colon`: also `name:value` without a space.
fn cleaned(text: &str, says: bool, colon: bool) -> String {
    let (mut said, mut rest, mut before) = (String::new(), text, ' ');
    let of_name = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    while let Some(c) = rest.chars().next() {
        if !of_name(before) {
            let end = rest.find([' ', '"', '\'', '<', '>', '`', '(', ')', '\t']).unwrap_or(rest.len());
            let word = &rest[..end];
            if let Some(it) = address(word) {
                said.push_str(&it);
                rest = &rest[end..];
                before = 'x';
                continue;
            }
            let name = &rest[..rest.find(|c| !of_name(c)).unwrap_or(rest.len())];
            if !name.is_empty() {
                let after = &rest[name.len()..];
                if !says
                    && names_a_key(name)
                    && let Some((shown, left)) = given(after, colon, text.starts_with(rest))
                {
                    said.push_str(name);
                    said.push_str(&shown);
                    rest = left;
                    before = ' ';
                    continue;
                }
                // Of a path only what nothing else can be.
                let path = ['/', '\\', '.'].contains(&before) || after.starts_with(['/', '\\', '.']);
                let key = begins_as_a_key(name) || !path && looks_like_a_key(name);
                said.push_str(if key { HIDDEN } else { name });
                rest = after;
                before = 'x';
                continue;
            }
        }
        said.push(c);
        before = c;
        rest = &rest[c.len_utf8()..];
    }
    said
}

/// What stands there in the place of what is given to a name, and what comes behind it. Nothing when nothing is given.
/// `first`: the name begins these words.
fn given(after: &str, colon: bool, first: bool) -> Option<(String, &str)> {
    let quotes = after.len() - after.trim_start_matches(['\\', '"', '\'', ']']).len();
    let blank = |at: usize| at + after[at..].len() - after[at..].trim_start().len();
    let sign = blank(quotes);
    let is = after[sign..].chars().next().filter(|it| ['=', ':'].contains(it))?;
    let from = blank(sign + 1);
    let value = &after[from.min(after.len())..];
    // `a::b`, `x://`, and "token:check" of a script.
    let gives = match is {
        '=' => true,
        ':' => !value.starts_with([':', '/']) && (colon || quotes > 0),
        _ => false,
    };
    if !gives || value.is_empty() {
        return None;
    }
    let shown = &after[..from];
    if value.starts_with('$') {
        return None;
    }
    let bare = value.trim_start_matches('\\');
    if let Some(open) = bare.chars().next().filter(|it| ['"', '\''].contains(it)) {
        let left = bare[1..].split_once(open).map_or("", |it| it.1);
        // Within other quotes its own stay, so that one still sees where it ends.
        return Some((
            if quotes > 0 { format!("{shown}{open}{HIDDEN}{open}") } else { format!("{shown}{HIDDEN}") },
            left,
        ));
    }
    if is == ':' {
        let how = value.split_once(' ').filter(|it| ["bearer", "basic", "token"].contains(&&*it.0.to_lowercase()));
        let how = how.map_or(String::new(), |it| format!("{} ", it.0));
        // The end of quotes that began before the name.
        let end = value.len() - usize::from(value.ends_with(['"', '\'']));
        return Some((format!("{shown}{how}{HIDDEN}"), &value[end..]));
    }
    let end = if first { value.find('&') } else { value.find([' ', '&', '"', '\'']) };
    Some((format!("{shown}{HIDDEN}"), &value[end.unwrap_or(value.len())..]))
}

/// An address without who signs in there, with the names of its query alone and without what looks like a key on its way.
fn address(word: &str) -> Option<String> {
    let (scheme, rest) = match word.split_once("://") {
        Some((scheme, rest)) if !scheme.contains(['?', '/']) => (&word[..scheme.len() + 3], rest),
        // `localhost:3000/a?token=…`
        _ if word.split_once('?').is_some_and(|it| !it.0.is_empty() && it.1.contains('=')) => ("", word),
        _ => return None,
    };
    let (way, more) = rest.split_at(rest.find(['?', '#']).unwrap_or(rest.len()));
    let (place, way) = way.split_at(way.find('/').unwrap_or(way.len()));
    let mut said = scheme.to_owned();
    said.push_str(&place.rsplit_once('@').map_or(place.to_owned(), |it| format!("{HIDDEN}@{}", it.1)));
    // Who has such an address may write there: it is a key itself.
    let mut hook = place.contains("hook");
    for (n, step) in way.split('/').enumerate().skip(1) {
        if hook && n > 1 {
            said.push_str(&format!("/{HIDDEN}"));
            break;
        }
        hook |= step.to_lowercase().contains("hook");
        let key = step.split([':', '=', ';', ',', '.', '~']).any(|it| begins_as_a_key(it) || looks_like_a_key(it));
        said.push_str(&format!("/{}", if key { HIDDEN } else { step }));
    }
    let (query, end) = more.split_once('#').unwrap_or((more, ""));
    for (n, it) in query.trim_start_matches('?').split('&').filter(|it| !it.is_empty()).enumerate() {
        said.push(if n == 0 { '?' } else { '&' });
        let name = it.split('=').next().unwrap_or("");
        let key = !it.contains('=') || looks_like_a_key(name);
        said.push_str(&if key { HIDDEN.into() } else { format!("{name}={HIDDEN}") });
    }
    if !end.is_empty() {
        said.push('#');
        said.push_str(if end.contains('=') || looks_like_a_key(end) { HIDDEN } else { end });
    }
    Some(said)
}

/// Whether what is given to this name is one.
fn names_a_key(name: &str) -> bool {
    const IN_IT: [&str; 14] = [
        "password",
        "passwort",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "credential",
        "cookie",
        "authorization",
        "extraheader",
        "bearer",
    ];
    const AT_ITS_END: [&str; 10] = ["-otp", "_key", "-key", "_pass", "-pass", "_pwd", "-pwd", "_auth", "-auth", "_pat"];
    const ALONE: [&str; 7] = ["key", "pass", "pwd", "pat", "auth", "otp", "accesskey"];
    let name = name.trim_start_matches('-').to_lowercase();
    // How many of them, and where one lies.
    let name = name.replace("tokens", "").replace("tokeniz", "");
    if ["-file", "_file", "-path", "_path", "-dir", "_dir"].iter().any(|it| name.ends_with(it))
        || name.starts_with("no-")
    {
        return false;
    }
    IN_IT.iter().any(|it| name.contains(it))
        || AT_ITS_END.iter().any(|it| name.ends_with(it))
        || ALONE.contains(&&*name)
}

/// As the keys of the large services begin.
fn begins_as_a_key(word: &str) -> bool {
    const BEGIN: [&str; 15] = [
        "sk-",
        "sk_",
        "pk_",
        "rk_",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "glpat-",
        "xox",
        "akia",
        "aiza",
        "eyj",
        "npm_",
    ];
    let small = word.to_lowercase();
    word.len() >= 12 && BEGIN.iter().any(|it| small.starts_with(it)) && !small.starts_with("npm_config")
}

/// Letters and digits in no order, as nobody names a file. A commit is as long as 40 of them at most.
fn looks_like_a_key(word: &str) -> bool {
    let count = |is: fn(&char) -> bool| word.chars().filter(is).count();
    let digits = count(char::is_ascii_digit);
    let (low, high) = (count(char::is_ascii_lowercase), count(char::is_ascii_uppercase));
    begins_as_a_key(word)
        || word.len() >= 16 && digits >= 3 && low + high >= 3 && (low > 0 && high > 0 || word.len() > 40)
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, shown_command, without_keys};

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
            let shown = shown_command(command);
            if shown != says {
                wrong.push(format!("{command}\n    shows {shown}\n    not   {says}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        let long = format!("printf '{}' > a.txt", "\u{e4} ".repeat(100_000));
        assert!((LONGEST - 1..=LONGEST).contains(&shown_command(&long).chars().count()));
    }

    /// Pieces of commands in every order of three, also with quotes that never end: nothing breaks, and no key that is given to
    /// something stands there.
    #[test]
    fn no_order_of_words_breaks_it_or_shows_what_was_given_to_a_name() {
        let gives = [
            "--token XYZ",
            "--token=XYZ",
            "--password 'XYZ b'",
            "A_KEY=XYZ",
            "A_KEY=\"XYZ b\"",
            "-H \"Cookie: a=XYZ\"",
            "-H 'Authorization: Basic XYZ'",
            "https://XYZ@a.example/b",
            "\"https://a:XYZ@a.example/?b=XYZ#c=XYZ\"",
            "https://hooks.a.example/b/XYZ/XYZ",
            "'{\"secret\": \"XYZ\"}'",
            "| docker login -p XYZ",
            "&& vault kv put a b=XYZ",
        ];
        let beside = [
            "",
            "\"",
            "'",
            "|",
            "&&",
            ";",
            "\\",
            "\\\"",
            "$(",
            ")",
            "\u{e4}=\u{1f600}",
            "token \u{e4}",
            "-",
            "--",
            "=",
            ":",
            "://",
            "?",
            "#",
            "@",
            "curl",
            "sh -c",
            "sudo",
            "echo",
            "a b",
            "-u",
            "-c",
            "<",
            "&",
        ];
        for a in beside {
            for b in beside {
                for c in beside {
                    _ = without_keys(&format!("{a} {b}{c}"));
                }
                for gives in gives {
                    _ = without_keys(&format!("{a}{gives}{b}"));
                    // With whole words beside it.
                    let whole = |it: &str| !it.contains(['"', '\'', '\\', '$', '=', ':', '?', '#', '@']);
                    if whole(a) && whole(b) {
                        let command = format!("run {a} {gives} {b}");
                        let shown = without_keys(&command);
                        assert!(!shown.contains("XYZ"), "{command}: {shown}");
                    }
                }
            }
        }
    }
}
