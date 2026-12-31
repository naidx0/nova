//! What a step said, as its last lines stand under it without a press: without its keys. A command has rules of its own. Here
//! much is code and prose, so a name has to say that a value is a key, or the value itself begins as those of a large
//! service do. A commit and a path stay.

use super::{HIDDEN, address, begins_as_a_key, looks_like_a_key, names_a_key};

/// One line of a page shows no more of one.
const LONGEST: usize = 1_000;

/// These lines of `out` as somebody may read them who looks over a shoulder. They are parts of it.
pub fn shown_lines<'a>(out: &str, lines: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let blocks = blocks(out);
    let within = |line: &str| {
        let at = (line.as_ptr() as usize).checked_sub(out.as_ptr() as usize);
        at.is_some_and(|at| blocks.iter().any(|it| (it.0..it.1).contains(&at)))
    };
    lines.into_iter().map(|line| if within(line) { HIDDEN.into() } else { shown_line(line) }).collect()
}

/// Where the letters of a key stand that has its name over it and under it, in lines of their own.
fn blocks(out: &str) -> Vec<(usize, usize)> {
    let mut all = vec![];
    if !out.contains(" KEY-----") {
        return all;
    }
    let heads = |line: &str, how: &str| {
        let line = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '+' | '"' | '\'' | ','));
        line.strip_prefix(how).and_then(|it| it.strip_suffix(" KEY-----")).is_some_and(|it| it.len() < 40)
    };
    // Its letters, and what some of them say before those: `Proc-Type: 4,ENCRYPTED`.
    let of_it = |line: &str| {
        let line = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '+' | '-' | '"' | '\'' | ','));
        line.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
            || line.split_once(": ").is_some_and(|it| it.0.contains('-') && !it.0.contains(' '))
    };
    let (mut at, mut within, mut since) = (0, false, 0);
    for line in out.split_inclusive('\n') {
        let end = at + line.len();
        // `-----BEGIN` of a change that takes it away has one more.
        let taken = line.strip_prefix('-').unwrap_or(line);
        let is = |how| heads(line, how) || heads(taken, how);
        if is("-----BEGIN ") {
            within = true;
        } else if is("-----END ") {
            // Its beginning may lie before what is kept of all this.
            if !within && since < at {
                all.push((since, at));
            }
            (within, since) = (false, end);
        } else if !of_it(line) {
            (within, since) = (false, end);
        } else if within {
            all.push((at, end));
        }
        at = end;
    }
    all
}

