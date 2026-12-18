//! ToS guard: status checks may test that token files exist, never open them.
#[test]
fn source_never_opens_files() {
    let s = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../seq-accounts/src/lib.rs"
    ))
    .unwrap();
    for bad in [
        "fs::read",
        "File::open",
        "read_to_string",
        "OpenOptions",
        "keyring",
        "security find-generic-password",
    ] {
        assert!(!s.contains(bad), "seq-accounts must not use {bad}");
    }
}
#[test]
fn no_automatic_account_selection_api() {
    let s = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../seq-accounts/src/lib.rs"
    ))
    .unwrap();
    for bad in [
        "fn rotate",
        "fn next_available",
        "fn pick_account",
        "fn least_used",
        "fn auto_switch",
    ] {
        assert!(!s.contains(bad), "auto-rotation API {bad} is not allowed");
    }
}
#[test]
fn only_directory_setup_uses_std_fs() {
    // Plan and identity come from CLI output; the only filesystem calls allowed are creating and
    // locking down account homes. Existence checks go through Path::exists / is_dir.
    // Removing an account deletes its home (providers-6, T66), so that one removal is allowed too;
    // nothing here reads a token.
    let s = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../seq-accounts/src/lib.rs"
    ))
    .unwrap();
    for (i, _) in s.match_indices("fs::") {
        let rest = &s[i + 4..];
        assert!(
            [
                "create_dir_all",
                "remove_dir_all",
                "set_permissions",
                "Permissions",
                "PermissionsExt"
            ]
            .iter()
            .any(|ok| rest.starts_with(ok)),
            "unexpected fs:: call: {}",
            &rest[..rest.len().min(30)]
        );
    }
}

#[test]
fn the_credential_store_holds_only_the_persons_own_proxy_key() {
    // The opt-in custom endpoint keeps the key the person pasted in seq-vault. That is the only store access in
    // seq-accounts: every call names the endpoint key, never a CLI's login.
    let s = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../seq-accounts/src/lib.rs"
    ))
    .unwrap();
    let calls: Vec<&str> = s
        .match_indices("seq_vault::connector_")
        .map(|(i, _)| &s[i..(i + 90).min(s.len())])
        .collect();
    assert!(!calls.is_empty(), "the scan found the endpoint key calls");
    for c in calls {
        assert!(
            c.contains("VAULT_KEY"),
            "a store call that is not the endpoint key: {c}"
        );
    }
    for bad in [
        "OsStore.get",
        "Store::get",
        "\"Claude Code-credentials\"",
        "\"Codex Auth\"",
    ] {
        assert!(!s.contains(bad), "seq-accounts must not use {bad}");
    }
}

/// Store reads in a sign-in source that are not the MCP sign-in's own refresh item (#719): the browser sign-ins keep
/// what they were given, and the one thing they read back is the refresh token they kept beside a connector's token.
/// The one read allowed is `connector_load_from(<store>, <id>, OAUTH_REFRESH_KEY)` whose third argument is exactly that
/// key; every other `connector_load_from` (a renamed import too), any other load, any `get` (spacing, lines and comments
/// ignored), a store type, a grouped or renamed `seq_vault` import, the key's name given to another value and the
/// switched store are reported.
fn foreign_store_reads(src: &str) -> Vec<String> {
    let code = without_comments(src);
    let s: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let call = "connector_load_from";
    let mut bad = vec![];
    let mut rest = String::new();
    let mut at = 0;
    while let Some(i) = s[at..].find(call).map(|i| at + i) {
        rest.push_str(&s[at..i]);
        let after = &s[i + call.len()..];
        // The call's arguments: from its `(` to the matching `)`, split at the commas outside any inner bracket.
        let (mut args, mut end, mut depth) = (vec![String::new()], None, 0);
        for (j, c) in after.char_indices().take_while(|_| after.starts_with('(')) {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = Some(i + call.len() + j + 1);
                break;
            }
            match (depth, c) {
                (1, ',') => args.push(String::new()),
                (1, '(') if j == 0 => {}
                _ => args.last_mut().unwrap().push(c),
            }
        }
        args.retain(|a| !a.is_empty());
        match end {
            Some(end) if args.len() == 3 && args[2] == "OAUTH_REFRESH_KEY" => at = end,
            _ => {
                bad.push(s[i..].chars().take(120).collect());
                at = i + call.len();
            }
        }
    }
    rest.push_str(&s[at..]);
    let pats = [
        "connector_load(",
        "load_from(",
        "seq_vault::load",
        "seq_vault::*",
        "seq_vault::{",
        "seq_vaultas",
        ".get(",
        "::get(",
        "Store::get",
        "default_store(",
        "OsStore",
        "ProfileStore",
        "asOAUTH_REFRESH_KEY",
        "constOAUTH_REFRESH_KEY",
        "staticOAUTH_REFRESH_KEY",
        "letOAUTH_REFRESH_KEY",
        "mutOAUTH_REFRESH_KEY",
    ];
    for pat in pats {
        for (i, _) in rest.match_indices(pat) {
            bad.push(rest[i..].chars().take(120).collect());
        }
    }
    bad
}

