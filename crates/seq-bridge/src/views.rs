use crate::files;
use seq_shell::{accounts::AccountLimits, e, Api, R};
use serde_json::{json, Value};

pub fn settings(api: &Api, patch: Option<&Value>) -> R<Value> {
    const KEY: &str = "desktop.preferences";
    let db = api.store.lock().map_err(e)?;
    let mut prefs: serde_json::Map<String, Value> = db
        .kv(KEY)
        .map_err(e)?
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(e)?
        .unwrap_or_default();
    if let Some(patch) = patch {
        for (key, value) in patch.as_object().ok_or("Expected settings object")? {
            if !valid_setting(key, value) {
                return Err(format!("Invalid setting {key}"));
            }
            prefs.insert(key.clone(), value.clone());
        }
        db.set_kv(KEY, &serde_json::to_string(&prefs).map_err(e)?)
            .map_err(e)?;
        drop(db);
        api.events
            .emit("settings://changed", json!({"desktop":true}));
    }
    Ok(Value::Object(prefs))
}

/// Whether `value` is a valid desktop preference `key`; an unknown key never is.
fn valid_setting(key: &str, value: &Value) -> bool {
    match key {
        "theme" => matches!(value.as_str(), Some("light" | "dark" | "system")),
        // The permission mode kept for each provider: provider id to that CLI's own mode id.
        "modes" => value.as_object().is_some_and(|map| {
            map.values()
                .all(|mode| mode.as_str().is_some_and(|s| s.len() <= 80))
        }),
        "lowPower" | "split" | "wrap" | "words" | "compact" => value.is_boolean(),
        "stars" | "hidden" => value
            .as_array()
            .is_some_and(|rows| rows.iter().all(Value::is_string)),
        "keybinds" => value
            .as_object()
            .is_some_and(|map| map.values().all(Value::is_string)),
        _ => false,
    }
}

pub fn meters(limits: &[AccountLimits]) -> Vec<Value> {
    limits.iter().map(|a|{
        let peak=|kind| a.windows.iter().filter(|w|w.kind==kind && (w.id=="five_hour" || w.id=="weekly" || w.id=="weekly:all_models"))
            .max_by(|a,b|a.used_pct.total_cmp(&b.used_pct));
        json!({"account_id":a.account_id,"account_label":a.account_label,"provider":a.provider,"plan":a.plan,
            "state":a.state,"session":peak(seq_usage::LimitKind::Session),"weekly":peak(seq_usage::LimitKind::Weekly)})
    }).collect()
}

pub fn machines(api: &Api) -> R<Value> {
    let mut snapshot = json!(api.v2_fleet_snapshot()?);
    let registry = Api::list_models();
    if let Some(rows) = snapshot["machines"].as_array_mut() {
        for row in rows {
            row["form_label"] = json!(match row["form"].as_str().map(str::trim) {
                Some("laptop") => "Laptop",
                Some("desktop") => "Desktop",
                Some("server") => "Server",
                Some("phone") => "Phone",
                Some("tablet") => "Tablet",
                _ => "Computer",
            });
            let capabilities = &row["capabilities"];
            let ids = ["installed_providers", "acp_agents"]
                .iter()
                .filter_map(|k| capabilities[k].as_array())
                .flatten()
                .filter_map(Value::as_str)
                .collect::<std::collections::BTreeSet<_>>();
            row["providers"] = json!(ids
                .into_iter()
                .map(|id| {
                    let name = registry
                        .providers
                        .iter()
                        .find(|p| p.id == id)
                        .map_or(id, |p| p.name.as_str());
                    json!({"id":id,"name":name})
                })
                .collect::<Vec<_>>());
        }
    }
    Ok(snapshot)
}

pub fn search(api: &Api, p: &Value) -> R<Value> {
    let query = p["query"]
        .as_str()
        .ok_or("Missing query")?
        .trim()
        .to_lowercase();
    let matches = |s: &str| s.to_lowercase().contains(&query);
    let workbench = api.v2_workbench_snapshot()?;
    let threads = workbench
        .threads
        .iter()
        .filter(|t| matches(&t.title) || matches(&t.workspace))
        .take(50)
        .collect::<Vec<_>>();
    let pilots = api
        .teammates_list(None)?
        .into_iter()
        .filter(|a| matches(&a.name) || matches(&a.role))
        .take(50)
        .collect::<Vec<_>>();
    let commands = p["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| matches(s))
        .take(50)
        .collect::<Vec<_>>();
    let files = files::folder(api, p)
        .and_then(|root| files::names(&root))
        .unwrap_or_default();
    let names = files
        .iter()
        .filter(|s| matches(s))
        .take(50)
        .collect::<Vec<_>>();
    let hits = if query.is_empty() {
        None
    } else {
        let q = sequence_core::search::Query {
            query,
            limit: Some(50),
            ..Default::default()
        };
        Some(
            api.store
                .lock()
                .map_err(e)?
                .search(&q)
                .map_err(|err| err.message)?,
        )
    };
    Ok(
        json!({"threads":threads,"pilots":pilots,"commands":commands,"files":names,"hits":hits,"meters":meters(&api.account_limits()?),"defaults":api.v2_model_defaults()?}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_usage::{LimitKind, Window};
    #[test]
    fn hidden_providers_are_a_list_of_provider_ids() {
        assert!(valid_setting("hidden", &json!(["pi", "codex"])));
        assert!(valid_setting("hidden", &json!([])));
        assert!(!valid_setting("hidden", &json!("pi")));
        assert!(!valid_setting("hidden", &json!([1])));
        assert!(!valid_setting("unknown", &json!(true)));
    }
    #[test]
    fn missing_is_not_zero_and_scoped_limits_do_not_replace_the_plan() {
        let w = |id: &str, pct| Window {
            id: id.into(),
            kind: LimitKind::Weekly,
            label: id.into(),
            used_pct: pct,
            resets_at: None,
            window_mins: None,
            observed_at: 42,
        };
        let row = AccountLimits {
            account_id: "a".into(),
            account_label: "work".into(),
            provider: "claude".into(),
            plan: None,
            reason: None,
            state: seq_shell::accounts::LimitState::Fresh,
            windows: vec![w("weekly:all_models", 0.0), w("weekly:opus_only", 99.0)],
        };
        let m = meters(&[row]);
        assert!(m[0]["session"].is_null());
        assert_eq!(m[0]["weekly"]["used_pct"], 0.0);
    }
}
