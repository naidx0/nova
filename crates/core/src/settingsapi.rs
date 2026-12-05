//! Settings, search and notifications for the Pilots redesign as JSON commands, in the shape of [`crate::chatapi`]:
//! `seqd settings` and a shell call [`call`]; the names and shapes are docs/CORE-API.md "Settings, search and
//! notifications for the Pilots redesign", and a test keeps [`COMMANDS`] and that section's tables the same set.
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

pub const COMMANDS: &[&str] = &[
    "app_settings_get",
    "app_settings_set",
    "workspace_settings_reset",
    "search",
    "notifications_list",
    "notifications_mark_read",
    "notify_settings_get",
    "notify_settings_set",
    "privacy_get",
    "privacy_set",
    "setup_state_get",
    "setup_state_set",
    "export_all",
    "settings_reset",
];

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, ApiError> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| ApiError::invalid(format!("{key}: {e}")))
}

fn out(v: impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(|e| ApiError::invalid(e.to_string()))
}

/// Run one command on `store`.
pub fn call(store: &Store, cmd: &str, args: &Value) -> Result<Value, ApiError> {
    let (cmd, args) = (&*crate::legacy::cmd(cmd), &*crate::legacy::args(args));
    let ws = || arg::<Option<String>>(args, "workspace");
    match cmd {
        "app_settings_get" => out(store.app_settings(ws()?.as_deref())?),
        "app_settings_set" => {
            out(store
                .app_settings_set(ws()?.as_deref(), args.get("patch").unwrap_or(&Value::Null))?)
        }
        "workspace_settings_reset" => {
            out(store.workspace_settings_reset(&arg::<String>(args, "workspace")?)?)
        }
        "search" => {
            let q = serde_json::from_value(args.clone())
                .map_err(|e| ApiError::invalid(e.to_string()))?;
            out(store.search(&q)?)
        }
        "notifications_list" => {
            out(store.notifications_list(arg::<Option<String>>(args, "cursor")?.as_deref())?)
        }
        "notifications_mark_read" => {
            let ids: Option<Vec<i64>> = arg(args, "ids")?;
            let all = arg::<Option<bool>>(args, "all")?.unwrap_or(false);
            out(json!({ "unread": store.notifications_mark_read(ids.as_deref(), all)? }))
        }
        "notify_settings_get" => out(store.notify_settings()?),
        "notify_settings_set" => out(store.notify_settings_set(args)?),
        "privacy_get" => out(store.privacy()?),
        "privacy_set" => out(store.privacy_set(args)?),
        "setup_state_get" => out(store.setup_state()?),
        "setup_state_set" => out(store.setup_state_set(args)?),
        "export_all" => out(store.export_all(std::path::Path::new(&arg::<String>(args, "path")?))?),
        "settings_reset" => out(store.settings_reset()?),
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
            .find("\n## Settings, search and notifications for the Pilots redesign")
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
    fn search_round_trips_as_json() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Free tier stays small, 3 seats max")
            .unwrap();
        let f = call(
            &s,
            "search",
            &json!({ "query": "3 seats", "kinds": ["message"] }),
        )
        .unwrap();
        assert_eq!(f["total"], 1);
        assert_eq!(f["items"][0]["where"], "nova-pricing");
        assert_eq!(f["items"][0]["matches"], json!([[23, 24], [25, 30]]));
        assert_eq!(f["cursor"], json!(null));
        assert_eq!(
            call(&s, "search", &json!({ "query": "x", "limit": "ten" }))
                .unwrap_err()
                .code,
            "invalid"
        );
    }

    #[test]
    fn notifications_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        s.put_held(
            "a1",
            "r1",
            None,
            "scout",
            "merge",
            "Merge pricing-editor to main",
            &Value::Null,
            0,
        )
        .unwrap();
        let page = call(&s, "notifications_list", &json!({})).unwrap();
        assert_eq!(
            (page["unread"].as_u64(), page["cursor"].is_null()),
            (Some(1), true)
        );
        let n = &page["items"][0];
        assert_eq!(
            (
                n["kind"].as_str(),
                n["pilot"].as_str(),
                n["route"].as_str(),
                n["target"]["thread_id"].is_null()
            ),
            (Some("waiting"), Some("scout"), Some("all_devices"), true)
        );
        assert_eq!(
            call(&s, "notifications_mark_read", &json!({ "ids": [n["id"]] })).unwrap(),
            json!({ "unread": 0 })
        );
        assert_eq!(
            call(&s, "notifications_mark_read", &json!({}))
                .unwrap_err()
                .code,
            "invalid"
        );
        let set = call(
            &s,
            "notify_settings_set",
            &json!({ "quiet": { "on": true, "from": "23:00" } }),
        )
        .unwrap();
        assert_eq!(
            set["quiet"],
            json!({ "on": true, "from": "23:00", "to": "07:00", "urgent": true })
        );
        assert_eq!(call(&s, "notify_settings_get", &json!({})).unwrap(), set);
        assert_eq!(
            call(
                &s,
                "notify_settings_set",
                &json!({ "routes": { "waiting": "pager" } })
            )
            .unwrap_err()
            .code,
            "invalid"
        );
    }

    #[test]
    fn privacy_setup_and_reset_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let p = call(&s, "privacy_set", &json!({ "usage_stats": true })).unwrap();
        assert_eq!(p["usage_stats"], true);
        assert_eq!(call(&s, "privacy_get", &json!({})).unwrap(), p);
        let st = call(
            &s,
            "setup_state_set",
            &json!({ "steps": { "workspace": "current" } }),
        )
        .unwrap();
        assert_eq!(
            st["steps"][0],
            json!({ "id": "workspace", "state": "current" })
        );
        assert_eq!(call(&s, "setup_state_get", &json!({})).unwrap(), st);
        call(
            &s,
            "app_settings_set",
            &json!({ "patch": { "theme": "dark" } }),
        )
        .unwrap();
        let main = call(&s, "settings_reset", &json!({})).unwrap();
        assert_eq!(main["values"]["theme"], "system");
        assert_eq!(
            call(&s, "privacy_get", &json!({})).unwrap()["usage_stats"],
            false
        );
        assert_eq!(
            call(&s, "export_all", &json!({})).unwrap_err().code,
            "invalid"
        );
    }

    #[test]
    fn settings_round_trip_as_json() {
        let s = Store::memory_db().unwrap();
        let w = s.create_workspace("Naid Labs", "me").unwrap().id;
        let main = call(
            &s,
            "app_settings_set",
            &json!({ "patch": { "theme": "dark" } }),
        )
        .unwrap();
        assert_eq!(
            (&main["workspace"], &main["values"]["theme"]),
            (&json!(null), &json!("dark"))
        );
        let a = call(
            &s,
            "app_settings_set",
            // Contract change (full auto): a workspace takes no `permission`, so the override here is its computer.
            &json!({ "workspace": w, "patch": { "sandbox": "mac-mini" } }),
        )
        .unwrap();
        assert_eq!(a["source"]["sandbox"], "workspace");
        assert_eq!(a["source"]["theme"], "main");
        assert_eq!(
            call(&s, "app_settings_get", &json!({ "workspace": w })).unwrap(),
            a
        );
        let r = call(&s, "workspace_settings_reset", &json!({ "workspace": w })).unwrap();
        assert_eq!(r["source"]["sandbox"], "main");
        assert_eq!(
            call(&s, "workspace_settings_reset", &json!({}))
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            call(&s, "app_settings_set", &json!({})).unwrap_err().code,
            "invalid"
        );
    }
}
