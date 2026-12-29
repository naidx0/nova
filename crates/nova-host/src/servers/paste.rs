//! Reads what a person pastes: a command, an address, or the config that a server publishes. What is secret in it comes
//! out beside it, and `${NAME}` stays in its place.

use crate::memory::secret;
use nova_model::servers::{Reach, is_slack_app};
use serde_json::Value;

#[derive(PartialEq)]
pub struct Pasted {
    pub name: String,
    /// Not chosen by who wrote it.
    pub guessed: bool,
    pub reach: Reach,
    pub keys: Vec<(String, String)>,
    /// The number of the person's own app at Slack.
    pub app: Option<String>,
    pub on: bool,
}

/// In VS Code's config this is the folder one works in.
pub const FOLDER: &str = "${workspaceFolder}";
const NAME: usize = 32;
const MOST: usize = 50;
const NOT_READ: &str = "Nova cannot read this. Paste a command, an address, or the config of a server.";

type Read<T> = Result<T, String>;

pub fn read(text: &str) -> Read<Vec<Pasted>> {
    let text = text.trim().trim_start_matches("```json").trim_matches('`').trim();
    if text.is_empty() {
        return Err(NOT_READ.into());
    }
    if text.starts_with('{') || text.starts_with('"') {
        // Many pages show only the inner part.
        let whole = serde_json::from_str(text)
            .or_else(|_| serde_json::from_str(&format!("{{{}}}", text.trim_end_matches(','))));
        return config(&whole.map_err(|_| "This config is not whole, or not JSON.")?);
    }
    let words = split(text.strip_prefix("$ ").unwrap_or(text));
    line(words).map(|one| vec![one])
}

fn config(whole: &Value) -> Read<Vec<Pasted>> {
    let of = |value: &Value| {
        let inner = ["mcpServers", "mcp_servers", "servers", "mcp"].iter().find_map(|name| value[*name].as_object());
        inner.cloned()
    };
    // In a VS Code project it stands one deeper, under `mcp`.
    let all = of(&whole["mcp"]).or_else(|| of(whole));
    let is = |one: &Value| one["command"].is_string() || one["command"].is_array() || address(one).is_some();
    let all: Vec<(Option<String>, Value)> = match all {
        Some(all) => all.into_iter().map(|(name, one)| (Some(name), one)).collect(),
        None if is(whole) => vec![(whole["name"].as_str().map(Into::into), whole.clone())],
        None => {
            let all = whole.as_object().into_iter().flatten().filter(|(_, one)| is(one));
            all.map(|(name, one)| (Some(name.clone()), one.clone())).collect()
        }
    };
    if all.is_empty() || all.len() > MOST {
        return Err("There is no server in this config.".into());
    }
    all.into_iter().map(|(name, one)| entry(name, &one)).collect()
}

fn address(one: &Value) -> Option<&str> {
    ["url", "serverUrl", "httpUrl"].iter().find_map(|name| one[*name].as_str())
}

fn entry(name: Option<String>, one: &Value) -> Read<Pasted> {
    let pairs = |names: [&str; 2]| -> Vec<(String, String)> {
        let all = names.iter().filter_map(|name| one[*name].as_object()).flatten();
        let words = |value: &Value| value.as_str().map_or_else(|| value.to_string(), Into::into);
        all.map(|(name, value)| (name.clone(), words(value))).collect()
    };
    let on = one["disabled"] != true && one["enabled"] != false;
    let made = if let Some(url) = address(one) {
        by_address(name, url, pairs(["headers", "http_headers"]))?
    } else {
        // OpenCode writes the command and its arguments as one list.
        let words = |value: &Value| -> Vec<String> {
            let all = value.as_array().into_iter().flatten();
            all.map(|word| word.as_str().map_or_else(|| word.to_string(), Into::into)).collect()
        };
        let mut all = one["command"].as_str().map_or_else(|| words(&one["command"]), |one| vec![one.into()]);
        all.extend(words(&one["args"]));
        by_program(name, all, pairs(["env", "environment"]))?
    };
    let app = one["oauth"]["clientId"].as_str().filter(|it| made.reach.is_slack() && is_slack_app(it));
    Ok(Pasted { on, app: app.map(Into::into), ..made })
}

