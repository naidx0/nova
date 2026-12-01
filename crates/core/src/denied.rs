//! A denied action, said plainly (T54, owner: "what permissions are you lagging on ... where do I configure that"). A
//! CLI that refused a call by its own settings (Claude Code's `permission_denials` on its result line) becomes one card
//! in the thread: what was denied, why in one line, and the Settings page that allows it (Privacy for a write or a
//! command, Sandboxes for a file outside the folders it may read), with that entry preselected. Never the CLI's raw text.
use crate::connectors::{self, Connector, Scope};
use crate::event::AgentEvent;
use serde::Serialize;
use serde_json::{json, Value};

/// The widget kind the card rides as (`AgentEvent::Widget`).
pub const KIND: &str = "denied";
/// The most cards one result line makes.
const MAX: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Denied {
    /// "Write ML LAW TEST/tree-demo/index.html".
    pub what: String,
    /// One line on why.
    pub why: String,
    /// The Settings page slug that allows it, with the entry: "privacy/allow:Write(ML LAW TEST/tree-demo/**)".
    pub link: String,
    /// A tool-grant card (#1051 slice 2b): the connector's registry id and the scope that is off, the only things its
    /// page is rebuilt from ([`link_of_card`]). Absent on a CLI's card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
}

fn target(input: &Value) -> String {
    ["file_path", "path", "command", "url", "pattern"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// The folder an allow entry names: a file's parent, with `/**`; a command exactly as it ran (1158: its rule answers it).
fn entry(tool: &str, t: &str) -> String {
    match tool {
        "Bash" => format!("Bash({t})"),
        _ => {
            // Strip Windows' extended-length prefix (`\\?\C:\...`) so `//?/` neither shows nor trips `rule_of`'s `?` check.
            let t = t
                .strip_prefix(r"\\?\")
                .filter(|r| r.as_bytes().get(1) == Some(&b':'))
                .unwrap_or(t);
            let t = t.replace('\\', "/");
            let dir = t.rsplit_once('/').map_or(t.as_str(), |(d, _)| d);
            format!("{tool}({dir}/**)")
        }
    }
}

/// One denial from the CLI: `tool_name` and its `tool_input`.
pub fn of_denial(d: &Value) -> Option<Denied> {
    let tool = d.get("tool_name").and_then(Value::as_str)?;
    let input = d.get("tool_input").cloned().unwrap_or(Value::Null);
    let t = target(&input);
    let what = if t.is_empty() {
        tool.to_string()
    } else {
        format!("{tool} {t}")
    };
    let why = if is_read(tool) {
        "It cannot read outside the folders its sandbox allows."
    } else {
        "Its CLI's permission settings have no allow entry for this."
    };
    Some(Denied {
        what,
        why: why.into(),
        link: link(tool, &t),
        connector: None,
        scope: None,
    })
}

/// #1051 slice 2b: the card for a call to `tool` that `c`'s grant refused (both enforcement sites report it), or `None`
/// when the grant covers it, so a report of an allowed call makes no card. Its text and page come from the registry
/// row and the [`Scope`] alone, never from the tool's name or anything the server said.
pub fn of_scope(c: &Connector, tool: &str) -> Option<Denied> {
    let s = connectors::off_scope(c, tool)?;
    let name = &c.name;
    let (what, off) = match s {
        Scope::Read => (format!("Read from {name}"), "Reading"),
        Scope::Draft => (format!("Draft in {name}"), "Drafting"),
        Scope::Write => (format!("Make changes in {name}"), "Making changes"),
        Scope::Send => (format!("Send from {name}"), "Sending"),
    };
    Some(Denied {
        what,
        why: format!("{off} is off for {name}."),
        link: scope_link(&c.id, s),
        connector: Some(c.id.clone()),
        scope: Some(s),
    })
}

/// The Tools entry that turns `s` on for connector `id`: `tools/<id>/scope:<s>`. An id that is not a plain registry id
/// (1 to 64 ASCII letters, digits, `-` and `_`) opens plain Tools, so no text can reach another page or entry.
pub fn scope_link(id: &str, s: Scope) -> String {
    let plain = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if plain {
        format!("tools/{id}/scope:{}", s.as_str())
    } else {
        "tools".into()
    }
}

/// 1140 and #1051 slice 2b: the page a card's data opens. A tool-grant card (one with `connector` or `scope`) opens
/// [`scope_link`] of its connector id and its scope, read only as an exact [`Scope`] name (anything else: plain Tools);
/// any other card opens [`link_of`] its `what`. Never the event's own `link`.
pub fn link_of_card(data: &Value) -> String {
    if data.get("connector").is_none() && data.get("scope").is_none() {
        return link_of(data["what"].as_str().unwrap_or_default());
    }
    let id = data["connector"].as_str();
    let s = serde_json::from_value::<Scope>(data["scope"].clone());
    match (id, s) {
        (Some(id), Ok(s)) => scope_link(id, s),
        _ => "tools".into(),
    }
}

fn is_read(tool: &str) -> bool {
    matches!(tool, "Read" | "Glob" | "Grep" | "LS")
}

/// The page that allows `tool` on `t` (Sandboxes for a read, Privacy otherwise), with the entry.
fn link(tool: &str, t: &str) -> String {
    let page = if is_read(tool) {
        "sandboxes"
    } else {
        "privacy"
    };
    format!("{page}/allow:{}", entry(tool, t))
}

/// 1140: the page a card's "Allow in Settings" opens, rebuilt from the card's own `what` ("Write src/x.rs", as
/// [`of_denial`] wrote it), never read from the event: any stdout line, or a peer's relayed event, can be a Denied widget
/// naming any page. A tool that is not a plain name, or a target a row cannot show as it is ([`shown`]), opens plain
/// Privacy with nothing preselected.
pub fn link_of(what: &str) -> String {
    let (tool, t) = what.split_once(' ').unwrap_or((what, ""));
    if plain(tool) && shown(t) {
        link(tool, t)
    } else {
        "privacy".into()
    }
}

/// A tool's name as an entry holds it: 1 to 64 ASCII letters, digits, `_` and `-` (an MCP server's or tool's name may
/// hold `-`: `mcp__claude-in-chrome__navigate`).
fn plain(tool: &str) -> bool {
    (1..=64).contains(&tool.len())
        && tool
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A target a row can show as it is: at most 512 bytes, none of them [`odd`]. 1158: a command with a newline, a tab or
/// over 512 bytes stays refused, since the row draws it on one line and its rule is that command byte for byte.
fn shown(t: &str) -> bool {
    t.len() <= 512 && !t.chars().any(odd)
}

/// A character a row would not show as it is: a control, a format or other default-ignorable character (direction
/// marks, zero-width characters, the soft hyphen, the byte order mark, tag characters, variation selectors), a line or
/// paragraph separator, a Hangul filler, a space other than U+0020, or the braille blank.
fn odd(c: char) -> bool {
    // 1158 review (PR 1273): every space but U+0020 (bash splits on neither a no-break nor an em space; the row draws
    // them as a plain one) and the braille blank, and the rest of Unicode's default-ignorable set below.
    (c.is_whitespace() && c != ' ')
        || c.is_control()
        || matches!(c, '\u{34f}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{fff0}'..='\u{fff8}' | '\u{e0080}'..='\u{e0fff}')
        || matches!(c,
            '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}'
            | '\u{8e2}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e007f}')
}

/// 1158: the "Always allow" rule an Allow row saves for its entry (one [`link_of`] makes), in the hub's own
/// [`rule_key`](crate::approval::rule_key) form, so it answers the denied call: `Bash(cmd)` is that exact command
/// (`Bash:cmd`, which the hub answers for that command only), an edit tool's `Tool(dir/**)` the tool's rule (the one its
/// approval card's "Always allow" saves, which the hub answers only for an edit inside the run's folder). `None`, so the
/// row offers nothing, for any other tool (its rule would answer every call of it in every chat), any other shape, a
/// wildcard (`Bash(*)`, `Write(src/*/**)`) or a root (`Write(/**)`, `Write(C:/**)`, `Write(~/**)`, a `..`): an agent can
/// forge a denial's `what`, and such a row reads as allowing everything.
pub fn rule_of(entry: &str) -> Option<String> {
    let (tool, t) = entry.strip_suffix(')')?.split_once('(')?;
    if !plain(tool) || !shown(t) {
        return None;
    }
    if tool == "Bash" {
        let cmd = t.trim();
        return (!cmd.is_empty() && !cmd.contains('*')).then(|| format!("Bash:{cmd}"));
    }
    if !crate::approval::is_edit_tool(tool) {
        return None;
    }
    let dir = t.strip_suffix("/**")?;
    let parts: Vec<&str> = dir
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    let root = match parts[..] {
        [] => true,
        [p] => p == "~" || (p.len() == 2 && p.ends_with(':')),
        _ => false,
    };
    if root || parts.contains(&"..") || dir.contains(['*', '?']) {
        return None;
    }
    Some(crate::approval::rule_key(tool, &Value::Null))
}

/// The cards a stdout line carries: a Claude Code result line's `permission_denials`, at most [`MAX`], each once.
pub fn of_line(v: &Value) -> Vec<Denied> {
    let mut out: Vec<Denied> = vec![];
    for d in v
        .get("permission_denials")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(of_denial)
    {
        if out.len() < MAX && !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// The card as the chat's event.
pub fn event(d: &Denied) -> AgentEvent {
    AgentEvent::Widget {
        kind: KIND.into(),
        data: json!(d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T54 (image-12): the write Claude Code's settings denied, and the settings file read it could not do, become two
    /// plain cards with the page that allows each, never the raw line.
    #[test]
    fn a_denied_write_and_read_become_cards_that_link_to_the_right_settings_page() {
        let line = json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "Did: drew a tree",
            "usage": { "input_tokens": 1, "output_tokens": 1 },
            "permission_denials": [
                { "tool_name": "Write", "tool_use_id": "t1", "tool_input": { "file_path": "ML LAW TEST/tree-demo/index.html", "content": "<html>" } },
                { "tool_name": "Write", "tool_use_id": "t1", "tool_input": { "file_path": "ML LAW TEST/tree-demo/index.html", "content": "<html>" } },
                { "tool_name": "Read", "tool_use_id": "t2", "tool_input": { "file_path": "C:\\Users\\pcuser\\.claude\\settings.json" } }
            ]
        });
        let cards = of_line(&line);
        assert_eq!(cards.len(), 2, "each denial once: {cards:?}");
        assert_eq!(cards[0].what, "Write ML LAW TEST/tree-demo/index.html");
        assert_eq!(
            cards[0].link,
            "privacy/allow:Write(ML LAW TEST/tree-demo/**)"
        );
        assert!(cards[0].why.contains("allow entry"));
        assert_eq!(
            cards[1].link,
            "sandboxes/allow:Read(C:/Users/pcuser/.claude/**)"
        );
        // Through the parser: the result line still ends the turn, and the cards follow it.
        let evs = AgentEvent::parse_lines(&line.to_string());
        let kinds: Vec<_> = evs
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Widget { kind, data } => Some((kind.clone(), data["link"].clone())),
                _ => None,
            })
            .collect();
        assert_eq!(kinds.len(), 2, "{evs:?}");
        assert_eq!(kinds[0].0, KIND);
        assert!(
            evs.iter().all(|e| !matches!(e, AgentEvent::Raw { .. })),
            "never the raw text"
        );
        // A line with no denials makes none.
        assert!(of_line(&json!({ "type": "result", "result": "ok" })).is_empty());
    }

    /// 1140: the card's page is rebuilt from its `what` alone and is the one [`of_denial`] wrote for every denial; a
    /// `what` that fails the check opens plain Privacy.
    #[test]
    fn the_link_rebuilt_from_what_is_the_denials_own() {
        for (tool, input) in [
            (
                "Write",
                json!({ "file_path": "ML LAW TEST/tree-demo/index.html" }),
            ),
            (
                "Read",
                json!({ "file_path": "C:\\Users\\me\\.claude\\settings.json" }),
            ),
            ("Bash", json!({ "command": "cargo test -p x" })),
            ("WebFetch", json!({})),
            ("mcp__fs__write", json!({ "path": "a b/c.txt" })),
        ] {
            let d = of_denial(&json!({ "tool_name": tool, "tool_input": input })).unwrap();
            assert_eq!(link_of(&d.what), d.link, "{tool}");
        }
        for what in [
            "",
            "agents/listed",
            "Write a\u{7}b",
            "Write \u{2066}x",
            "Bash(*) x",
        ] {
            assert_eq!(link_of(what), "privacy", "{what:?}");
        }
    }

    /// The catalogue's Gmail server on a read-only grant.
    fn gmail(id: &str, name: &str) -> Connector {
        let mut c: Connector = serde_json::from_value(json!({
            "id": id, "name": name, "server": "seqc_gmail", "kind": "stdio", "command": "npx",
            "args": ["-y", "@gongrzhe/server-gmail-autoauth-mcp"], "created_at": 0
        }))
        .unwrap();
        c.grants = connectors::read_only();
        c
    }

    /// #1051 slice 2b, #1140: a refused call's card opens `tools/<id>/scope:<s>`, built from the connector's registry id
    /// and the scope alone. A tool name, or a connector name, holding `/`, `:`, a newline or `../` changes neither the
    /// slug nor reaches the card's text; an id that is not plain opens plain Tools. The page rebuilt from the card's own
    /// data is the same.
    #[test]
    fn a_scope_card_links_by_connector_id_and_scope_only() {
        let c = gmail("c-gmail", "Gmail");
        for (tool, scope) in [
            ("send_email", "send"),
            ("draft_email", "draft"),
            ("delete_email", "write"),
            ("send/../../privacy/allow:Bash(*)", "send"),
            ("x:y/scope:read", "write"),
            ("a\nprivacy/allow:Write(/**)", "write"),
            ("../../agents/listed", "write"),
            ("tools/c-other/scope:send", "send"),
        ] {
            let d = of_scope(&c, tool).unwrap_or_else(|| panic!("{tool:?} is refused"));
            assert_eq!(d.link, format!("tools/c-gmail/scope:{scope}"), "{tool:?}");
            assert_eq!(link_of_card(&json!(d)), d.link, "{tool:?}");
            assert!(!d.what.contains(tool) && !d.why.contains(tool), "{d:?}");
        }
        let d = of_scope(&c, "send_email").unwrap();
        assert_eq!(
            (d.what.as_str(), d.why.as_str()),
            ("Send from Gmail", "Sending is off for Gmail.")
        );
        // A call the grant covers makes no card, whoever reports it.
        assert_eq!(of_scope(&c, "read_email"), None);
        // A name with slashes or a newline is text on the card, never the page.
        let odd = gmail("c-gmail", "Gm/../ail:\nprivacy");
        assert_eq!(
            of_scope(&odd, "send_email").unwrap().link,
            "tools/c-gmail/scope:send"
        );
        let long = "c".repeat(65);
        for id in ["c-x/../agents", "c:x", "c\nx", "../x", "", long.as_str()] {
            let d = of_scope(&gmail(id, "Gmail"), "send_email").unwrap();
            assert_eq!(d.link, "tools", "{id:?}");
            assert_eq!(link_of_card(&json!(d)), "tools", "{id:?}");
        }
    }

    /// #1140 for tool-grant cards: any agent or peer can send a Denied widget. Its page comes only from a plain
    /// connector id and an exact scope name; anything else opens plain Tools, and a CLI card still opens its own page.
    #[test]
    fn a_forged_scope_card_opens_only_a_page_the_app_chose() {
        for data in [
            json!({ "connector": "c-gmail", "scope": "admin", "link": "agents/listed" }),
            json!({ "connector": "c-gmail", "scope": "Send" }),
            json!({ "connector": "c-gmail/../../agents", "scope": "send" }),
            json!({ "connector": "c-gmail", "what": "Write src/x.rs" }),
            json!({ "scope": "send", "what": "Bash cargo test" }),
            json!({ "connector": 7, "scope": "send" }),
        ] {
            assert_eq!(link_of_card(&data), "tools", "{data}");
        }
        assert_eq!(
            link_of_card(
                &json!({ "connector": "c-gmail", "scope": "send", "link": "agents/listed" })
            ),
            "tools/c-gmail/scope:send"
        );
        assert_eq!(
            link_of_card(&json!({ "what": "Write src/x.rs", "link": "agents/listed" })),
            "privacy/allow:Write(src/**)"
        );
        // A CLI's card carries neither field.
        let d =
            of_denial(&json!({ "tool_name": "Write", "tool_input": { "file_path": "src/x.rs" } }))
                .unwrap();
        let v = json!(d);
        assert!(
            v.get("connector").is_none() && v.get("scope").is_none(),
            "{v}"
        );
    }

    use crate::approval::{ApprovalHub, Decision, Mode};

    /// What a hub in Ask with nobody to ask, holding `rules`, answers the run `chat` (its folder `root`) for this call.
    async fn answer(
        rules: &[String],
        root: Option<&std::path::Path>,
        tool: &str,
        input: &Value,
    ) -> Decision {
        let (hub, asks) = ApprovalHub::new(Mode::Ask);
        drop(asks);
        hub.load_rules(rules.to_vec(), |_| {});
        if let Some(r) = root {
            hub.set_run_root("chat", r.to_path_buf());
        }
        hub.request("chat", tool, input.clone()).await
    }

    /// The rule the Allow row saves for a denial of this call, through its card's own link.
    fn allowed(tool: &str, input: &Value) -> Option<String> {
        let d = of_denial(&json!({ "tool_name": tool, "tool_input": input })).unwrap();
        let link = link_of(&d.what);
        rule_of(link.split_once("/allow:")?.1)
    }

    /// 1158: a denied call that the person allows from its card's row is allowed the next time; a different call is still
    /// denied. A command's rule is that exact command (backslashes kept), never its first two words.
    #[tokio::test]
    async fn allowing_a_denied_call_grants_that_call_and_no_other() {
        let bash = |c: &str| json!({ "command": c });
        for (cmd, others) in [
            (
                "cargo test -p x",
                &["cargo test -p y", "cargo test", "cargo build -p x"][..],
            ),
            (
                "cargo test --manifest-path C:\\w\\Cargo.toml",
                &["cargo test --manifest-path C:/w/Cargo.toml"][..],
            ),
        ] {
            assert_eq!(
                answer(&[], None, "Bash", &bash(cmd)).await,
                Decision::Deny,
                "{cmd}: denied first"
            );
            let rule = allowed("Bash", &bash(cmd)).expect(cmd);
            let rules = [rule.clone()];
            assert_eq!(
                answer(&rules, None, "Bash", &bash(cmd)).await,
                Decision::Allow,
                "{cmd}: {rule}"
            );
            for o in others {
                assert_eq!(
                    answer(&rules, None, "Bash", &bash(o)).await,
                    Decision::Deny,
                    "{o} under {rule}"
                );
            }
        }
        // A write in the run's folder: its rule is the one its approval card saves; it answers no other tool and no write
        // out of the folder.
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        let file = root.join("src").join("x.rs").to_string_lossy().into_owned();
        let write = json!({ "file_path": file, "content": "x" });
        assert_eq!(
            answer(&[], Some(&root), "Write", &write).await,
            Decision::Deny,
            "denied first"
        );
        let rules = [allowed("Write", &write).expect("a write's rule")];
        assert_eq!(
            answer(&rules, Some(&root), "Write", &write).await,
            Decision::Allow,
            "{rules:?}"
        );
        let edit = json!({ "file_path": file, "old_string": "a", "new_string": "b" });
        assert_eq!(
            answer(&rules, Some(&root), "Edit", &edit).await,
            Decision::Deny,
            "{rules:?}"
        );
        let out = json!({ "file_path": "/elsewhere/x.rs", "content": "x" });
        assert_eq!(
            answer(&rules, Some(&root), "Write", &out).await,
            Decision::Deny,
            "{rules:?}"
        );
    }

    /// 1158: an agent can forge a denial's `what`. A wildcard or root entry, forged or real, has no rule to save; nor
    /// has an entry no denial makes.
    #[test]
    fn a_wildcard_or_root_entry_has_no_rule() {
        for what in [
            "Bash *",
            "Bash git:*",
            "Bash ls *.rs",
            "Bash",
            "Write /x",
            "Write /",
            "Read /",
            "Read //x",
            "Write C:\\x",
            "Write \\\\?\\C:\\x",
            "Write \\\\?\\x",
            "Write ~/x",
            "Write ./x",
            "Write ../x",
            "Write /a/../x",
            "Write src/*/x.rs",
            "Write src/?/x.rs",
            "Glob **/x",
            "WebFetch",
            "connector x",
            "browser a.test/x",
        ] {
            let link = link_of(what);
            let entry = link.split_once("/allow:").map_or("", |(_, e)| e);
            assert_eq!(rule_of(entry), None, "{what:?} -> {link:?}");
        }
        for entry in [
            "Bash(*)",
            "Bash()",
            "Bash( )",
            "Write(/**)",
            "Read(/**)",
            "Write(/)",
            "Write(src)",
            "Write(**)",
            "Write(src/**",
            "write:src/x.rs",
            "Bash(a\u{202e}b)",
            "a b(x/**)",
            "",
        ] {
            assert_eq!(rule_of(entry), None, "{entry:?}");
        }
        assert_eq!(
            rule_of("Bash(cargo test -p x)").as_deref(),
            Some("Bash:cargo test -p x")
        );
        assert_eq!(rule_of("Write(src/**)").as_deref(), Some("Write"));
    }

    /// 1158 (rev-1148 review, adopted): every tool shape a real Claude Code denial makes either opens its own entry
    /// again from its `what`, or plain Privacy. The set that opens plain Privacy is pinned: an MCP tool whose server or
    /// name holds `-` keeps its entry; a command with a newline, a tab or over 512 bytes does not (see
    /// `a_command_with_a_newline_a_tab_or_over_512_bytes_stays_refused`).
    #[test]
    fn real_denials_round_trip_or_fail_closed() {
        let long = format!("echo {}", "x".repeat(600));
        let cases: Vec<(&str, &str, Value)> = vec![
            ("bash", "Bash", json!({"command": "cargo test -p x"})),
            (
                "bash-heredoc",
                "Bash",
                json!({"command": "cat <<'EOF' > f.txt\nhi\nEOF"}),
            ),
            ("bash-long", "Bash", json!({ "command": long })),
            ("bash-tab", "Bash", json!({"command": "printf 'a\tb'"})),
            (
                "read-win",
                "Read",
                json!({"file_path": "C:\\Users\\me\\.claude\\settings.json"}),
            ),
            (
                "read-unicode",
                "Read",
                json!({"file_path": "/Users/me/Документы/notes.md"}),
            ),
            (
                "glob",
                "Glob",
                json!({"pattern": "**/*.rs", "path": "/Users/me/other"}),
            ),
            ("glob-pattern-only", "Glob", json!({"pattern": "**/*.rs"})),
            (
                "grep",
                "Grep",
                json!({"pattern": "fn main", "path": "/tmp"}),
            ),
            ("ls", "LS", json!({"path": "/etc"})),
            (
                "edit",
                "Edit",
                json!({"file_path": "/a/b.rs", "old_string": "x", "new_string": "y"}),
            ),
            (
                "notebook",
                "NotebookEdit",
                json!({"notebook_path": "/a/n.ipynb", "new_source": "x"}),
            ),
            (
                "webfetch",
                "WebFetch",
                json!({"url": "https://example.com/a/b", "prompt": "x"}),
            ),
            ("websearch", "WebSearch", json!({"query": "rust"})),
            ("mcp", "mcp__fs__write", json!({"path": "a b/c.txt"})),
            (
                "mcp-hyphen",
                "mcp__claude-in-chrome__navigate",
                json!({"url": "https://x.test/"}),
            ),
            (
                "mcp-hyphen-noinput",
                "mcp__computer-use__app_click",
                json!({}),
            ),
        ];
        let mut closed = vec![];
        for (name, tool, input) in cases {
            let d = of_denial(&json!({ "tool_name": tool, "tool_input": input })).unwrap();
            let got = link_of(&d.what);
            if got == d.link {
                continue;
            }
            assert_eq!(
                got, "privacy",
                "{name}: neither its own link nor plain Privacy"
            );
            closed.push(name);
        }
        assert_eq!(closed, ["bash-heredoc", "bash-long", "bash-tab"]);
        assert_eq!(
            link_of("mcp__claude-in-chrome__navigate https://x.test/"),
            "privacy/allow:mcp__claude-in-chrome__navigate(https://x.test/**)"
        );
        // Its tool is neither a command nor an edit, so its row still offers nothing.
        assert_eq!(
            rule_of("mcp__claude-in-chrome__navigate(https://x.test/**)"),
            None
        );
    }

    /// 1158 (rev-1148 review, adopted): whatever `what` an agent or peer forges, the link names Privacy or Sandboxes
    /// and nothing else: plain, or `allow:` one entry that is the `what`'s own tool, on Sandboxes exactly for a read.
    #[test]
    fn a_forged_what_names_only_privacy_or_sandboxes_and_one_entry() {
        for w in [
            "",
            "privacy/allow:Bash(*)",
            "sandboxes",
            "agents/listed",
            "Read ../../agents",
            "Read x/allow:y/../../../agents/listed",
            "Bash ) Write(/**",
            "Read",
            "LS /",
            "Write a\u{2028}b",
            "Grep \u{feff}",
            "Bash *",
            "Bash(*) x",
            "Read\tx",
            "Write\u{a0}x",
            "mcp__a-b__c x",
            "mcp__a-b/../c x",
            "- x",
        ] {
            let l = link_of(w);
            let (page, rest) = l.split_once('/').unwrap_or((l.as_str(), ""));
            assert!(page == "privacy" || page == "sandboxes", "{w:?} -> {l:?}");
            if rest.is_empty() {
                assert_eq!(page, "privacy", "{w:?}");
                continue;
            }
            let entry = rest
                .strip_prefix("allow:")
                .unwrap_or_else(|| panic!("{w:?} -> {l:?}"));
            let (tool, _) = w.split_once(' ').unwrap_or((w, ""));
            assert!(
                entry.starts_with(&format!("{tool}(")) && entry.ends_with(')'),
                "{w:?} -> {entry:?}"
            );
            assert!(
                plain(tool),
                "{w:?}: the entry's tool {tool:?} is a plain name"
            );
            assert_eq!(page == "sandboxes", is_read(tool), "{w:?} -> {l:?}");
        }
    }

    /// 1158 (rev-1148 review LOW): a character that draws nothing or breaks the line (a format character, a line or
    /// paragraph separator, a tag character, a filler) is refused in a target like a control or direction character is:
    /// the row would read one command or folder and the rule hold another. Plain non-ASCII text still passes.
    #[test]
    fn invisible_format_and_separator_characters_fail_closed() {
        for c in [
            '\u{2028}',
            '\u{2029}',
            '\u{feff}',
            '\u{2060}',
            '\u{ad}',
            '\u{61c}',
            '\u{e0041}',
            '\u{e0001}',
            '\u{e007f}',
            '\u{3164}',
            '\u{115f}',
            '\u{1160}',
            '\u{ffa0}',
            '\u{180e}',
            '\u{2064}',
            '\u{206f}',
            '\u{600}',
            '\u{fff9}',
            '\u{1d173}',
        ] {
            let n = c as u32;
            assert_eq!(link_of(&format!("Bash echo a{c}b")), "privacy", "U+{n:04X}");
            assert_eq!(
                link_of(&format!("Write src/a{c}b/x.rs")),
                "privacy",
                "U+{n:04X}"
            );
            assert_eq!(rule_of(&format!("Bash(echo a{c}b)")), None, "U+{n:04X}");
            assert_eq!(rule_of(&format!("Write(src/a{c}b/**)")), None, "U+{n:04X}");
        }
        assert_eq!(
            rule_of("Bash(echo é ü 日本)").as_deref(),
            Some("Bash:echo é ü 日本")
        );
        let what = "Write /Users/me/Документы/notes.md";
        assert_eq!(link_of(what), "privacy/allow:Write(/Users/me/Документы/**)");
        assert_eq!(
            rule_of("Write(/Users/me/Документы/**)").as_deref(),
            Some("Write")
        );
    }

    /// 1158 (rev-1148 review LOW, decided: keep refusing). The Allow row draws its command on one line ("This exact
    /// command: ..."), and the rule it saves is that command byte for byte. A newline would hide every line after the
    /// first (`cargo test` then `rm -rf ~`), a tab draws as a gap the person cannot tell from a space, and past 512
    /// bytes the line is cut: the person would allow what they cannot read. So such a denial's card opens plain
    /// Privacy, and its entry has no rule even when it reaches the page another way. 512 bytes is still allowed.
    #[test]
    fn a_command_with_a_newline_a_tab_or_over_512_bytes_stays_refused() {
        let at = format!("echo {}", "x".repeat(507));
        let over = format!("{at}x");
        assert_eq!((at.len(), over.len()), (512, 513));
        for cmd in [
            "cargo test\nrm -rf ~",
            "cargo test\r\nrm -rf ~",
            "printf 'a\tb'",
            over.as_str(),
        ] {
            let d = of_denial(&json!({ "tool_name": "Bash", "tool_input": { "command": cmd } }))
                .unwrap();
            assert_eq!(link_of(&d.what), "privacy", "{cmd:?}");
            assert_eq!(rule_of(&format!("Bash({cmd})")), None, "{cmd:?}");
        }
        let d =
            of_denial(&json!({ "tool_name": "Bash", "tool_input": { "command": at } })).unwrap();
        assert_eq!(link_of(&d.what), d.link);
        assert_eq!(rule_of(&format!("Bash({at})")), Some(format!("Bash:{at}")));
    }

    /// 1158 review (M1): the hub keeps a tool's own rule inside the run's folder only for an edit tool. Any other tool's
    /// rule (a fetch, an MCP tool, a read) would answer every call of it in every chat, wider than its row reads, so
    /// only an exact command or an edit tool has a rule: the list is the hub's own.
    #[test]
    fn only_a_command_or_an_edit_tool_has_a_rule() {
        for (tool, input, want) in [
            (
                "Bash",
                json!({ "command": "cargo test -p x" }),
                Some("Bash:cargo test -p x"),
            ),
            ("Write", json!({ "file_path": "src/x.rs" }), Some("Write")),
            ("Edit", json!({ "file_path": "/a/b.rs" }), Some("Edit")),
            (
                "MultiEdit",
                json!({ "file_path": "/a/b.rs" }),
                Some("MultiEdit"),
            ),
            (
                "NotebookEdit",
                json!({ "path": "/a/n.ipynb" }),
                Some("NotebookEdit"),
            ),
            (
                "fileChange",
                json!({ "path": "/a/b.rs" }),
                Some("fileChange"),
            ),
            (
                "applyPatch",
                json!({ "path": "/a/b.rs" }),
                Some("applyPatch"),
            ),
            (
                "WebFetch",
                json!({ "url": "https://docs.rs/serde/latest" }),
                None,
            ),
            (
                "mcp__gh__delete_repo",
                json!({ "path": "owner/repo" }),
                None,
            ),
            ("mcp__fs__write", json!({ "path": "a b/c.txt" }), None),
            ("Read", json!({ "file_path": "/Users/me/notes/a.md" }), None),
            (
                "Glob",
                json!({ "pattern": "x", "path": "/Users/me/src" }),
                None,
            ),
            ("Grep", json!({ "pattern": "foo", "path": "/tmp/a" }), None),
            ("LS", json!({ "path": "/tmp/x" }), None),
            (
                "PowerShell",
                json!({ "command": "Get-ChildItem C:\\x" }),
                None,
            ),
        ] {
            assert_eq!(allowed(tool, &input).as_deref(), want, "{tool} {input}");
        }
    }

    /// 1158 review (PR 1273, LOWs 2 and 3): every default-ignorable character (variation selectors, the combining
    /// grapheme joiner, Mongolian free variation selectors, Khmer inherent vowels, the tag and variation supplement
    /// blocks) and every space other than U+0020 (bash splits on neither; the row shows them as a plain space), plus the
    /// braille blank, is refused in a command; a plain space and ordinary text still pass.
    #[test]
    fn default_ignorables_and_look_alike_spaces_are_refused() {
        let cmd = |c: char| format!("Bash cargo{c}test");
        let refused = [
            '\u{34f}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{180b}',
            '\u{180f}',
            '\u{fe00}',
            '\u{fe0f}',
            '\u{e0100}',
            '\u{e01ef}',
            '\u{fff0}',
            '\u{a0}',
            '\u{2002}',
            '\u{2009}',
            '\u{202f}',
            '\u{205f}',
            '\u{3000}',
            '\u{1680}',
            '\u{2800}',
        ];
        for c in refused {
            assert!(!shown(&cmd(c)), "U+{:04X} passed", c as u32);
            assert_eq!(
                rule_of(&format!("Bash({})", &cmd(c)[5..])),
                None,
                "U+{:04X} made a rule",
                c as u32
            );
        }
        assert!(
            shown("Bash cargo test -p café"),
            "a plain space and accented text pass"
        );
    }
}