/// One line that a step said.
pub fn shown_line(line: &str) -> String {
    let end = line.char_indices().nth(LONGEST).map_or(line.len(), |it| it.0);
    let line = &line[..end];
    // Nothing but a key: what `openssl rand` and the like say.
    let bare = line.trim().trim_matches(['"', '\'', '+', '-']);
    let letters = |it: char| it.is_ascii_alphanumeric() || matches!(it, '+' | '/' | '=' | '_' | '-');
    // In the middle `=` gives something to a name.
    let ends = bare.trim_end_matches('=').contains('=');
    if bare.len() >= 20 && !ends && bare.chars().all(letters) && !bare.starts_with('/') && looks_like_a_key(bare) {
        let both = |is: fn(&char) -> bool| bare.chars().any(|it| is(&it));
        if both(char::is_ascii_lowercase) && both(char::is_ascii_uppercase) {
            return line.replacen(bare, HIDDEN, 1);
        }
    }
    // All of one in one line, with `\\n` in it.
    if let Some(at) = line.find(" KEY-----").map(|at| at + " KEY-----".len())
        && line[..at].rsplit_once("-----BEGIN ").is_some_and(|it| !it.1.contains(['[', '(', '|', '*', '\\']))
        && line[at..].trim_matches(['"', '\'', ',', ' ']).len() > 8
    {
        let end = line[at..].find("-----END ").map_or("", |it| &line[at + it..]);
        return format!("{}{HIDDEN}{end}", &line[..at]);
    }
    let of_name = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let (mut said, mut rest, mut before) = (String::new(), line, ' ');
    while let Some(c) = rest.chars().next() {
        if of_name(before) || !of_name(c) {
            said.push(c);
            before = c;
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let word = &rest[..rest.find([' ', '\t', '"', '\'', '`', '<', '>', '(', ')', ',']).unwrap_or(rest.len())];
        if let Some(it) = Some(word).filter(|it| holds_a_key(it)).and_then(address) {
            said.push_str(&it);
            (rest, before) = (&rest[word.len()..], 'x');
            continue;
        }
        let name = &rest[..rest.find(|c| !of_name(c)).unwrap_or(rest.len())];
        let whole = &rest[..rest.find(|c| !of_name(c) && c != '.').unwrap_or(rest.len())];
        let known = begins_as_a_key(name) || BEGIN.iter().any(|it| whole.starts_with(it)) && whole.len() >= 12;
        if known && whole.chars().any(|it| it.is_ascii_digit()) {
            // One with points in it has three parts.
            let end = whole.trim_end_matches('.').len();
            said.push_str(HIDDEN);
            (rest, before) = (&rest[end..], 'x');
            continue;
        }
        said.push_str(name);
        let after = &rest[name.len()..];
        (rest, before) = (after, 'x');
        // `src/password: …` is a file.
        if !after.starts_with('=') && is_in_a_path(&said, name) {
            continue;
        }
        if let Some((between, value)) = given(line, name, after) {
            said.push_str(&after[..between]);
            said.push_str(HIDDEN);
            (rest, before) = (&after[between + value..], ' ');
        }
    }
    said
}

fn is_in_a_path(said: &str, name: &str) -> bool {
    let before = &said[..said.len() - name.len()];
    // `\npassword: …` in one line of code or JSON is the beginning of a line.
    let begins = name.strip_prefix(['n', 'r', 't']).is_some_and(|it| matches!(names(it), Names::A));
    before.ends_with('/') || before.ends_with('\\') && !begins
}

/// Who signs in there, or what its query gives to a name.
fn holds_a_key(word: &str) -> bool {
    let Some((_, rest)) = word.split_once("://") else { return false };
    let place = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let query = rest.split_once(['?', '#']).map_or("", |it| it.1);
    let gives = |it: &str| {
        it.split_once('=')
            .is_some_and(|(name, value)| !value.is_empty() && (names_a_key(name) || looks_like_a_key(value)))
    };
    place.contains('@')
        || rest.to_lowercase().contains("hook") && rest.split('/').any(|it| it.len() >= 16)
        || query.split(['&', '#']).any(gives)
        || rest.split(['/', '?', ':']).any(begins_as_a_key)
}

/// How others begin that a command does not look for.
const BEGIN: [&str; 3] = ["SG.", "whsec_", "hf_"];

/// What a value is when nothing is given: a kind of code, or how it stands.
const NO_KEYS: [&str; 42] = [
    "string",
    "str",
    "text",
    "varchar",
    "bytes",
    "number",
    "int",
    "integer",
    "bool",
    "boolean",
    "true",
    "false",
    "null",
    "none",
    "nil",
    "undefined",
    "any",
    "object",
    "required",
    "optional",
    "missing",
    "invalid",
    "expired",
    "valid",
    "ok",
    "set",
    "unset",
    "empty",
    "not",
    "no",
    "yes",
    "is",
    "must",
    "failed",
    "passed",
    "changed",
    "hidden",
    "redacted",
    "default",
    "unknown",
    "found",
    "self",
];

/// What `_key` has before it when it opens nothing.
const OPENS_NOTHING: [&str; 20] = [
    "primary",
    "foreign",
    "sort",
    "cache",
    "partition",
    "public",
    "object",
    "row",
    "group",
    "unique",
    "hot",
    "short",
    "lookup",
    "map",
    "react",
    "index",
    "order",
    "storage",
    "translation",
    "any",
];

/// A name that says something about a key and is none: `token_type`, `passwordInput`.
const ABOUT: [&str; 28] = [
    "count",
    "type",
    "url",
    "uri",
    "name",
    "len",
    "length",
    "limit",
    "ttl",
    "kind",
    "field",
    "expires",
    "expires_in",
    "expires_at",
    "endpoint",
    "regex",
    "pattern",
    "error",
    "prompt",
    "label",
    "input",
    "policy",
    "reset",
    "test",
    "tests",
    "store",
    "method",
    "service",
];

enum Names {
    Nothing,
    /// `key`, `pass`: only a value that looks like one.
    Perhaps,
    A,
}

fn names(name: &str) -> Names {
    const TOGETHER: [&str; 6] = ["accountkey", "accesskey", "privatekey", "secretkey", "signingkey", "encryptionkey"];
    let small = name.trim_matches('-').to_lowercase();
    if small.contains("cost")
        || small.starts_with("requestauthorization")
        || small.starts_with("publickey")
        || ABOUT.iter().any(|it| small.ends_with(it))
        || small.strip_suffix("key").is_some_and(|it| OPENS_NOTHING.contains(&it.trim_end_matches(['_', '-'])))
        || OPENS_NOTHING.iter().any(|it| small.ends_with(&format!("_{it}_key")))
    {
        return Names::Nothing;
    }
    match &*small {
        "key" | "pass" | "auth" | "pat" => Names::Perhaps,
        it if names_a_key(it) || TOGETHER.iter().any(|one| it.contains(one)) => Names::A,
        _ => Names::Nothing,
    }
}

/// How far behind this name something begins that is given to it, and how long that is. Nothing when nothing is.
fn given(line: &str, name: &str, after: &str) -> Option<(usize, usize)> {
    let is = names(name);
    if matches!(is, Names::Nothing) {
        return None;
    }
    let skip = |at: usize, of: &[char]| at + after[at..].len() - after[at..].trim_start_matches(of).len();
    let blank = [' ', '\t'];
    let quotes = skip(0, &['"', '\'', '\\', ']']);
    let at = skip(quotes, &blank);
    let sign = ["=>", "->", ":=", "=", ":"].into_iter().find(|it| after[at..].starts_with(it));
    let Some(sign) = sign else { return follows(line, name, after) };
    let from = skip(at + sign.len(), &blank);
    let value = after[from..].trim_end();
    if !value.contains(char::is_alphanumeric) {
        return None;
    }
    let spaces = from > at + sign.len();
    // `a::b`, `a == b`, `x://`.
    if value.is_empty() || !["=>", "->"].contains(&sign) && value.starts_with(['=', ':', '/']) && !spaces {
        return None;
    }
    // Where it lies and not what it is.
    let elsewhere = |it: &str| {
        ["$", "%", "<", "[", "{", "&", "process.", "os.", "env.", "***"].iter().any(|one| it.starts_with(one))
    };
    let digits = |it: &str| !it.is_empty() && it.chars().all(|c| c.is_ascii_digit());
    let small = name.to_lowercase();
    let counts = !["pass", "pwd", "secret", "otp"].iter().any(|it| small.contains(it));
    let may_be = |it: &str| !matches!(is, Names::Perhaps) || looks_given(it);
    let bare = value.trim_start_matches('\\');
    if let Some(open) = bare.chars().next().filter(|it| ['"', '\'', '`'].contains(it)) {
        let from = from + value.len() - bare.len() + 1;
        let within = &after[from..];
        let end = ends(within, open);
        let it = &within[..end];
        let none = it.is_empty() || elsewhere(it) || NO_KEYS.contains(&&*it.to_lowercase());
        return (!none && may_be(it)).then_some((from, end));
    }
    if elsewhere(value) {
        return None;
    }
    let first = &value[..value.find([' ', '\t']).unwrap_or(value.len())];
    let plain = first.trim_end_matches([',', ';', ')', '}', ']', '.', '|', '"', '\'', '`', '\\']);
    let known = NO_KEYS.contains(&&*plain.to_lowercase());
    // What a comment says of one.
    let says = line.trim_start_matches(['+', '-', ' ', '\t']).starts_with("//") && value.split(' ').count() > 4;
    if says && plain.chars().all(char::is_alphabetic) {
        return None;
    }
    // `Bearer …`: what comes behind that word.
    let how = ["bearer", "basic", "token", "digest", "negotiate"].contains(&&*first.to_lowercase());
    let how = if how { value.len() - value[first.len()..].trim_start().len() } else { 0 };
    // A header gives all of its line, but for how it is said.
    if ["authorization", "cookie"].iter().any(|it| small.ends_with(it)) && sign == ":" {
        if known || digits(plain) {
            return None;
        }
        if first.contains(['(', '!']) {
            return None;
        }
        // `-H "Authorization: Bearer …" https://…`
        let end = value[how..].find(['"', '\'']).unwrap_or(value.len() - how);
        return (end > 0 && !elsewhere(&value[how..])).then_some((from + how, end));
    }
    // `token:12: …`: a line of the file `token`.
    let place = value.split_once(':').is_some_and(|it| digits(it.0));
    if known || digits(plain) && counts || place && !spaces && sign == ":" || !may_be(plain) {
        return None;
    }
    // `API_KEY=…` as a shell and a file of settings have it. All behind it is the value when the line begins with it.
    let begins = line.trim_start_matches(['+', '-', ' ', '\t']);
    let begins = begins.strip_prefix("export ").or_else(|| begins.strip_prefix("set ")).unwrap_or(begins);
    if sign == "=" && !spaces && at == quotes {
        if begins.starts_with(name.trim_start_matches('-')) {
            return Some((from, value.len()));
        }
        let end = value[how..].find([' ', '&', ';', ',', '"', '\'', ')', '}']).unwrap_or(value.len() - how);
        return (end > 0).then_some((from + how, end));
    }
    // Code gives a name another name, a call or a kind.
    let declares = [
        "let ",
        "const ",
        "var ",
        "pub ",
        "fn ",
        "def ",
        "self.",
        "this.",
        "return ",
        "if ",
        "private ",
        "public ",
        "type ",
        "static ",
        "readonly ",
        "final ",
        "export ",
    ];
    let word = plain.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '.' | ':' | '?'));
    let closes = value.ends_with([';', ',', '{', '(', ')']);
    let calls =
        first.contains(['(', '[', '{', '<', '&', '|']) && (closes || value.contains(')') || value.contains('>'));
    if calls || word && (closes || declares.iter().any(|it| begins.starts_with(it))) {
        return None;
    }
    Some((from, value.len()))
}