/// `src` with every comment (line, block, nested block) replaced by a space; string, raw string and char literals are
/// kept whole, so a `//` inside one is not a comment and a quote inside a char does not open a string.
fn without_comments(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let at = |i: usize| b.get(i).copied().unwrap_or('\0');
    let ident = |i: usize| i > 0 && (at(i - 1).is_alphanumeric() || at(i - 1) == '_');
    let (mut out, mut i) = (String::new(), 0);
    while i < b.len() {
        let start = i;
        match (at(i), at(i + 1)) {
            ('/', '/') => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
                out.push(' ');
                continue;
            }
            ('/', '*') => {
                let mut depth = 0;
                while i < b.len() {
                    match (at(i), at(i + 1)) {
                        ('/', '*') => (depth, i) = (depth + 1, i + 2),
                        ('*', '/') => (depth, i) = (depth - 1, i + 2),
                        _ => i += 1,
                    }
                    if depth == 0 {
                        break;
                    }
                }
                out.push(' ');
                continue;
            }
            ('r', '#' | '"') if !ident(i) || (at(i - 1) == 'b' && !ident(i - 1)) => {
                let hashes = b[i + 1..].iter().take_while(|c| **c == '#').count();
                if at(i + 1 + hashes) != '"' {
                    out.push(b[i]);
                    i += 1;
                    continue;
                }
                let close: Vec<char> = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                i += 2 + hashes;
                while i < b.len() && !b[i..].starts_with(&close) {
                    i += 1;
                }
                i += close.len();
            }
            ('"', _) => {
                i += 1;
                while i < b.len() && b[i] != '"' {
                    i += if b[i] == '\\' { 2 } else { 1 };
                }
                i += 1;
            }
            ('\'', '\\') => {
                i += 3;
                while i < b.len() && b[i] != '\'' {
                    i += 1;
                }
                i += 1;
            }
            ('\'', _) if at(i + 2) == '\'' => i += 3,
            _ => i += 1,
        }
        out.extend(&b[start..i.min(b.len())]);
    }
    out
}

/// Every source file of the sign-ins: `oauth.rs` and everything under `oauth/`.
fn sign_in_sources() -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../seq-accounts/src"));
    let mut out = vec![root.join("oauth.rs")];
    let mut dirs = vec![root.join("oauth")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out
}

