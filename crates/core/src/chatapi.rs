//! The chat back ends for the Pilots redesign as JSON commands: one name and one argument object in, one JSON value or
//! `{ code, message }` out. `seqd chat` and a shell call [`call`]; the names and shapes are docs/CORE-API.md "Chat back
//! ends for the Pilots redesign", and a test keeps [`COMMANDS`] and that table the same set.
use crate::store::Store;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: "invalid",
            message: message.into(),
        }
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "not_found",
            message: message.into(),
        }
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "conflict",
            message: message.into(),
        }
    }
    /// What the asker may not have: a path outside the roots another of the person's computers allows, or a secret.
    pub fn refused(message: impl Into<String>) -> Self {
        Self {
            code: "refused",
            message: message.into(),
        }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        Self {
            code: "store",
            message: e.to_string(),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

pub const COMMANDS: &[&str] = &[
    "pilots_status",
    "pilot_set",
    "pilot_pause",
    "pilots_pause_all",
    "pilot_defaults_get",
    "pilot_defaults_set",
    "pilot_create",
    "pilot_export",
    "thread_unread",
    "thread_mark_seen",
    "thread_replies_summary",
    "goal_get",
    "goal_set",
    "goal_pause",
    "goal_stop",
    "queue_list",
    "queue_add",
    "queue_edit",
    "queue_remove",
    "queue_reorder",
    "queue_take_next",
    "turn_aside",
    "slash_commands",
    "slash_parse",
    "turn_retry",
    "turn_resume_at",
    "turn_switch_model",
    "turn_next_get",
    "turns_due",
    "places_list",
];

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, ApiError> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| ApiError::invalid(format!("{key}: {e}")))
}

fn out(v: impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(|e| ApiError::invalid(e.to_string()))
}

/// A Pilot written out as a Claude Code sub-agent file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exported {
    pub path: String,
    pub text: String,
}

/// `pilot_export`: the Pilot as `<folder>/.claude/agents/<id>.md` ([`crate::pilots::export`]), written whole. A file
/// of that name that is not a Sequence export (no `seq-agent` key) is never replaced.
pub fn pilot_export(
    store: &Store,
    id: &str,
    folder: &std::path::Path,
) -> Result<Exported, ApiError> {
    let t = store
        .teammate(id)?
        .ok_or_else(|| ApiError::not_found(format!("There is no pilot @{id}.")))?;
    let text = crate::pilots::export(&t).map_err(ApiError::invalid)?;
    if !folder.is_dir() {
        return Err(ApiError::invalid(format!(
            "{} is not a folder.",
            folder.display()
        )));
    }
    let dir = crate::profiles::REPO_DIR
        .split('/')
        .fold(folder.to_path_buf(), |d, p| d.join(p));
    let path = dir.join(format!("{}.md", t.id));
    let ours = |old: &str| old.lines().any(|l| l.starts_with("seq-agent:"));
    if std::fs::read_to_string(&path).is_ok_and(|old| !ours(&old)) {
        return Err(ApiError::conflict(format!(
            "{} already exists and is not a Pilot's export.",
            path.display()
        )));
    }
    let io =
        |e: std::io::Error| ApiError::invalid(format!("Could not write {}: {e}", path.display()));
    std::fs::create_dir_all(&dir).map_err(io)?;
    let part = dir.join(format!(".{}.md.part", t.id));
    std::fs::write(&part, &text).map_err(io)?;
    std::fs::rename(&part, &path).map_err(io)?;
    Ok(Exported {
        path: path.to_string_lossy().into_owned(),
        text,
    })
}

