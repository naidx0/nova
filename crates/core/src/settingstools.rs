//! The settings tools a Pilot reaches from inside a thread (`settings_read`, `settings_change`: agents
//! can read the person's settings and configure them for the person). They read and write the same documents the
//! Settings pages save ([`crate::settings`]): Main, or the thread's workspace's overrides. A change to what an agent may
//! do, where it runs, what it may spend or which tools it has ([`ASK_FIRST`]) is never made on the agent's word alone:
//! it posts an approval card naming the change, and only the person's Approve on that card applies it, even under full
//! autonomy. Every call leaves one quiet activity row, as the other thread tools do.
use crate::settings::KEYS;
use crate::store::Store;
use crate::threadtools::{Scope, APPROVAL_OPTIONS};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Map, Value};

/// The keys an agent changes only with the person's yes on a card, whatever its own permission.
pub const ASK_FIRST: [&str; 11] = [
    "permission",
    "sandbox",
    "daily_spend_limit",
    "tools_enabled",
    "source_control_hosts",
    "commit_writing",
    "writing_instructions",
    "source_control_extra_hosts",
    "local_runs",
    "devices_enabled",
    "device_host",
];
/// Who the person on this computer answers a card as (the chat view's pick); an answer by anyone else does not approve.
pub const PERSON_ANSWER: &str = "me";
/// The card's tag that carries the change it asks about, so the yes applies exactly what the card showed.
const CARD_TAG: &str = "settings";
/// How the activity row of a change that was made starts.
const CHANGED: &str = "changed ";
/// How far back a repeat call looks for its card (rows of the thread, newest first).
const LOOK_BACK: i64 = 1000;