/// A command as one types it, also the one that adds a server to another program.
fn line(mut words: Vec<String>) -> Read<Pasted> {
    let mut with = vec![];
    if words.first().is_some_and(|word| word == "env") {
        words.remove(0);
    }
    while let Some((name, value)) = words.first().and_then(|word| pair(word, '=')).filter(|(name, _)| is_name(name)) {
        with.push((name, value));
        words.remove(0);
    }
    let adds = words.len() > 3 && words[1] == "mcp" && words[2] == "add";
    if !adds {
        return match &words[..] {
            [] => Err(NOT_READ.into()),
            [url] if is_address(url) => by_address(None, url, vec![]),
            _ => by_program(None, words, with),
        };
    }
    let (mut name, mut url, mut head, mut rest) = (None, None, vec![], vec![]);
    let mut words = words.into_iter().skip(3);
    while let Some(word) = words.next() {
        let mut next = || words.next().unwrap_or_default();
        match word.as_str() {
            "--" => {
                rest.extend(words);
                break;
            }
            "-e" | "--env" => with.extend(pair(&next(), '=')),
            "-H" | "--header" => head.extend(pair(&next(), ':')),
            "--url" => url = Some(next()),
            "-t" | "--transport" | "-s" | "--scope" => _ = next(),
            _ if word.starts_with('-') => {}
            _ if name.is_none() => name = Some(word),
            _ if is_address(&word) => url = Some(word),
            _ => {
                rest = [word].into_iter().chain(words).collect();
                break;
            }
        }
    }
    match url {
        Some(url) => by_address(name, &url, head),
        None => by_program(name, rest, with),
    }
}

fn by_program(name: Option<String>, mut words: Vec<String>, with: Vec<(String, String)>) -> Read<Pasted> {
    // A shell in front is only needed where the program is found by its name alone.
    if words.len() > 2 && words[0].eq_ignore_ascii_case("cmd") && words[1].eq_ignore_ascii_case("/c") {
        words.drain(..2);
    }
    let mut words = words.into_iter();
    let command = words.next().filter(|word| !word.trim().is_empty()).ok_or(NOT_READ)?;
    let mut keys = filled(with)?;
    let mut args: Vec<String> = vec![];
    let guess = guess(&command, words.as_slice());
    let mut before: Option<String> = None;
    for arg in words {
        let names: Vec<&str> = keys.iter().map(|(name, _)| &name[..]).collect();
        if let Some(missing) = open(&arg, &names) {
            return Err(no_value(&missing));
        }
        let flag = before.take();
        let kept = match pair(&arg, '=').filter(|(name, _)| name.starts_with('-') && names_secret(name)) {
            _ if arg.contains("${") => arg,
            Some((flag, value)) => format!("{flag}={}", hide(&mut keys, &flag, value)),
            None if flag.as_ref().is_some_and(|flag| names_secret(flag)) && !arg.starts_with('-') => {
                hide(&mut keys, flag.as_deref().unwrap_or_default(), arg)
            }
            None if secret(&arg) || opens(&arg) => hide(&mut keys, "KEY", arg),
            None => arg,
        };
        before = Some(kept.clone()).filter(|kept| kept.starts_with('-'));
        args.push(kept);
    }
    Ok(Pasted {
        guessed: name.is_none(),
        name: slug(&name.unwrap_or(guess)),
        reach: Reach::Program { command, args },
        keys,
        app: None,
        on: true,
    })
}

fn by_address(name: Option<String>, url: &str, head: Vec<(String, String)>) -> Read<Pasted> {
    if !is_address(url) || url.contains(char::is_whitespace) {
        return Err("This is no address that Nova can call.".into());
    }
    let mut keys = filled(head)?;
    if let Some(missing) = open(url, &[]) {
        return Err(no_value(&missing));
    }
    let (front, query) = url.split_once('?').map_or((url, None), |(front, query)| (front, Some(query)));
    let (kind, rest) = front.split_once("://").ok_or(NOT_READ)?;
    let (host, path) = rest.split_once('/').map_or((rest, None), |(host, path)| (host, Some(path)));
    let (who, host) = host.rsplit_once('@').map_or((None, host), |(who, host)| (Some(who), host));
    let mut made = format!("{kind}://");
    if let Some(who) = who {
        made += &format!("{}@", hide(&mut keys, "KEY", who.into()));
    }
    made += host;
    for part in path.into_iter().flat_map(|path| path.split('/')) {
        let part = if secret(part) { hide(&mut keys, "KEY", part.into()) } else { part.into() };
        made += &format!("/{part}");
    }
    for (at, part) in query.into_iter().flat_map(|query| query.split('&')).enumerate() {
        let part = match part.split_once('=') {
            Some((name, value)) if !value.is_empty() && (names_secret(name) || secret(value)) => {
                format!("{name}={}", hide(&mut keys, name, value.into()))
            }
            _ => part.into(),
        };
        made += &format!("{}{part}", if at == 0 { '?' } else { '&' });
    }
    let name_of = || {
        let host = host.split(':').next().unwrap_or_default();
        let labels: Vec<&str> = host.split('.').collect();
        let number = labels.iter().all(|label| label.bytes().all(|b| b.is_ascii_digit()));
        if labels.len() < 2 || number { host.into() } else { labels[labels.len() - 2].into() }
    };
    let guessed = name.is_none();
    Ok(Pasted {
        name: slug(&name.unwrap_or_else(name_of)),
        guessed,
        reach: Reach::Address(made),
        keys,
        app: None,
        on: true,
    })
}