/// Run one command on `store`.
pub fn call(store: &Store, cmd: &str, args: &Value) -> Result<Value, ApiError> {
    let (cmd, args) = (&*crate::legacy::cmd(cmd), &*crate::legacy::args(args));
    let id = || arg::<String>(args, "id");
    match cmd {
        "pilots_status" => out(store.pilots_status()?),
        "pilot_set" => out(store.pilot_set(&id()?, args.get("pilot").unwrap_or(&Value::Null))?),
        "pilot_pause" => out(store.pilot_pause(&id()?, arg(args, "paused")?)?),
        "pilots_pause_all" => out(store.pilots_pause_all(arg(args, "paused")?)?),
        "pilot_defaults_get" => out(store.pilot_defaults()?),
        "pilot_defaults_set" => {
            crate::pilots::strict_permission(args.get("permission"))?;
            let d = serde_json::from_value(args.clone())
                .map_err(|e| ApiError::invalid(e.to_string()))?;
            out(store.set_pilot_defaults(&d)?)
        }
        "pilot_create" => out(store.pilot_create(&arg(args, "draft")?)?),
        "pilot_export" => {
            let folder: String = arg(args, "folder")?;
            out(pilot_export(store, &id()?, std::path::Path::new(&folder))?)
        }
        "thread_unread" => {
            let ids: Option<Vec<i64>> = arg(args, "thread_ids")?;
            out(store.thread_unread(ids.as_deref())?)
        }
        "thread_mark_seen" => {
            out(store.thread_mark_seen(arg(args, "thread_id")?, arg(args, "message_id")?)?)
        }
        "thread_replies_summary" => {
            out(store.thread_replies_summary(&arg::<Vec<i64>>(args, "message_ids")?)?)
        }
        "goal_get" => out(store.goal_get(arg(args, "thread_id")?)?),
        "goal_set" => {
            let steps: Option<_> = arg(args, "steps")?;
            let title: String = arg(args, "title")?;
            let due: Option<i64> = arg(args, "due_at")?;
            let g = store.goal_set(arg(args, "thread_id")?, &title, steps.unwrap_or_default())?;
            let open = g.state != crate::goals::GoalState::Done;
            match (args.get("due_at").is_some() && open, g.id) {
                (true, Some(id)) if g.due_at != due => out(store.goal_due(id, due)?),
                _ => out(g),
            }
        }
        "goal_pause" => out(store.goal_pause(arg(args, "id")?, arg(args, "paused")?)?),
        "goal_stop" => out(store.goal_stop(arg(args, "id")?)?),
        "queue_list" => out(store.queue_list(arg(args, "thread_id")?)?),
        "queue_add" => {
            out(store.queue_add(arg(args, "thread_id")?, &arg::<String>(args, "text")?)?)
        }
        "queue_edit" => out(store.queue_edit(arg(args, "id")?, &arg::<String>(args, "text")?)?),
        "queue_remove" => out(store.queue_remove(arg(args, "id")?)?),
        "queue_reorder" => {
            out(store.queue_reorder(arg(args, "thread_id")?, &arg::<Vec<i64>>(args, "ids")?)?)
        }
        "queue_take_next" => out(store.queue_take_next(arg(args, "thread_id")?)?),
        "turn_aside" => {
            out(store.turn_aside(arg(args, "thread_id")?, &arg::<String>(args, "prompt")?)?)
        }
        "slash_commands" => out(crate::slash::COMMANDS
            .iter()
            .map(|c| serde_json::json!({ "name": c.name, "args": c.args, "summary": c.summary }))
            .collect::<Vec<_>>()),
        "slash_parse" => out(crate::slash::parse(&arg::<String>(args, "text")?).transpose()?),
        "turn_retry" => out(store.turn_retry(arg(args, "thread_id")?)?),
        "turn_resume_at" => out(store.turn_resume_at(arg(args, "thread_id")?, arg(args, "at")?)?),
        "turn_switch_model" => out(store.turn_switch_model(
            arg(args, "thread_id")?,
            &arg::<String>(args, "provider")?,
            &arg::<String>(args, "model")?,
            arg::<Option<String>>(args, "effort")?.as_deref(),
        )?),
        "turn_next_get" => out(store.turn_next_get(arg(args, "thread_id")?)?),
        "turns_due" => out(store.turns_due(arg(args, "now")?)?),
        "places_list" => out(store
            .places_list(arg::<Option<i64>>(args, "now")?.unwrap_or_else(crate::store::now))?),
        _ => Err(ApiError {
            code: "unknown_command",
            message: format!("There is no command {cmd}."),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The command names the CORE-API section's tables list, read from the doc itself.
    fn documented() -> Vec<String> {
        let doc = include_str!("../../../docs/CORE-API.md").replace('\r', "");
        let start = doc
            .find("\n## Chat back ends for the Pilots redesign")
            .expect("the section exists");
        let rest = &doc[start + 1..];
        let section = &rest[..rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3)];
        section
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .filter_map(|l| l.split('`').next())
            .map(String::from)
            .collect()
    }

    #[test]
    fn every_command_is_documented_and_every_documented_command_runs() {
        let mut doc = documented();
        doc.sort();
        let mut ours: Vec<String> = COMMANDS.iter().map(|c| c.to_string()).collect();
        ours.sort();
        assert_eq!(doc, ours);
        let s = Store::memory_db().unwrap();
        for c in COMMANDS {
            let r = call(&s, c, &json!({}));
            assert!(
                r.as_ref()
                    .map_or_else(|e| e.code != "unknown_command", |_| true),
                "{c}: {r:?}"
            );
        }
        assert_eq!(
            call(&s, "no_such", &json!({})).unwrap_err().code,
            "unknown_command"
        );
    }

    #[test]
    fn unread_and_replies_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let m = s.add_message(t, "agent", "text", "Three tiers.").unwrap();
        let u = call(&s, "thread_unread", &json!({ "thread_ids": [t] })).unwrap();
        assert_eq!(
            u,
            json!([{ "thread_id": t, "unread": 1, "last_seen_id": 0 }])
        );
        let seen = call(&s, "thread_mark_seen", &json!({ "thread_id": t })).unwrap();
        assert_eq!(
            seen,
            json!({ "thread_id": t, "unread": 0, "last_seen_id": m })
        );
        assert_eq!(
            call(&s, "thread_unread", &json!({})).unwrap()[0]["unread"],
            0
        );
        let r = call(&s, "thread_replies_summary", &json!({ "message_ids": [m] })).unwrap();
        assert_eq!(
            r,
            json!([{ "message_id": m, "replies": 0, "last_reply_at": null, "thread_ids": [], "preview": [] }])
        );
        assert_eq!(
            call(&s, "thread_replies_summary", &json!({}))
                .unwrap_err()
                .code,
            "invalid"
        );
    }

    #[test]
    fn goal_commands_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Pricing editor", "claude", None).unwrap();
        assert_eq!(
            call(&s, "goal_get", &json!({ "thread_id": t })).unwrap(),
            json!(null)
        );
        let g = call(&s, "goal_set", &json!({ "thread_id": t, "title": "Pricing editor live on Nova",
            "steps": [{ "text": "Build editor", "owner": { "provider": "cursor", "model": "composer-2" }, "state": "running" }] }))
        .unwrap();
        let id = g["id"].as_i64().unwrap();
        assert_eq!(
            g["steps"],
            json!([{ "id": "s1", "text": "Build editor",
            "owner": { "provider": "cursor", "model": "composer-2" }, "state": "running" }])
        );
        assert_eq!(
            (g["state"].as_str(), g["source"].as_str()),
            (Some("active"), Some("goal"))
        );
        assert_eq!(call(&s, "goal_get", &json!({ "thread_id": t })).unwrap(), g);
        assert_eq!(
            call(&s, "goal_pause", &json!({ "id": id, "paused": true })).unwrap()["state"],
            "paused"
        );
        assert_eq!(
            call(&s, "goal_stop", &json!({ "id": id })).unwrap()["state"],
            "stopped"
        );
        assert_eq!(
            call(&s, "goal_stop", &json!({ "id": id }))
                .unwrap_err()
                .code,
            "conflict"
        );
        assert_eq!(
            call(&s, "goal_set", &json!({ "thread_id": t }))
                .unwrap_err()
                .code,
            "invalid"
        );
    }

    #[test]
    fn queue_commands_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let a = call(
            &s,
            "queue_add",
            &json!({ "thread_id": t, "text": "Ask Jordan for final copy" }),
        )
        .unwrap();
        let b = call(
            &s,
            "queue_add",
            &json!({ "thread_id": t, "text": "Draft the launch email" }),
        )
        .unwrap();
        assert_eq!(
            a,
            // `who` is null for the person's own message (CORE-API QueueItem); one the app queued names its sender.
            json!({ "id": a["id"], "thread_id": t, "text": "Ask Jordan for final copy", "order": 1, "who": null })
        );
        let q = call(
            &s,
            "queue_reorder",
            &json!({ "thread_id": t, "ids": [b["id"], a["id"]] }),
        )
        .unwrap();
        assert_eq!(q[0]["id"], b["id"]);
        let e = call(
            &s,
            "queue_edit",
            &json!({ "id": b["id"], "text": "Draft the email" }),
        )
        .unwrap();
        assert_eq!(
            (e["text"].as_str(), e["order"].as_i64()),
            (Some("Draft the email"), Some(1))
        );
        assert_eq!(
            call(&s, "queue_take_next", &json!({ "thread_id": t })).unwrap()["text"],
            "Draft the email"
        );
        assert_eq!(
            call(&s, "queue_remove", &json!({ "id": a["id"] })).unwrap(),
            json!(true)
        );
        assert_eq!(
            call(&s, "queue_list", &json!({ "thread_id": t })).unwrap(),
            json!([])
        );
        assert_eq!(
            call(&s, "queue_take_next", &json!({ "thread_id": t })).unwrap(),
            json!(null)
        );
    }

    #[test]
    fn slash_commands_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        assert_eq!(
            call(&s, "slash_commands", &json!({})).unwrap(),
            json!([{ "name": "btw", "args": "question", "summary": "Ask on the side while the turn keeps going" }])
        );
        assert_eq!(
            call(
                &s,
                "slash_parse",
                &json!({ "text": "/btw is Notion cheaper?" })
            )
            .unwrap(),
            json!({ "command": "btw", "prompt": "is Notion cheaper?" })
        );
        assert_eq!(
            call(&s, "slash_parse", &json!({ "text": "/usr/bin" })).unwrap(),
            json!(null)
        );
        assert_eq!(
            call(&s, "slash_parse", &json!({ "text": "/btw" }))
                .unwrap_err()
                .code,
            "invalid"
        );
        let a = call(
            &s,
            "turn_aside",
            &json!({ "thread_id": t, "prompt": "is Notion cheaper?" }),
        )
        .unwrap();
        assert_eq!(
            (
                a["parent"].as_i64(),
                a["agent"].as_str(),
                a["readonly"].as_bool()
            ),
            (Some(t), Some("claude"), Some(true))
        );
        assert!(a["side_thread_id"].as_i64().unwrap() > t);
    }

    #[test]
    fn next_turn_commands_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let own = s
            .add_message(
                t,
                "user",
                "text",
                "Rebuild the editor with an annual toggle",
            )
            .unwrap();
        // Changed contract (#327 round 2): only a prompt a turn of the owner's vouched for is sent again.
        s.mark_own_prompt(t, own).unwrap();
        let n = call(
            &s,
            "turn_switch_model",
            &json!({ "thread_id": t, "provider": "codex", "model": "gpt-6-sol" }),
        )
        .unwrap();
        assert_eq!(
            n,
            json!({ "thread_id": t, "resume_at": null, "agent": "codex", "model": "gpt-6-sol" })
        );
        let n = call(
            &s,
            "turn_resume_at",
            &json!({ "thread_id": t, "at": 2_000 }),
        )
        .unwrap();
        assert_eq!(n["resume_at"], 2_000);
        assert_eq!(
            call(&s, "turn_next_get", &json!({ "thread_id": t })).unwrap(),
            n
        );
        let r = call(&s, "turn_retry", &json!({ "thread_id": t })).unwrap();
        assert_eq!(
            r,
            json!({ "thread_id": t, "prompt": "Rebuild the editor with an annual toggle", "agent": "codex", "model": "gpt-6-sol" })
        );
        assert_eq!(
            call(&s, "turns_due", &json!({ "now": 2_000 })).unwrap(),
            json!([r])
        );
        assert_eq!(
            call(&s, "turn_resume_at", &json!({ "thread_id": t, "at": null })).unwrap()
                ["resume_at"],
            json!(null)
        );
    }

    #[test]
    fn pilot_commands_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let d = call(
            &s,
            "pilot_defaults_set",
            &json!({ "agent": "claude", "sandbox": "This Mac" }),
        )
        .unwrap();
        assert_eq!(d["sandbox"], "This Mac");
        assert_eq!(call(&s, "pilot_defaults_get", &json!({})).unwrap(), d);
        assert_eq!(
            call(
                &s,
                "pilot_defaults_set",
                &json!({ "permission": "sometimes" })
            )
            .unwrap_err()
            .code,
            "invalid"
        );
        let t = call(&s, "pilot_create", &json!({ "draft": { "name": "Atlas" } })).unwrap();
        assert_eq!(
            (t["id"].as_str(), t["sandbox"].as_str()),
            (Some("atlas"), Some("This Mac"))
        );
        let t = call(
            &s,
            "pilot_set",
            &json!({ "id": "atlas", "pilot": { "skills": ["summaries"] } }),
        )
        .unwrap();
        assert_eq!(t["skills"], json!(["summaries"]));
        let p = call(&s, "pilot_pause", &json!({ "id": "atlas", "paused": true })).unwrap();
        assert_eq!(
            p,
            json!({ "paused": true, "pilots": ["atlas"], "running": [] })
        );
        assert_eq!(
            call(&s, "pilot_pause", &json!({ "id": "atlas" }))
                .unwrap_err()
                .code,
            "invalid"
        );
        let all = call(&s, "pilots_pause_all", &json!({ "paused": false })).unwrap();
        assert_eq!(all["pilots"], json!(["atlas"]));
        let st = call(&s, "pilots_status", &json!({})).unwrap();
        assert_eq!(
            st,
            json!([{ "id": "atlas", "state": "idle", "watching": 0, "asks": 0, "task": null, "where": null, "thread_id": null }])
        );
    }

    /// Export to .claude/agents: the Pilot's agent file lands in the named folder, again replaces our own export, and a
    /// hand-written file of that name is left alone.
    #[test]
    fn pilot_export_writes_the_agent_file_and_never_replaces_a_hand_written_one() {
        let s = Store::memory_db().unwrap();
        call(
            &s,
            "pilot_create",
            &json!({ "draft": { "name": "Atlas", "agent": "claude" } }),
        )
        .unwrap();
        let home =
            std::env::temp_dir().join(format!("seq-pilot-export-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let folder = home.to_string_lossy().into_owned();
        let e = call(
            &s,
            "pilot_export",
            &json!({ "id": "atlas", "folder": folder }),
        )
        .unwrap();
        let path = home.join(".claude").join("agents").join("atlas.md");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            (e["path"].as_str(), e["text"].as_str()),
            (Some(path.to_string_lossy().as_ref()), Some(text.as_str()))
        );
        assert_eq!(
            text,
            crate::pilots::export(&s.teammate("atlas").unwrap().unwrap()).unwrap()
        );
        call(
            &s,
            "pilot_set",
            &json!({ "id": "atlas", "pilot": { "done_when": "the tests ran green." } }),
        )
        .unwrap();
        call(
            &s,
            "pilot_export",
            &json!({ "id": "atlas", "folder": folder }),
        )
        .unwrap();
        let again = std::fs::read_to_string(&path).unwrap();
        assert!(
            again.contains("seq-done-when: the tests ran green."),
            "our own export is replaced: {again}"
        );
        let mine = "---\nname: atlas\n---\nMine.\n";
        std::fs::write(&path, mine).unwrap();
        let refused = call(
            &s,
            "pilot_export",
            &json!({ "id": "atlas", "folder": folder }),
        )
        .unwrap_err();
        assert_eq!(refused.code, "conflict");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        let ghost = call(
            &s,
            "pilot_export",
            &json!({ "id": "ghost", "folder": folder }),
        )
        .unwrap_err();
        assert_eq!(ghost.code, "not_found");
        let nowhere = call(&s, "pilot_export", &json!({ "id": "atlas" })).unwrap_err();
        assert_eq!(nowhere.code, "invalid", "no folder, no write");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn goal_set_takes_a_due_date_keeps_it_when_absent_and_clears_it_with_null() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Pricing editor", "claude", None).unwrap();
        let set = |args: Value| call(&s, "goal_set", &args).unwrap();
        let g = set(
            json!({ "thread_id": t, "title": "Pricing editor live", "due_at": 1_793_400_000_000_i64 }),
        );
        assert_eq!(g["due_at"], 1_793_400_000_000_i64);
        assert_eq!(
            set(json!({ "thread_id": t, "title": "Pricing editor live on Nova" }))["due_at"],
            1_793_400_000_000_i64
        );
        assert_eq!(
            set(json!({ "thread_id": t, "title": "Pricing editor live", "due_at": null }))
                ["due_at"],
            json!(null)
        );
        let stopped = call(&s, "goal_stop", &json!({ "id": g["id"] })).unwrap();
        assert_eq!(
            s.goal_due(stopped["id"].as_i64().unwrap(), Some(1))
                .unwrap_err()
                .code,
            "conflict"
        );
    }
}