/// A key's name as the Settings pages write it.
fn key_name(key: &str) -> String {
    let words = key.replace('_', " ");
    match key {
        "tools_enabled" => "Tools".into(),
        "source_control_hosts" => "Source control".into(),
        "commit_writing" => "Commit and pull request writing".into(),
        "writing_instructions" => "Writing instructions".into(),
        "source_control_extra_hosts" => "GitHub hosts".into(),
        "local_runs" => "Agents on this computer".into(),
        "devices_enabled" => "Linked computers".into(),
        "device_host" => "Host computer".into(),
        "worktrees_from_origin" => "New worktrees start from origin".into(),
        "worktree_branch_prefix" => "Branch prefix".into(),
        "show_marks" => "Show marks".into(),
        _ => capital(&words),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A value in words: `act_then_tell` reads "Act then tell", a limit "$20", a switch "On" or "Off".
fn value_words(key: &str, v: &Value) -> String {
    match v {
        Value::Null => "none".into(),
        Value::Bool(on) => if *on { "On" } else { "Off" }.into(),
        Value::Number(n) if key == "daily_spend_limit" => format!("${n}"),
        Value::Number(n) => n.to_string(),
        Value::String(s) => capital(&s.replace('_', " ")),
        Value::Object(m) if key == "default_model" => m
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| format!("{k} {}", value_words("", v).to_lowercase()))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(_) => v.to_string(),
    }
}

impl Store {
    /// The workspace a thread's settings live under, when it is one this store knows (`None`: Main only).
    fn settings_workspace(&self, thread_id: i64) -> Result<Option<String>, String> {
        let ws = self.thread_workspace(thread_id).map_err(err)?;
        Ok(ws.filter(|w| self.workspace(w).ok().flatten().is_some()))
    }

    /// `settings_read`: Main's values, the thread's workspace's values in force and where each comes from, and every key
    /// with what it takes and whether it asks the person first.
    pub fn tool_settings_read(&self, scope: &Scope) -> Result<Value, String> {
        self.tool_check(scope, false)?;
        let main = self.app_settings(None).map_err(api)?;
        let ws = self.settings_workspace(scope.thread_id)?;
        let here = match &ws {
            Some(w) => {
                let a = self.app_settings(Some(w)).map_err(api)?;
                json!({"values": a.values, "source": a.source})
            }
            None => Value::Null,
        };
        let keys: Vec<Value> = KEYS
            .iter()
            .map(
                |(k, takes)| json!({"key": k, "takes": takes, "asks_first": ASK_FIRST.contains(k)}),
            )
            .collect();
        self.activity(scope, "settings_read", "read the settings")
            .map_err(err)?;
        let notify = self
            .notify_settings()
            .ok()
            .and_then(|n| serde_json::to_value(n).ok())
            .unwrap_or(Value::Null);
        let privacy = self
            .privacy()
            .ok()
            .and_then(|p| serde_json::to_value(p).ok())
            .unwrap_or(Value::Null);
        let runtime = self
            .runtime_settings()
            .ok()
            .and_then(|r| serde_json::to_value(r).ok())
            .unwrap_or(Value::Null);
        let spend_cap = self
            .spend_cap(&Err(String::new()))
            .ok()
            .and_then(|c| serde_json::to_value(c).ok())
            .unwrap_or(Value::Null);
        Ok(json!({
            "main": main.values,
            "workspace": ws,
            "this_workspace": here,
            "keys": keys,
            "notify": notify,
            "privacy": privacy,
            "runtime": runtime,
            "spend_cap": spend_cap,
        }))
    }

    /// `settings_change`: `patch` checked first (fail closed: an unknown key or a value outside what it takes refuses the
    /// whole patch, and nothing is written). Without an [`ASK_FIRST`] key it is applied now and returns `{changed,
    /// workspace, values}`; with one, an approval card naming the change is posted and it returns `{ask_id, asks_first}`
    /// for [`Store::tool_settings_approved`] once the person picks. A repeat call for the same change while its card is
    /// still open (unanswered, or approved after the first call stopped waiting) returns that card instead of a second.
    pub fn tool_settings_change(
        &self,
        scope: &Scope,
        this_workspace: bool,
        patch: &Value,
    ) -> Result<Value, String> {
        self.tool_check(scope, true)?;
        let ws = if this_workspace {
            Some(self.settings_workspace(scope.thread_id)?.ok_or(
                "This thread is not in a workspace: change Main instead (this_workspace false).",
            )?)
        } else {
            None
        };
        let entries = patch
            .as_object()
            .filter(|m| !m.is_empty())
            .ok_or("Name at least one setting to change, as {key: value}.")?;
        self.app_settings_check(ws.as_deref(), patch).map_err(api)?;
        let asks: Vec<&str> = entries
            .keys()
            .map(String::as_str)
            .filter(|k| ASK_FIRST.contains(k))
            .collect();
        if asks.is_empty() {
            return self.settings_apply(scope, ws.as_deref(), entries);
        }
        let asked = json!({"workspace": ws, "patch": patch});
        if let Some(id) = self.open_settings_card(scope.thread_id, &asked)? {
            return Ok(json!({"thread_id": scope.thread_id, "ask_id": id, "asks_first": asks}));
        }
        let now = self.app_settings(ws.as_deref()).map_err(api)?.values;
        let lines: Vec<String> = entries
            .iter()
            .map(|(k, v)| {
                let to = if v.is_null() && ws.is_some() {
                    "what Main has".to_string()
                } else {
                    value_words(k, v)
                };
                format!("{}: {} to {}", key_name(k), value_words(k, &now[k]), to)
            })
            .chain([match &ws {
                Some(_) => "Only this workspace.".to_string(),
                None => "Every workspace that does not set its own.".to_string(),
            }])
            .collect();
        let title = match entries.iter().next() {
            Some((k, v)) if entries.len() == 1 && !v.is_null() => {
                format!(
                    "Change {} to {}?",
                    key_name(k).to_lowercase(),
                    value_words(k, v)
                )
            }
            _ => format!("Change {} settings?", entries.len()),
        };
        let row = json!({"type": "card", "card": "question", "title": title, "body": lines.join("\n"),
            "options": APPROVAL_OPTIONS, "ask": true, CARD_TAG: asked});
        let id = self
            .add_message_by(
                scope.thread_id,
                "assistant",
                "card",
                &row.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
        self.activity(scope, "settings_change", "asked to change the settings")
            .map_err(err)?;
        Ok(json!({"thread_id": scope.thread_id, "ask_id": id, "asks_first": asks}))
    }

    /// The person's pick on a settings card `ask`: Approve (by the person, [`PERSON_ANSWER`]) applies exactly the change
    /// the card carries; anything else changes nothing and says so. `Ok(None)` while the card is unanswered.
    pub fn tool_settings_approved(&self, scope: &Scope, ask: i64) -> Result<Option<Value>, String> {
        self.tool_check(scope, true)?;
        let asked = self.settings_card_payload(scope.thread_id, ask)?;
        let Some(pick) = self.person_pick(scope.thread_id, ask)? else {
            return Ok(None);
        };
        if pick != APPROVAL_OPTIONS[0] {
            return Err(format!("The person picked {pick}: nothing changed."));
        }
        let ws = asked["workspace"].as_str();
        let entries = asked["patch"].as_object().cloned().unwrap_or_default();
        if self.settings_card_applied(scope.thread_id, ask)? {
            let now = self.app_settings(ws).map_err(api)?;
            return Ok(Some(json!({
                "changed": entries.keys().collect::<Vec<_>>(),
                "workspace": ws,
                "values": now.values,
            })));
        }
        self.settings_apply_card(scope, ws, &entries, Some(ask))
            .map(Some)
    }

    /// Applies an approved settings card directly from the app UI (e.g. when the person clicks Approve in chat, even
    /// after the MCP tool's wait timed out). Returns `Ok(None)` if `ask` is not a settings card or is not approved.
    pub fn apply_approved_settings_card(
        &self,
        thread_id: i64,
        ask: i64,
    ) -> Result<Option<Value>, String> {
        let Ok(asked) = self.settings_card_payload(thread_id, ask) else {
            return Ok(None);
        };
        if self.person_pick(thread_id, ask)?.as_deref() != Some(APPROVAL_OPTIONS[0]) {
            return Ok(None);
        }
        let ws = asked["workspace"].as_str();
        let entries = asked["patch"].as_object().cloned().unwrap_or_default();
        if self.settings_card_applied(thread_id, ask)? {
            let now = self.app_settings(ws).map_err(api)?;
            return Ok(Some(json!({
                "changed": entries.keys().collect::<Vec<_>>(),
                "workspace": ws,
                "values": now.values,
            })));
        }
        let pilot = self
            .conn
            .query_row(
                "SELECT author FROM messages WHERE thread_id=?1 AND id=?2",
                params![thread_id, ask],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(err)?
            .flatten()
            .unwrap_or_else(|| PERSON_ANSWER.into());
        let scope = Scope {
            thread_id,
            pilot,
            read_only: false,
            on_its_own: false,
        };
        self.settings_apply_card(&scope, ws, &entries, Some(ask))
            .map(Some)
    }

    fn settings_card_payload(&self, thread_id: i64, ask: i64) -> Result<Value, String> {
        let card: Option<String> = self
            .conn
            .query_row(
                "SELECT body FROM messages WHERE thread_id=?1 AND id=?2 AND kind='card'",
                params![thread_id, ask],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        let card: Value = card
            .and_then(|b| crate::json_from_str(&b).ok())
            .unwrap_or_default();
        card.get(CARD_TAG)
            .filter(|_| card["ask"] == true)
            .cloned()
            .ok_or_else(|| format!("Message {ask} is not a settings card in this thread."))
    }

    fn settings_card_applied(&self, thread_id: i64, ask: i64) -> Result<bool, String> {
        let mut s = self
            .conn
            .prepare_cached(
                "SELECT body FROM messages WHERE thread_id=?1 AND id>?2 AND kind='activity' ORDER BY id DESC LIMIT ?3",
            )
            .map_err(err)?;
        let rows = s
            .query_map(params![thread_id, ask, LOOK_BACK], |r| {
                r.get::<_, String>(0)
            })
            .map_err(err)?;
        for body in rows {
            let v: Value = serde_json::from_str(&body.map_err(err)?).unwrap_or_default();
            if v["tool"] == "settings_change" && v["ask"].as_i64() == Some(ask) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The card already asking for exactly `asked` (`{workspace, patch}`), posted since the last change made here and not
    /// turned down: a repeat call waits on it instead of asking twice, and a yes given after the first call stopped
    /// waiting still counts.
    fn open_settings_card(&self, thread_id: i64, asked: &Value) -> Result<Option<i64>, String> {
        let mut s = self
            .conn
            .prepare_cached(
                "SELECT id,kind,body FROM messages WHERE thread_id=?1 AND kind IN ('card','activity') ORDER BY id DESC LIMIT ?2",
            )
            .map_err(err)?;
        let rows = s
            .query_map(params![thread_id, LOOK_BACK], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(err)?;
        for row in rows {
            let (id, kind, body) = row.map_err(err)?;
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            if kind == "activity" {
                let made = v["text"].as_str().is_some_and(|t| t.starts_with(CHANGED));
                if v["tool"] == "settings_change" && made {
                    return Ok(None);
                }
                continue;
            }
            if v["ask"] == true && v.get(CARD_TAG) == Some(asked) {
                return Ok(match self.person_pick(thread_id, id)? {
                    Some(p) if p != APPROVAL_OPTIONS[0] => None,
                    _ => Some(id),
                });
            }
        }
        Ok(None)
    }

    /// The person's own pick on card `ask` (an answer stored by anyone else, a Pilot on its own included, is not one).
    fn person_pick(&self, thread_id: i64, ask: i64) -> Result<Option<String>, String> {
        let mut s = self
            .conn
            .prepare_cached(
                "SELECT body FROM messages WHERE thread_id=?1 AND id>?2 AND kind='card_answer' AND author=?3 ORDER BY id",
            )
            .map_err(err)?;
        let rows = s
            .query_map(params![thread_id, ask, PERSON_ANSWER], |r| {
                r.get::<_, String>(0)
            })
            .map_err(err)?;
        for body in rows {
            let v: Value = crate::json_from_str(&body.map_err(err)?).unwrap_or_default();
            if v["ask"].as_i64() == Some(ask) {
                return Ok(v["pick"].as_str().map(String::from));
            }
        }
        Ok(None)
    }

    fn settings_apply(
        &self,
        scope: &Scope,
        ws: Option<&str>,
        entries: &Map<String, Value>,
    ) -> Result<Value, String> {
        self.settings_apply_card(scope, ws, entries, None)
    }

    fn settings_apply_card(
        &self,
        scope: &Scope,
        ws: Option<&str>,
        entries: &Map<String, Value>,
        ask: Option<i64>,
    ) -> Result<Value, String> {
        let after = self
            .app_settings_set(ws, &Value::Object(entries.clone()))
            .map_err(api)?;
        let said: Vec<String> = entries
            .iter()
            .map(|(k, v)| format!("{} to {}", key_name(k).to_lowercase(), value_words(k, v)))
            .collect();
        let text = format!("{CHANGED}{}", said.join(", "));
        if let Some(ask_id) = ask {
            let row = json!({
                "type": "activity",
                "tool": "settings_change",
                "text": text,
                "ask": ask_id,
            });
            self.add_message_by(
                scope.thread_id,
                "assistant",
                "activity",
                &row.to_string(),
                Some(&scope.pilot),
            )
            .map_err(err)?;
        } else {
            self.activity(scope, "settings_change", &text)
                .map_err(err)?;
        }
        Ok(
            json!({"changed": entries.keys().collect::<Vec<_>>(), "workspace": ws, "values": after.values}),
        )
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn api(e: crate::chatapi::ApiError) -> String {
    e.message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(thread_id: i64) -> Scope {
        Scope {
            thread_id,
            pilot: "mate:ada".into(),
            read_only: false,
            on_its_own: false,
        }
    }

    fn rows(s: &Store, t: i64) -> Vec<String> {
        s.thread_activity(t)
            .unwrap()
            .into_iter()
            .map(|r| r.1)
            .collect()
    }

    #[test]
    fn a_plain_setting_changes_at_once_and_the_settings_pages_hear_it() {
        let mut s = Store::memory_db().unwrap();
        let heard = std::sync::Arc::new(crate::sync::Mutex::new(Vec::new()));
        let h = heard.clone();
        s.set_change_hook(move |c| h.lock().unwrap().push(c.event()));
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        let r = s
            .tool_settings_change(
                &scope(t),
                false,
                &json!({"theme": "dark", "text_size": "large"}),
            )
            .unwrap();
        assert!(r["ask_id"].is_null(), "{r}");
        let now = s.app_settings(None).unwrap().values;
        assert_eq!(
            (now["theme"].as_str(), now["text_size"].as_str()),
            (Some("dark"), Some("large"))
        );
        assert!(heard.lock().unwrap().contains(&"settings://changed"));
        assert_eq!(rows(&s, t), ["changed theme to Dark, text size to Large"]);
    }

    #[test]
    fn a_wrong_value_or_key_changes_nothing() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        for bad in [
            json!({"theme": "neon"}),
            json!({"theme": "dark", "volume": 3}),
            json!({}),
            json!("dark"),
        ] {
            let e = s.tool_settings_change(&scope(t), false, &bad).unwrap_err();
            assert!(!e.is_empty(), "{bad}");
        }
        assert_eq!(s.app_settings(None).unwrap().values["theme"], "system");
        assert!(rows(&s, t).is_empty(), "a refused change leaves no row");
    }

    #[test]
    fn a_read_only_pilot_reads_the_settings_but_cannot_change_them() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Look", "claude", None).unwrap();
        let ro = Scope {
            read_only: true,
            ..scope(t)
        };
        let read = s.tool_settings_read(&ro).unwrap();
        assert_eq!(read["main"]["theme"], "system");
        let keys: Vec<&str> = read["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys.len(), KEYS.len());
        let asks: Vec<&str> = read["keys"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|k| k["asks_first"] == true)
            .map(|k| k["key"].as_str().unwrap())
            .collect();
        assert_eq!(
            asks,
            [
                "sandbox",
                "permission",
                "daily_spend_limit",
                "tools_enabled",
                // Contract change (full auto): a workspace's `rules` are no setting now.
                "source_control_hosts",
                "commit_writing",
                "writing_instructions",
                "source_control_extra_hosts",
                "local_runs",
                "devices_enabled",
                // Contract change (the host): where new links and shares are made, on every computer of the person. where new links and shares are made on every computer of the person.
                "device_host",
            ]
        );
        assert!(s
            .tool_settings_change(&ro, false, &json!({"theme": "dark"}))
            .is_err());
        assert_eq!(s.app_settings(None).unwrap().values["theme"], "system");
    }

    #[test]
    fn permission_waits_for_the_persons_yes_even_on_its_own() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Ship it", "claude", None).unwrap();
        let sc = Scope {
            on_its_own: true,
            ..scope(t)
        };
        let asked = s
            .tool_settings_change(
                &sc,
                false,
                &json!({"permission": "ask_first", "daily_spend_limit": 20}),
            )
            .unwrap();
        let ask = asked["ask_id"].as_i64().expect("a guarded change asks");
        assert_eq!(
            asked["asks_first"],
            json!(["permission", "daily_spend_limit"])
        );
        assert_eq!(
            s.app_settings(None).unwrap().values["permission"],
            "full_autonomy",
            "nothing yet"
        );
        // The card says what changes, in the Settings pages' words.
        let card = s.thread_lines_since(t, ask - 1, 1).unwrap().remove(0);
        let c: Value = crate::json_from_str(&card.body).unwrap();
        assert_eq!(c["title"], "Change 2 settings?");
        assert_eq!(
            c["body"],
            "Permission: Full autonomy to Ask first\nDaily spend limit: none to $20\nEvery workspace that does not set its own."
        );
        assert_eq!(c["options"], json!(APPROVAL_OPTIONS));
        // Unanswered: nothing. The Pilot answering its own card is not the person's yes.
        assert_eq!(s.tool_settings_approved(&sc, ask).unwrap(), None);
        s.card_answer(t, ask, "Approve", "mate:ada").unwrap();
        assert_eq!(s.tool_settings_approved(&sc, ask).unwrap(), None);
        assert_eq!(
            s.app_settings(None).unwrap().values["permission"],
            "full_autonomy"
        );
        // The person's Approve applies exactly what the card carried.
        s.card_answer(t, ask, "Approve", PERSON_ANSWER).unwrap();
        let done = s.tool_settings_approved(&sc, ask).unwrap().unwrap();
        assert_eq!(done["values"]["permission"], "ask_first");
        assert_eq!(done["values"]["daily_spend_limit"], 20);
        assert_eq!(
            rows(&s, t).last().unwrap(),
            "changed permission to Ask first, daily spend limit to $20"
        );
    }

    #[test]
    fn deny_changes_nothing_and_a_plain_card_is_not_a_settings_card() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Ship it", "claude", None).unwrap();
        let sc = scope(t);
        let ask = s
            .tool_settings_change(&sc, false, &json!({"sandbox": "cloud"}))
            .unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        s.card_answer(t, ask, "Deny", PERSON_ANSWER).unwrap();
        let e = s.tool_settings_approved(&sc, ask).unwrap_err();
        assert!(e.contains("Deny"), "{e}");
        assert_eq!(s.app_settings(None).unwrap().values["sandbox"], "local");
        // An approval_ask card the person approved does not stand in for a settings card.
        let other = s.tool_approval_ask(&sc, "Deploy now?", &[]).unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        s.card_answer(t, other, "Approve", PERSON_ANSWER).unwrap();
        assert!(s.tool_settings_approved(&sc, other).is_err());
        assert_eq!(s.app_settings(None).unwrap().values["sandbox"], "local");
    }

    #[test]
    fn a_repeat_call_waits_on_the_same_card_and_a_late_yes_still_counts() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Ship it", "claude", None).unwrap();
        let sc = scope(t);
        let cards = |s: &Store| {
            s.thread_lines_since(t, 0, 500)
                .unwrap()
                .into_iter()
                .filter(|l| l.kind == "card")
                .count()
        };
        let ask = |s: &Store, patch: Value| {
            s.tool_settings_change(&sc, false, &patch).unwrap()["ask_id"]
                .as_i64()
                .unwrap()
        };
        let first = ask(&s, json!({"permission": "ask_first"}));
        // The first call stopped waiting; the agent asks again: the same card, not a second one.
        assert_eq!(ask(&s, json!({"permission": "ask_first"})), first);
        assert_eq!(cards(&s), 1);
        // Another change is another card.
        let other = ask(&s, json!({"permission": "read_only"}));
        assert_ne!(other, first);
        // The person approves the first card late; the repeat call finds it and the yes applies it.
        s.card_answer(t, first, "Approve", PERSON_ANSWER).unwrap();
        assert_eq!(ask(&s, json!({"permission": "ask_first"})), first);
        s.tool_settings_approved(&sc, first).unwrap().unwrap();
        assert_eq!(
            s.app_settings(None).unwrap().values["permission"],
            "ask_first"
        );
        // Once made, asking for it again is a new question.
        let again = ask(&s, json!({"permission": "ask_first"}));
        assert!(again > first);
        // A card the person turned down is not asked through again.
        s.card_answer(t, again, "Deny", PERSON_ANSWER).unwrap();
        assert!(ask(&s, json!({"permission": "ask_first"})) > again);
    }

    #[test]
    fn this_workspace_changes_only_the_threads_workspace() {
        let s = Store::memory_db().unwrap();
        let w = s.create_workspace("Studio", "me").unwrap().id;
        let t = s.create_thread("Tidy up", "claude", None).unwrap();
        s.conn
            .execute("UPDATE threads SET workspace=?1 WHERE id=?2", params![w, t])
            .unwrap();
        s.tool_settings_change(&scope(t), true, &json!({"theme": "light"}))
            .unwrap();
        assert_eq!(s.app_settings(None).unwrap().values["theme"], "system");
        let here = s.app_settings(Some(&w)).unwrap();
        assert_eq!(
            (here.values["theme"].as_str(), here.source["theme"].as_str()),
            (Some("light"), Some("workspace"))
        );
        let read = s.tool_settings_read(&scope(t)).unwrap();
        assert_eq!(read["workspace"], w.as_str());
        assert_eq!(read["this_workspace"]["values"]["theme"], "light");
        // A thread whose workspace this store no longer knows has only Main to change.
        let loose = s.create_thread("Loose", "claude", None).unwrap();
        s.conn
            .execute(
                "UPDATE threads SET workspace='gone' WHERE id=?1",
                params![loose],
            )
            .unwrap();
        let e = s
            .tool_settings_change(&scope(loose), true, &json!({"theme": "light"}))
            .unwrap_err();
        assert!(e.contains("not in a workspace"), "{e}");
    }

    #[test]
    fn approved_settings_card_applies_immediately_and_idempotently_and_read_includes_extra_docs() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Settings", "claude", None).unwrap();
        let sc = scope(t);
        let read = s.tool_settings_read(&sc).unwrap();
        assert!(read["notify"].is_object(), "{read}");
        assert!(read["privacy"].is_object(), "{read}");
        assert!(read["runtime"].is_object(), "{read}");
        assert!(read["spend_cap"].is_object(), "{read}");

        let ask = s
            .tool_settings_change(&sc, false, &json!({"permission": "ask_first"}))
            .unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        // Unanswered card applies nothing.
        assert_eq!(s.apply_approved_settings_card(t, ask).unwrap(), None);
        assert_eq!(
            s.app_settings_explicit_permission(),
            None,
            "untouched permission stays None"
        );
        // Person approves -> UI helper applies immediately, even without MCP polling.
        s.card_answer(t, ask, "Approve", PERSON_ANSWER).unwrap();
        let applied = s.apply_approved_settings_card(t, ask).unwrap().unwrap();
        assert_eq!(applied["values"]["permission"], "ask_first");
        assert_eq!(
            s.app_settings_explicit_permission(),
            Some(crate::approval::Mode::Ask)
        );
        let count_after_ui = rows(&s, t).len();
        // Subsequent MCP poll sees it was already applied and does not duplicate activity rows.
        let poll = s.tool_settings_approved(&sc, ask).unwrap().unwrap();
        assert_eq!(poll["values"]["permission"], "ask_first");
        assert_eq!(rows(&s, t).len(), count_after_ui);
    }
}
