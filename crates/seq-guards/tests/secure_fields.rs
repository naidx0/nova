//! #846: a field that takes a key, a token, a secret or a password is a secure `TextField` (bullets, no copy or cut,
//! its buffer zeroed). The convention the scan reads: such a field names what it takes, in its placeholder or in the
//! binding it is built into (`let key = cx.new(|cx| TextField::new("Optional for a local server", ..))`), so a new
//! key form is found by what it takes, not from a list. Every `TextField::new(..)` under native/ that names one must
//! have `.secure()` in its builder chain; a `TextArea` has no secure mode, so one that names one fails outright.
//! A helper that builds a plain field from a placeholder parameter is checked at its callers. Comment lines, the
//! bodies of test modules and test files (`tests.rs`, `*_tests.rs`) are skipped.

use std::path::Path;

const SECRETS: [&str; 6] = [
    "key",
    "token",
    "secret",
    "password",
    "passphrase",
    "passcode",
];

/// Whether `text` names a secret: one of [`SECRETS`] as a whole word ("API key", `api_key`), not inside another
/// word ("keys", "monkey", "keyboard").
fn names_secret(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| SECRETS.contains(&w.to_ascii_lowercase().as_str()))
}

/// The index of the `)` that closes the call whose arguments start at `open`, past nested calls and string literals.
fn close_of(src: &str, open: usize) -> Option<usize> {
    let (mut depth, mut in_str, mut escaped) = (1, false, false);
    for (i, c) in src[open..].char_indices() {
        match (in_str, c) {
            (true, _) if escaped => escaped = false,
            (true, '\\') => escaped = true,
            (_, '"') => in_str = !in_str,
            (false, '(' | '[' | '{') => depth += 1,
            (false, ')' | ']' | '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The first argument of a call's argument text (up to its first top-level comma).
fn first_arg(args: &str) -> &str {
    let mut depth = 0;
    for (i, c) in args.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return &args[..i],
            _ => {}
        }
    }
    args
}

/// The method names chained onto a call, from `rest` (the text after its closing `)`): `.pill().secure()`.
fn chain(mut rest: &str) -> Vec<&str> {
    let mut names = vec![];
    while let Some(after) = rest.trim_start().strip_prefix('.') {
        let Some(paren) = after.find('(') else { break };
        let name = after[..paren].trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            break;
        }
        names.push(name);
        let Some(close) = close_of(after, paren + 1) else {
            break;
        };
        rest = &after[close + 1..];
    }
    names
}

/// `src` with each `#[cfg(test)] mod x { .. }` blanked, newlines kept; a `mod x;` line and the code after it stay.
fn strip_tests(src: &str) -> String {
    let mut out = src.as_bytes().to_vec();
    for (i, _) in src.match_indices("#[cfg(test)]") {
        let rest = src[i + 12..].trim_start();
        let open = rest
            .find(['{', ';'])
            .filter(|&b| rest.starts_with("mod ") && rest[b..].starts_with('{'));
        if let Some(close) = open.and_then(|b| close_of(src, src.len() - rest.len() + b + 1)) {
            out[i..=close]
                .iter_mut()
                .filter(|b| **b != b'\n')
                .for_each(|b| *b = b' ');
        }
    }
    String::from_utf8(out).unwrap()
}

/// Helpers that build a plain field from a placeholder parameter (`fn field(placeholder: &str, ..)` with
/// `TextField::new(placeholder, ..)`): their callers are checked by what they pass.
fn helpers(src: &str) -> Vec<String> {
    let src = &strip_tests(src);
    let found = src.match_indices("TextField::new(").filter_map(|(i, _)| {
        let close = close_of(src, i + 15)?;
        let arg = first_arg(&src[i + 15..close]).trim().split('.').next()?;
        let f = src[..i].rfind("fn ")?;
        let sig = &src[f..f + src[f..].find('{')?];
        let name = sig[3..].split(['(', '<']).next()?.trim().to_string();
        let param = !arg.is_empty() && arg.chars().all(|c| c.is_alphanumeric() || c == '_');
        (param && sig.contains(&format!("{arg}:")) && !chain(&src[close + 1..]).contains(&"secure"))
            .then_some(name)
    });
    found.collect()
}

/// The secure fields that name a secret, and the line numbers of those that are not secure (a plain helper's
/// callers by their arguments before any closure); test modules skipped. The binding is the statement up to the
/// call, across lines.
fn scan(src: &str, helpers: &[String]) -> (usize, Vec<usize>) {
    let src = &strip_tests(src);
    let (mut secure, mut plain) = (0, vec![]);
    let ctors = ["TextField::new(", "TextArea::new("].map(String::from);
    for ctor in ctors
        .into_iter()
        .chain(helpers.iter().map(|h| format!("{h}(")))
    {
        let helper = !ctor.ends_with("::new(");
        for (i, _) in src.match_indices(ctor.as_str()) {
            let line_start = src[..i].rfind('\n').map_or(0, |n| n + 1);
            let stmt = src[..i].rfind([';', '{', '}']).map_or(0, |n| n + 1);
            let lines = src[stmt..i]
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"));
            let binding = lines.collect::<Vec<_>>().join(" ");
            let open = i + ctor.len();
            let Some(close) = close_of(src, open) else {
                continue;
            };
            let args = if helper {
                src[open..close].split('|').next().unwrap()
            } else {
                first_arg(&src[open..close])
            };
            let not_call = src[..i].ends_with("fn ")
                || src[..i].ends_with(|c: char| c == '.' || c == '_' || c.is_alphanumeric());
            if (helper && not_call)
                || src[line_start..i].trim_start().starts_with("//")
                || !(names_secret(&binding) || names_secret(args))
            {
                continue;
            }
            if ctor == "TextField::new(" && chain(&src[close + 1..]).contains(&"secure") {
                secure += 1;
            } else {
                plain.push(src[..i].matches('\n').count() + 1);
            }
        }
    }
    (secure, plain)
}

fn walk(dir: &Path, base: &Path, files: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if !matches!(name.as_str(), "vendor" | "target" | "tests") {
                walk(&p, base, files);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            let f = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((f, std::fs::read_to_string(&p).unwrap()));
        }
    }
}