#[test]
fn the_sign_ins_read_back_only_the_refresh_token_they_kept() {
    let files = sign_in_sources();
    assert!(
        files.iter().any(|f| f.ends_with("oauth/mcp.rs")),
        "the scan reaches the MCP sign-in: {files:?}"
    );
    for f in &files {
        let s = std::fs::read_to_string(f).unwrap();
        assert_eq!(foreign_store_reads(&s), Vec::<String>::new(), "{f:?}");
    }
    let mcp = files.iter().find(|f| f.ends_with("oauth/mcp.rs")).unwrap();
    let mcp = std::fs::read_to_string(mcp).unwrap();
    assert!(
        mcp.contains("connector_load_from("),
        "the scan sees the refresh read"
    );
    // Controls: each is caught. Another item's read; the refresh key named only in a comment, in another argument, in a
    // branch, or through a variable; a renamed import; a raw or spaced store get; a call through the trait; the switched
    // store; a call cut across lines.
    let planted = [
        r#"seq_vault::connector_load_from(store, id, "Claude Code-credentials");"#,
        "seq_vault::connector_load_from(store, id, OAUTH_KEY); // OAUTH_REFRESH_KEY",
        "seq_vault::connector_load_from(store, OAUTH_REFRESH_KEY, OAUTH_KEY);",
        "seq_vault::connector_load_from(store, id, if r { OAUTH_REFRESH_KEY } else { OAUTH_KEY });",
        "let k = OAUTH_KEY; seq_vault::connector_load_from(store, id, k); // OAUTH_REFRESH_KEY",
        "use seq_vault::connector_load_from as read; let _ = read(store, id, OAUTH_KEY);",
        "let v = store.get(&name);",
        "let v = store . get (&name);",
        "let v = <dyn seq_vault::Store>::get(store, &name);",
        "let v = seq_vault::default_store().get(&name);",
        "seq_vault::connector_load(id, OAUTH_KEY);",
        "seq_vault::connector_load_from(\n    store,\n    id,\n    OAUTH_KEY,\n);",
        // A comment holding the allowed argument, line or block; the key's name given
        // to another value; a get on a name already borrowed, or taken as a value; a grouped or renamed import; the
        // debug profile's store; a read after a string holding `//`.
        "seq_vault::connector_load_from(store, // , OAUTH_REFRESH_KEY)\n    id, OAUTH_KEY)",
        "seq_vault::connector_load_from(store, /* , OAUTH_REFRESH_KEY) */ id, OAUTH_KEY)",
        "seq_vault::connector_load_from(store, /* /* , OAUTH_REFRESH_KEY) */ */ id, OAUTH_KEY)",
        "use sequence_core::connectors::OAUTH_KEY as OAUTH_REFRESH_KEY;\nseq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY)",
        "const OAUTH_REFRESH_KEY: &str = \"Authorization\";\nseq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY)",
        "let OAUTH_REFRESH_KEY = OAUTH_KEY; seq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY)",
        "let n = &seq_vault::connector_name(id, OAUTH_KEY)?; let v = store.get(n);",
        "let g = seq_vault::Store::get; let v = g(store, n);",
        "use seq_vault::{connector_store_in, load as peer}; let k = peer(\"machine\");",
        "use seq_vault as v; let k = v::load(\"machine\");",
        "let v = seq_vault::ProfileStore::new(dir).get_all();",
        "let u = \"https://a.test\"; let v = store.get(n);",
        "let c = '\"'; let u = \"https://a.test\"; let v = store.get(n);",
        "let s = r#\"a \" b\"#; let u = \"https://a.test\"; let v = store.get(n);",
        "macro_rules! k { () => { OAUTH_KEY } } seq_vault::connector_load_from(store, id, k!())",
        "macro_rules! rd { ($k:expr) => { seq_vault::connector_load_from(store, id, $k) } } rd!(OAUTH_KEY)",
        "seq_vault::connector_load_from(store, id, { OAUTH_KEY })",
        "fn rd(s: &dyn Store, id: &str, k: &str) { seq_vault::connector_load_from(s, id, k) } rd(store, id, OAUTH_KEY)",
    ];
    for p in planted {
        assert!(!foreign_store_reads(p).is_empty(), "not caught: {p}");
    }
    for ok in [
        "let k = seq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY).map_err(vault);",
        "seq_vault::connector_load_from(\n    store,\n    &self.id,\n    OAUTH_REFRESH_KEY,\n)",
        // Comments and strings are not code: a URL, a `//` in a char or a string, a doc comment naming a store.
        "let u = \"https://a.test/x\"; // store.get(n)\nlet k = seq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY);",
        "/// [`seq_vault::ProfileStore`] /* store.get(n) */\nlet b = b'/'; let c = '\\''; let s = r#\"a \" // b\"#;",
    ] {
        assert_eq!(foreign_store_reads(ok), Vec::<String>::new(), "{ok}");
    }
}

