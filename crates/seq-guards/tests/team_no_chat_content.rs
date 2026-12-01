//! A team is membership plus defaults, never a content grant (docs/design/workspace-hierarchy.md).
//! Team-level permission code in seq-peer must not name chat-content types or read chat messages;
//! inside a chat, only the membership powers mapped by `chat_permitted` may come from the team.
fn src(rel: &str) -> String {
    std::fs::read_to_string(format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The production part of a file: everything before its first test module.
fn production(s: &str) -> &str {
    s.split("#[cfg(test)]").next().unwrap_or(s)
}

const CONTENT: &[&str] = &[
    "Frame::Chat",
    "StreamSnapshot",
    "Envelope",
    "transcript",
    "messages",
    "chat_messages",
];

/// Membership modules only. Chat wire/stream/history/host/member stay out.
const OK_CRATE: &[&str] = &["consent", "id", "roster"];

const TEAM_CHAT_POWERS: &[&str] = &[
    "AddToOthersChat",
    "RemoveFromOthersChat",
    "ManageOthersChat",
];

fn content_hits(code: &str) -> Vec<&'static str> {
    CONTENT
        .iter()
        .copied()
        .filter(|b| code.contains(b))
        .collect()
}

/// First path segment of every `use crate::…` line.
fn crate_mods(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in code.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("use crate::") else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}

/// `TeamAction::…` names inside the `need = match action` of `chat_permitted`.
fn team_powers_in_chat(code: &str) -> Option<Vec<String>> {
    let start = code.find("fn chat_permitted")?;
    let body = &code[start..];
    let need = body.find("let need = match action")?;
    let after = &body[need..];
    let end = after.find("match (team, need)")?;
    let block = &after[..end];
    let mut powers = Vec::new();
    let mut rest = block;
    while let Some(i) = rest.find("TeamAction::") {
        let after_ta = &rest[i + "TeamAction::".len()..];
        let name: String = after_ta
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let len = name.len();
        if !name.is_empty() && !powers.contains(&name) {
            powers.push(name);
        }
        rest = &after_ta[len.min(after_ta.len())..];
    }
    Some(powers)
}

fn team_ok(code: &str) -> Result<(), String> {
    let hits = content_hits(code);
    if !hits.is_empty() {
        return Err(format!("team permission code names chat content: {hits:?}"));
    }
    for m in crate_mods(code) {
        if !OK_CRATE.contains(&m.as_str()) {
            return Err(format!(
                "use crate::{m} pulls in a non-membership module; only {OK_CRATE:?}"
            ));
        }
    }
    let powers = team_powers_in_chat(code)
        .ok_or_else(|| "chat_permitted need-match with TeamAction arms not found".to_string())?;
    if powers != TEAM_CHAT_POWERS {
        return Err(format!(
            "team powers inside a chat must be exactly {TEAM_CHAT_POWERS:?}, got {powers:?}"
        ));
    }
    Ok(())
}

#[test]
fn team_permission_code_never_reads_chat_content() {
    let src = src("crates/seq-peer/src/team.rs");
    let p = production(&src);
    team_ok(p).unwrap();
}

#[test]
fn the_scan_finds_a_planted_content_read() {
    let src = src("crates/seq-peer/src/team.rs");
    let clean = production(&src);
    assert!(team_ok(clean).is_ok(), "clean team.rs must pass");
    let planted = format!("{clean}\nfn planted() {{ let _ = Frame::Chat; }}\n");
    let err = team_ok(&planted).expect_err("a planted Frame::Chat must fail");
    assert!(
        err.contains("Frame::Chat"),
        "error must name the planted content: {err}"
    );
    for bad in [
        "StreamSnapshot",
        "Envelope",
        "transcript",
        "messages",
        "chat_messages",
    ] {
        let planted = format!("{clean}\nfn planted() {{ let _ = {bad}; }}\n");
        assert!(
            team_ok(&planted).is_err(),
            "planted {bad} must fail the content scan"
        );
    }
    let bad_import = format!("{clean}\nuse crate::wire::Frame;\n");
    let err = team_ok(&bad_import).expect_err("a chat-content import must fail");
    assert!(err.contains("wire"), "error must name the module: {err}");
}

#[test]
fn a_fourth_team_power_in_a_chat_fails_the_guard() {
    let src = src("crates/seq-peer/src/team.rs");
    let clean = production(&src);
    let marker =
        "Action::RemoveOthersAgent | Action::SetAccess => Some(TeamAction::ManageOthersChat),";
    assert!(
        clean.contains(marker),
        "chat_permitted arm for ManageOthersChat is the plant site"
    );
    let planted = clean.replace(
        marker,
        "Action::RemoveOthersAgent | Action::SetAccess => Some(TeamAction::ManageOthersChat),\n        Action::Delete => Some(TeamAction::SeeAllChats),",
    );
    let err = team_ok(&planted).expect_err("a fourth team power in chat_permitted must fail");
    assert!(
        err.contains("SeeAllChats") || err.contains("exactly"),
        "error must reject the fourth power: {err}"
    );
}