/// The controls: planted plain key, token and password fields are caught (by placeholder and by binding); secure
/// ones, fields that name no secret, comments and test modules are not.
#[test]
fn flags_a_plain_key_field_and_passes_the_rest() {
    for (src, want) in [
        (
            r#"let f = TextField::new("Paste the API key", Role::BODY, cx);"#,
            (0, 1),
        ),
        (
            r#"let key = cx.new(|cx| TextField::new("Optional for a local server", Role::BODY, cx));"#,
            (0, 1),
        ),
        (
            r#"let t = cx.new(|cx| TextField::new("Paste the token", Role::BODY, cx).pill());"#,
            (0, 1),
        ),
        (
            r#"let a = TextArea::new("Your password", style, cx);"#,
            (0, 1),
        ),
        (
            r#"let f = TextField::new("Paste the API key", Role::BODY, cx).secure();"#,
            (1, 0),
        ),
        (
            r#"let key = cx.new(|cx| TextField::new(format!("Key {n} (new)"), Role::BODY, cx).pill().secure());"#,
            (1, 0),
        ),
        (
            r#"let name = cx.new(|cx| TextField::new("Name", Role::BODY, cx));"#,
            (0, 0),
        ),
        (
            r#"let keys = TextField::new("Keyboard shortcut, monkey", Role::BODY, cx);"#,
            (0, 0),
        ),
        (
            r#"    // TextField::new("Paste the API key", ..) in a comment"#,
            (0, 0),
        ),
        (
            "#[cfg(test)]\nmod tests { fn t() { TextField::new(\"Paste the API key\", r, cx); } }",
            (0, 0),
        ),
    ] {
        assert_eq!(
            scan(src, &helpers(src)),
            (want.0, if want.1 == 1 { vec![1] } else { vec![] }),
            "{src}"
        );
    }
    // A `mod x;` line skips nothing after it; a plain helper's caller, a binding on the line above and a file
    // helper whose placeholder parameter is passed a key are caught.
    for (src, line) in [
        ("#[cfg(test)]\nmod tests;\nlet f = TextField::new(\"API key\", r, cx);", 3),
        ("fn field(cx: &mut App, placeholder: &str) -> E {\n    cx.new(|cx| TextField::new(placeholder.to_string(), r, cx))\n}\nlet k = field(cx, \"API key\");", 4),
        ("let key =\n    cx.new(|cx| TextField::new(\"Optional\", r, cx));", 2),
    ] {
        assert_eq!(scan(src, &helpers(src)), (0, vec![line]), "{src}");
    }
}

#[test]
fn every_key_and_token_field_is_secure() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    walk(&base.join("native"), &base, &mut files);
    let helpers: Vec<String> = files.iter().flat_map(|(_, src)| helpers(src)).collect();
    // Where's, the automations store's and the overlays' prompt field helpers.
    assert!(
        helpers.len() >= 3,
        "the scan finds the placeholder helpers: {helpers:?}"
    );
    let (mut secure, mut plain) = (0, vec![]);
    for (f, src) in &files {
        let (s, lines) = scan(src, &helpers);
        secure += s;
        plain.extend(lines.into_iter().map(|l| format!("{f}:{l}")));
    }
    assert!(plain.is_empty(), "a field that takes a key, token, secret or password is TextField::new(..).secure(): {plain:?}");
    // The Providers key form, the Add provider card's Key and Tools' paste-a-token field.
    assert!(
        secure >= 3,
        "the scan finds the key and token fields it guards: {secure}"
    );
}