/// Puts a value aside under a name that is still free.
fn hide(keys: &mut Vec<(String, String)>, called: &str, value: String) -> String {
    let name: String = called.trim_start_matches('-').to_uppercase();
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let free = |name: &String| !keys.iter().any(|(had, _)| had == name);
    let more = (2..).map(|n| format!("{name}_{n}"));
    let name = [name.clone()].into_iter().chain(more).find(free).unwrap_or(name);
    keys.push((name.clone(), value));
    format!("${{{name}}}")
}

fn filled(all: Vec<(String, String)>) -> Read<Vec<(String, String)>> {
    let all: Vec<_> = all.into_iter().map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned())).collect();
    let blank = |value: &str| {
        let low = value.to_lowercase();
        value.is_empty() || value.contains("${") || low.contains("your-") || low.contains("your_") || stands_in(value)
    };
    match all.iter().find(|(_, value)| blank(value)) {
        Some((name, _)) => Err(no_value(name)),
        None if all.iter().any(|(name, value)| name.contains(['=', '\0', '\n']) || value.contains(['\0', '\n'])) => {
            Err(NOT_READ.into())
        }
        None => Ok(all),
    }
}

fn no_value(name: &str) -> String {
    format!("{name} has no value yet. Put it in and add this again.")
}

/// `<like this>`, as in instructions.
fn stands_in(value: &str) -> bool {
    value.starts_with('<') && value.ends_with('>') || value.ends_with('<') || value.starts_with("YOUR_")
}

/// What still has to be filled in.
fn open(arg: &str, known: &[&str]) -> Option<String> {
    if stands_in(arg) {
        return Some(arg.trim_matches(['<', '>']).into());
    }
    let names = arg.split("${").skip(1).filter_map(|rest| rest.split_once('}')).map(|(name, _)| name);
    names.into_iter().find(|name| format!("${{{name}}}") != FOLDER && !known.contains(name)).map(Into::into)
}

pub(super) fn private(name: &str, value: &str) -> bool {
    // A sort column and a choice of sign-in method are ordinary settings.
    let low = name.to_ascii_lowercase();
    let mut parts = low.rsplit(['_', '-']);
    let setting = matches!(
        (parts.next(), parts.next()),
        (Some("key"), Some("sort"))
            | (Some("type" | "enabled" | "method" | "mode" | "scheme"), Some("auth" | "oauth" | "authentication"))
    );
    secret(value) || opens(value) || (!setting && names_secret(name))
}

/// Whether what stands under this name is a secret.
fn names_secret(name: &str) -> bool {
    let low = name.to_lowercase();
    ["key", "token", "secret", "password", "passwd", "auth", "credential"].iter().any(|word| low.contains(word))
}

/// A head with a key in it, or an address with a password.
fn opens(arg: &str) -> bool {
    let head = arg.split_once(':').is_some_and(|(name, value)| names_secret(name) && !value.trim().is_empty());
    let who = arg.split_once("://").and_then(|(_, rest)| rest.split('/').next()?.rsplit_once('@'));
    head && !arg.contains("://") || who.is_some_and(|(who, _)| who.contains(':'))
}