/// `--password abc`, and `login me password abc` as `.netrc` has it.
fn follows(line: &str, name: &str, after: &str) -> Option<(usize, usize)> {
    let value = after.strip_prefix(' ')?.trim_start();
    // "Your API key is …"
    let value = value.strip_prefix("is ").map_or(value, str::trim_start);
    let from = after.len() - value.len();
    let end = value.find([' ', '"', '\'', ',', ')']).unwrap_or(value.len());
    let first = &value[..end];
    let loud = first.chars().all(|it| it.is_ascii_uppercase() || !it.is_alphanumeric());
    let gives = name.starts_with("--") || line.contains("login ") && name == "password" || looks_given(first);
    let none =
        first.is_empty() || loud || NO_KEYS.contains(&first) || first.starts_with(['-', '<', '[', '$', '{', '=']);
    (gives && !none).then_some((from, end))
}

/// Letters and digits in one word, that is no path and no number of a version.
fn looks_given(word: &str) -> bool {
    let has = |is: fn(&char) -> bool| word.chars().any(|c| is(&c));
    word.len() >= 8
        && has(char::is_ascii_digit)
        && has(char::is_ascii_alphabetic)
        && word.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '='))
}

/// Where these quotes close, or the end of the line.
fn ends(within: &str, open: char) -> usize {
    let mut skips = false;
    for (at, c) in within.char_indices() {
        if std::mem::take(&mut skips) {
            continue;
        }
        if c == open {
            // `\"` closes one that began so.
            return at;
        }
        skips = c == '\\' && !within[at + 1..].starts_with(open);
        if c == '\\' && within[at + 1..].starts_with(open) {
            return at;
        }
    }
    within.len()
}