fn history_violations(src: &str) -> Vec<String> {
    let src = without_comments(src);
    let mut pieces = Vec::new();
    if src.contains(".read_project_session(") {
        pieces.push(src.as_str());
    }
    for (start, line) in src
        .match_indices("fn read_project_session(")
        .chain(src.match_indices("\"history."))
    {
        let rest = &src[start..];
        if line.starts_with('"') && !rest.lines().next().unwrap().contains("=>") {
            continue;
        }
        let prefix = src[..start].rsplit('\n').next().unwrap();
        let indent = &prefix[..prefix.len() - prefix.trim_start().len()];
        let end = rest
            .find(&format!("\n{indent}\""))
            .filter(|_| line.starts_with('"'))
            .or_else(|| rest.find(&format!("\n{indent}}}")))
            .unwrap_or(rest.len());
        pieces.push(&rest[..end]);
    }
    pieces.into_iter().flat_map(history_reads).collect()
}

fn history_reads(piece: &str) -> Vec<String> {
    let mut bad = vec![];
    let flat: String = piece.split_whitespace().collect();
    for token in [
        "auth.json",
        ".credentials",
        "config.toml",
        "settings.json",
        ".claude.json",
        "keychain",
        "seq_vault",
        "fs::",
        "File::",
        "OpenOptions",
        "include_bytes!",
        "include_str!",
        "read_to_string(",
        "credential_ids_in(",
        "read_to_end(",
    ] {
        if flat.contains(token) {
            bad.push(token.to_owned());
        }
    }
    if flat.contains("fnread_project_session(") && !flat.contains("open_listed(") {
        bad.push("missing checked open".into());
    }
    bad
}

#[test]
fn project_history_opens_only_checked_transcripts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut dirs = vec![root.join("seq-bridge/src"), root.join("core/src")];
    let (mut reader, mut call, mut rpc) = (false, false, false);
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let src = std::fs::read_to_string(&path).unwrap();
                if path
                    .components()
                    .any(|part| part.as_os_str() == "project_history")
                {
                    assert!(
                        history_reads(&without_comments(&src)).is_empty(),
                        "{path:?}"
                    );
                }
                if !src.contains("read_project_session") && !src.contains("\"history.") {
                    continue;
                }
                reader |= src.contains("fn read_project_session(");
                call |= src.contains(".read_project_session(");
                rpc |= src.contains("\"history.list\" =>");
                assert_eq!(history_violations(&src), Vec::<String>::new(), "{path:?}");
                for marker in [
                    "fn read_project_session(",
                    ".read_project_session(",
                    "\"history.list\" =>",
                ] {
                    if src.contains(marker) {
                        let planted = src.replacen(
                            marker,
                            &format!(r#"{marker} std::fs::read(root.join(".credentials.json"))?;"#),
                            1,
                        );
                        assert!(
                            !history_violations(&planted).is_empty(),
                            "missed planted read at {marker} in {path:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(reader && call && rpc);
}

#[test]
fn project_history_scan_finds_a_planted_read_at_each_boundary() {
    for src in [
        "pub fn read_project_session() { BODY open_listed(root, file, never, max) }",
        r#"        "history.import" => { BODY import() },"#,
        "fn scan() { BODY never.read_project_session() }",
    ] {
        assert!(history_violations(&src.replace("BODY", "")).is_empty());
        let planted = src.replace("BODY", r#"std::fs::read(root.join(".credentials.json"))?;"#);
        assert!(!history_violations(&planted).is_empty(), "{src}");
        for read in [
            r#"std::fs::read(home.join("auth.json"))"#,
            "File :: open(path)",
        ] {
            assert!(
                !history_violations(&src.replace("BODY", read)).is_empty(),
                "{src}"
            );
        }
    }
}