fn is_address(word: &str) -> bool {
    word.starts_with("https://") || word.starts_with("http://")
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn pair(word: &str, at: char) -> Option<(String, String)> {
    word.split_once(at).map(|(name, value)| (name.into(), value.into()))
}

/// As a shell would, but a backslash is one unless it stands before a space, a quote or the end of a line: paths on
/// Windows are full of them.
fn split(text: &str) -> Vec<String> {
    let (mut all, mut word, mut quote) = (vec![], None::<String>, None);
    let mut letters = text.chars().peekable();
    // A field of one line makes a space of the end of a line.
    let goes_on = |rest: &mut std::iter::Peekable<std::str::Chars>| {
        let mut rest = rest.clone();
        matches!(rest.next(), Some('\n' | '\r')) || matches!(rest.next(), Some(' ' | '-'))
    };
    while let Some(c) = letters.next() {
        match (c, quote) {
            ('\\', None) if letters.peek().is_some_and(|next| next.is_whitespace()) && goes_on(&mut letters) => {}
            ('\\', None | Some('"'))
                if letters.peek().is_some_and(|next| *next == '"' || *next == ' ' && quote.is_none()) =>
            {
                word.get_or_insert_default().extend(letters.next());
            }
            ('"' | '\'', None) => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (c, Some(end)) if c == end => quote = None,
            (c, None) if c.is_whitespace() => all.extend(word.take()),
            (c, _) => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    all
}

/// What people would call it.
fn guess(command: &str, args: &[String]) -> String {
    let file = |path: &str| {
        let name = path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
        let name = name.split('@').next().filter(|name| !name.is_empty()).unwrap_or(name);
        let ends = [".exe", ".cmd", ".js", ".mjs", ".ts", ".py", ".sh"];
        ends.iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name).to_owned()
    };
    let own = file(command);
    if own == "nova" && args.get(1).is_some_and(|word| word == nova_mcp::mailbox::MAILBOX) {
        return "mail".into();
    }
    let plain = |arg: &&String| !arg.starts_with('-') && !["run", "exec", "tool", "dlx", "x"].contains(&arg.as_str());
    let first = match own.as_str() {
        "npx" | "bunx" | "uvx" | "uv" | "pnpm" | "yarn" | "bun" | "node" | "deno" | "python" | "python3" | "pipx" => {
            args.iter().find(plain)
        }
        "docker" | "podman" => args.iter().rfind(|arg| plain(arg) && arg.contains('/') && !arg.starts_with(['/', '.'])),
        _ => None,
    };
    let name = first.map_or(own, |first| file(first));
    let mut name = name.split(':').next().unwrap_or_default();
    for front in ["mcp-server-", "server-", "mcp-"] {
        name = name.strip_prefix(front).filter(|rest| !rest.is_empty()).unwrap_or(name);
    }
    for end in ["-mcp-server", "-server", "-mcp"] {
        name = name.strip_suffix(end).filter(|rest| !rest.is_empty()).unwrap_or(name);
    }
    name.into()
}

pub(super) fn slug(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect();
    let name = name.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    let name = name.get(..NAME).unwrap_or(&name).trim_matches('-');
    if name.is_empty() { "server".into() } else { name.into() }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// One line for each: its name, how it is reached, its keys.
    fn seen(text: &str) -> String {
        let line = |one: Pasted| {
            let reach = match one.reach {
                Reach::Program { command, args } => [vec![command], args].concat().join(" "),
                Reach::Address(url) => url,
            };
            let keys = one.keys.iter().map(|(name, value)| format!(" {name}={value}")).collect::<String>();
            format!("{}: {reach} |{keys}{}", one.name, if one.on { "" } else { " off" })
        };
        match read(text) {
            Ok(all) => all.into_iter().map(line).collect::<Vec<_>>().join("\n"),
            Err(words) => words,
        }
    }

    #[test]
    fn a_command_or_an_address_is_enough() {
        for (text, is) in [
            ("npx -y @modelcontextprotocol/server-github", "github: npx -y @modelcontextprotocol/server-github |"),
            (
                "$ TOKEN=abc uvx mcp-server-git@1.2 --repo \"my work\"",
                "git: uvx mcp-server-git@1.2 --repo my work | TOKEN=abc",
            ),
            ("C:\\tools\\shop.exe --at C:\\data", "shop: C:\\tools\\shop.exe --at C:\\data |"),
            (
                "docker run -i --rm ghcr.io/github/github-mcp-server",
                "github: docker run -i --rm ghcr.io/github/github-mcp-server |",
            ),
            ("https://mcp.linear.app/mcp", "linear: https://mcp.linear.app/mcp |"),
            ("http://127.0.0.1:8080/mcp", "127-0-0-1: http://127.0.0.1:8080/mcp |"),
            (
                "claude mcp add --transport http stripe https://mcp.stripe.com -H \"Authorization: Bearer x1\"",
                "stripe: https://mcp.stripe.com | Authorization=Bearer x1",
            ),
            ("codex mcp add shop --env TOKEN=t1 -- npx -y shop-mcp --all", "shop: npx -y shop-mcp --all | TOKEN=t1"),
            ("npx \\\n  -y shop", "shop: npx -y shop |"),
            // As a field of one line has it.
            ("npx \\   -y shop --at my\\ things", "shop: npx -y shop --at my things |"),
        ] {
            assert_eq!(seen(text), is);
        }
    }

    #[test]
    fn every_config_that_people_publish_is_read() {
        let one = r#"{"command": "npx", "args": ["-y", "shop"], "env": {"TOKEN": "t1", "PORT": 80}}"#;
        let is = "shop: npx -y shop | PORT=80 TOKEN=t1";
        for text in [
            format!(r#"{{"mcpServers": {{"shop": {one}}}}}"#),
            format!(r#""mcpServers": {{"shop": {one}}}"#),
            format!(r#"{{"servers": {{"shop": {one}}}, "inputs": []}}"#),
            format!(r#"{{"mcp": {{"servers": {{"shop": {one}}}}}}}"#),
            format!(r#"{{"mcp_servers": {{"shop": {one}}}}}"#),
            format!(r#"{{"shop": {one}}}"#),
            format!("\"shop\": {one},"),
            format!("```json\n{{\"mcpServers\": {{\"shop\": {one}}}}}\n```"),
        ] {
            assert_eq!(seen(&text), is, "{text}");
        }
        assert_eq!(seen(one), is);
        let two = r#"{"mcpServers": {
            "my shop!": {"type": "http", "url": "https://shop.example/mcp", "headers": {"Authorization": "Bearer x"}},
            "old": {"command": "cmd", "args": ["/c", "npx", "old", "${workspaceFolder}"], "disabled": true}}}"#;
        assert_eq!(
            seen(two),
            "my-shop: https://shop.example/mcp | Authorization=Bearer x\nold: npx old ${workspaceFolder} | off"
        );
        let list =
            r#"{"mcp": {"shop": {"type": "local", "command": ["bun", "x", "shop"], "environment": {"A": "b"}}}}"#;
        assert_eq!(seen(list), "shop: bun x shop | A=b");
    }

    #[test]
    fn a_setting_can_describe_the_key_without_being_one() {
        assert!(!private("SORT_KEY", "name"));
        assert!(!private("X-Auth-Type", "oauth"));
        assert!(!private("SERVICE_AUTH_ENABLED", "true"));
        assert!(private("SORT_KEY", "Authorization: fruit"));
        assert!(private("AUTH_TYPE", "password: fruit"));
        assert!(private("API_KEY", "fruit"));
        assert!(private("APP_AUTH", "fruit"));
    }

    #[test]
    fn a_key_never_stays_where_it_stood() {
        let long = "a8F3kd93KdlwP20dkfLs";
        for (text, is) in [
            (format!("npx shop --api-key {long}"), format!("shop: npx shop --api-key ${{API_KEY}} | API_KEY={long}")),
            ("npx shop --token=short".into(), "shop: npx shop --token=${TOKEN} | TOKEN=short".into()),
            (format!("npx shop {long}"), format!("shop: npx shop ${{KEY}} | KEY={long}")),
            (
                "npx shop --header 'Authorization: Bearer me'".into(),
                "shop: npx shop --header ${KEY} | KEY=Authorization: Bearer me".into(),
            ),
            ("npx db postgres://me:pw@host/db".into(), "db: npx db ${KEY} | KEY=postgres://me:pw@host/db".into()),
            (
                format!("https://hooks.example.com/s/{long}/mcp?api_key=k1&x=1"),
                format!(
                    "example: https://hooks.example.com/s/${{KEY}}/mcp?api_key=${{API_KEY}}&x=1 | KEY={long} API_KEY=k1"
                ),
            ),
            ("https://me:pw@example.com/mcp".into(), "example: https://${KEY}@example.com/mcp | KEY=me:pw".into()),
        ] {
            assert_eq!(seen(&text), is);
        }
        // This one stands in the surroundings already, and the argument only names it.
        let named = r#"{"command": "npx", "args": ["shop", "--header", "Authorization: ${AUTH}"], "env": {"AUTH": "Bearer x"}}"#;
        assert_eq!(seen(named), "shop: npx shop --header Authorization: ${AUTH} | AUTH=Bearer x");
    }

    #[test]
    fn what_is_missing_is_said() {
        let missing = "TOKEN has no value yet. Put it in and add this again.";
        for value in ["", "<your token>", "YOUR_TOKEN", "${input:token}", "your-token-here"] {
            assert_eq!(
                seen(&format!(r#"{{"command": "npx", "args": ["shop"], "env": {{"TOKEN": "{value}"}}}}"#)),
                missing
            );
        }
        assert_eq!(seen("npx shop --token ${TOKEN}"), missing);
        assert_eq!(seen("{\"mcpServers\": {"), "This config is not whole, or not JSON.");
        assert_eq!(seen("{\"mcpServers\": {}}"), "There is no server in this config.");
        assert_eq!(seen("  "), NOT_READ);
    }
}