#[cfg(test)]
mod tests {
    use super::{shown_line, shown_lines};

    /// What stands in sight without a press holds no key (#743, row 19).
    #[test]
    fn a_line_that_a_step_said_holds_no_key() {
        let mut wrong = vec![];
        for (line, says) in [
            ("API_KEY=abc", "API_KEY=***"),
            ("SHOP_API_KEY=made-up-9f8e7d", "SHOP_API_KEY=***"),
            ("+DB_PASSWORD=a b c", "+DB_PASSWORD=***"),
            ("-STRIPE_SECRET_KEY='abc'", "-STRIPE_SECRET_KEY='***'"),
            ("export GITHUB_TOKEN=abc", "export GITHUB_TOKEN=***"),
            ("DATABASE_URL=postgres://me:abc@db.example/shop", "DATABASE_URL=postgres://***@db.example/shop"),
            ("AWS_ACCESS_KEY_ID=AKIA1234EXAMPLE", "AWS_ACCESS_KEY_ID=***"),
            ("aws_secret_access_key = wJalrX/K7MDENG", "aws_secret_access_key = ***"),
            ("password: hunter", "password: ***"),
            ("  \"password\": \"a b\",", "  \"password\": \"***\","),
            (
                "{\"user\":\"me\",\"access_token\":\"abc\",\"n\":1}",
                "{\"user\":\"me\",\"access_token\":\"***\",\"n\":1}",
            ),
            ("{\\\"token\\\":\\\"abc\\\",\\\"n\\\":1}", "{\\\"token\\\":\\\"***\\\",\\\"n\\\":1}"),
            ("> Authorization: Bearer abc", "> Authorization: Bearer ***"),
            ("Authorization=Bearer abc", "Authorization=***"),
            ("curl -d Authorization=Bearer abc123def456", "curl -d Authorization=Bearer ***"),
            ("auth=Bearer abc123def456", "auth=Bearer ***"),
            ("> authorization: Basic bWU6YWJj", "> authorization: Basic ***"),
            ("> X-Api-Key: abc", "> X-Api-Key: ***"),
            ("> Cookie: sid=abc; b=c", "> Cookie: ***"),
            ("< set-cookie: sid=abc; Path=/", "< set-cookie: ***"),
            ("gho_abc123def456ghi", "***"),
            ("Logged in with github_pat_11ABC_def456.", "Logged in with ***."),
            ("token eyJhbGciOiJ1.eyJzdWIiOi1.abc-def_1 is new", "token *** is new"),
            ("aB3dE5fG7hI9jK1lM3nO5pQ=", "***"),
            ("src/pay.ts:12:const apiKey = \"abc\";", "src/pay.ts:12:const apiKey = \"***\";"),
            (".env:3:MAIL_PASSWORD=abc", ".env:3:MAIL_PASSWORD=***"),
            ("Server=db;User=me;Password=abc;Port=1", "Server=db;User=me;Password=***;Port=1"),
            ("machine a.example login me password abc", "machine a.example login me password ***"),
            ("+ ./run --token abc --all", "+ ./run --token *** --all"),
            ("remote: https://me:abc@github.com/a/b.git", "remote: https://***@github.com/a/b.git"),
            ("GET https://a.example/x?access_token=abc 200", "GET https://a.example/x?access_token=*** 200"),
            ("+    secret: 'abc',", "+    secret: '***',"),
            ("Your API key is abc123def456", "Your API key is ***"),
            ("sent with Bearer abc123def456", "sent with Bearer ***"),
            ("SG.abc123.def456ghi", "***"),
            ("  k: \"-----BEGIN PRIVATE KEY-----\\nexample==\\n\",", "  k: \"-----BEGIN PRIVATE KEY-----***"),
            ("\"a\\nSHOP_API_KEY=abc\"", "\"a\\nSHOP_API_KEY=***\""),
            ("\"a\\npassword: abc\"", "\"a\\npassword: ***"),
            ("client_secret: abc123", "client_secret: ***"),
            ("Password: 123456", "Password: ***"),
            ("  key: aB3dE5fG7", "  key: ***"),
            ("config.password = \"abc\"", "config.password = \"***\""),
            ("session_token => 'abc'", "session_token => '***'"),
        ] {
            let shown = shown_line(line);
            if shown != says {
                wrong.push(format!("{line}\n  is {shown}\n  not {says}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// "Else hashes of commits and paths go too."
    #[test]
    fn a_line_without_a_key_stays_as_it_is() {
        let lines = [
            "46 passed, 2 failed",
            "KEYS = re.compile(r\"-----BEGIN (RSA|EC) PRIVATE KEY-----\")",
            "4f0c1d2e8a9b7c6d5e4f3a2b1c0d9e8f7a6b5c4d fix: count a press once",
            "commit 4f0c1d2e8a9b7c6d5e4f3a2b1c0d9e8f7a6b5c4d",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  a.zip",
            "Digest: sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "node_modules/.pnpm/react-dom@19.0.0_react@19.0.0/node_modules/react-dom/index.js",
            "/home/shop/target/debug/deps/nova_window-5f31c92f4e58f425",
            "src\\password: 12 lines",
            "src/token.rs:12:pub fn token(at: usize) -> Token {",
            "+  const token = await getToken();",
            "+  password: string;",
            "-    token: Option<String>,",
            "+    let secret = env::var(\"SHOP\")?;",
            "+  token: process.env.TOKEN,",
            "API_KEY=$API_KEY",
            "// Nova asks for no password: it says no by itself.",
            "usage: ask NAME [--key FILE]   ask the person for one",
            "\"input_cost_per_token\": 1.25e-05,",
            "const SECRETS: [&str; 6] =",
            "\"headers\": {\"Authorization\": format!(\"Bearer {key}\")}",
            "\"token_endpoint_auth_method\": \"none\"",
            "password: ${{ secrets.PASSWORD }}",
            "if (token === null) return;",
            "assert token == other",
            "error: the token expired",
            "error[E0425]: cannot find value `token` in this scope",
            "prompt_tokens: 1200, completion_tokens: 80",
            "\"max_tokens\": 4096,",
            "token_type: bearer",
            "Token: missing",
            "PASS: TestLogin (0.00s)",
            "pass: 46",
            "key: title",
            "primary_key: true",
            "<Item key={it.id} />",
            "GET http://localhost:3000/?page=2 200 in 12 ms",
            "test talk::tests::a_token_is_asked_once ... ok",
            "Compiling token-bucket v0.1.4 (/home/shop/token-bucket)",
            "warning: unused variable: `password`",
            "      --token string   Sign in with this",
            "2026-12-31T04:17:09.123Z INFO auth: ok",
            "   12 |     let password = ask(\"Which one?\");",
            "  \"integrity\": \"sha512-aB3dE5fG7hI9jK1lM3nO5pQ==\",",
        ];
        let wrong: Vec<_> = lines.iter().map(|it| (*it, shown_line(it))).filter(|it| it.0 != it.1).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A key in lines of its own, also when what is kept of all this begins in the middle of it.
    #[test]
    fn of_a_key_in_lines_of_its_own_only_its_name_stands() {
        const HEAD: &str = "-----BEGIN OPENSSH PRIVATE KEY-----"; // an example
        let key = "ssh\n-----BEGIN OPENSSH PRIVATE KEY-----\nexample\ndef==\n-----END OPENSSH PRIVATE KEY-----\ndone";
        let shown = |out: &str| shown_lines(out, out.lines());
        assert_eq!(shown(key), ["ssh", HEAD, "***", "***", "-----END OPENSSH PRIVATE KEY-----", "done"]);
        assert_eq!(shown_lines(key, key.lines().skip(3).take(1)), ["***"]);
        assert_eq!(
            shown("example\n-----END RSA PRIVATE KEY-----\ndone"),
            ["***", "-----END RSA PRIVATE KEY-----", "done"]
        );
        assert_eq!(shown("+-----BEGIN PRIVATE KEY-----\n+example"), ["+-----BEGIN PRIVATE KEY-----", "***"]);
        assert_eq!(shown("-----BEGIN PRIVATE KEY-----\nexample\n\nIt is made.").pop().unwrap(), "It is made.");
        assert_eq!(shown("-----BEGIN CERTIFICATE-----\nexample"), ["-----BEGIN CERTIFICATE-----", "example"]);
    }

    #[test]
    fn no_order_of_signs_breaks_it() {
        let all = [
            "",
            " ",
            "\"",
            "'",
            "\\",
            "=",
            ":",
            "token",
            "password",
            "Authorization",
            "é",
            "a",
            "--",
            "@",
            "://",
            "?",
            "-----BEGIN KEY",
            "\n",
            "{",
            "sk-a1b2c3d4e5f6",
        ];
        for a in all {
            for b in all {
                for c in all {
                    for d in all {
                        let out = format!("{a}{b}{c}{d}");
                        _ = shown_lines(&out, out.lines());
                    }
                }
            }
        }
    }
}
