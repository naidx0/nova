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
            let valid = match key.as_str() {
                "theme" => matches!(value.as_str(), Some("light" | "dark" | "system")),
                // The permission mode kept for each provider: provider id to that CLI's own mode id.
                "modes" => value.as_object().is_some_and(|map| {
                    map.values()
                        .all(|mode| mode.as_str().is_some_and(|s| s.len() <= 80))
                }),
                "lowPower" | "split" | "wrap" | "words" | "compact" => value.is_boolean(),
                "stars" => value
                    .as_array()
                    .is_some_and(|rows| rows.iter().all(Value::is_string)),
                "keybinds" => value
                    .as_object()
                    .is_some_and(|map| map.values().all(Value::is_string)),
                _ => false,
            };
            if !valid {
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

/// Threads looked at for idle compaction: the newest top-level ones.
const COMPACT_SCAN: usize = 50;

/// The Memory and Docs station, with the health of code-anchored notes and of idle compaction.
pub fn memory(api: &Api) -> R<Value> {
    let mut view = json!(api.v2_memory_snapshot()?);
    let notes = api.reads(|s| s.mem_notes("me", &Default::default()))?;
    view["anchors"] = json!(notes
        .iter()
        .filter_map(|n| {
            let anchor = n.entry.origin.anchor.as_ref()?;
            Some(json!({"id":n.entry.id,"text":n.entry.text,"path":anchor.path,"stale":n.stale}))
        })
        .collect::<Vec<_>>());
    let mut threads = api.reads(|s| s.threads().map_err(e))?;
    threads.retain(|t| !t.archived && t.parent_id.is_none());
    threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    let mut compact = Vec::new();
    for t in threads.into_iter().take(COMPACT_SCAN) {
        let s = api.idle_compact_status(t.id)?;
        if s.ready || s.context_percent >= s.threshold_percent {
            compact.push(
                json!({"thread_id":t.id.to_string(),"title":t.title,"ready":s.ready,
                "context_percent":s.context_percent,"threshold_percent":s.threshold_percent}),
            );
        }
    }
    view["compact"] = json!(compact);
    Ok(view)
}

/// Rechecks the code anchors of one project folder, or of every project when none is named.
pub fn recheck(api: &Api, project: Option<String>) -> R<Value> {
    let folders = match project {
        Some(folder) => vec![folder],
        None => api.projects_list()?.into_iter().map(|p| p.path).collect(),
    };
    let (mut checked, mut stale) = (0, 0);
    let mut projects = Vec::new();
    for folder in folders {
        let counts = api.memory_recheck(&folder)?;
        checked += counts.checked;
        stale += counts.stale;
        projects.push(json!({"project":folder,"checked":counts.checked,"stale":counts.stale}));
    }
    Ok(json!({"checked":checked,"stale":stale,"projects":projects}))
}

/// The durable jobs this computer sent to or took from its linked computers, each with the other computer's name.
/// Without the device mesh nothing can be read, and the view says so rather than showing an empty list as the truth.
pub fn remote_jobs(api: &Api) -> R<Value> {
    let Ok(rows) = api.jobs_list() else {
        return Ok(json!({"available":false,"jobs":[]}));
    };
    let devices = api.devices_list()?.devices;
    let jobs = rows
        .into_iter()
        .map(|row| {
            let name = devices
                .iter()
                .find(|d| d.key == row.peer)
                .map(|d| d.name.clone());
            let mut item = json!(row);
            item["peer_name"] = json!(name);
            item
        })
        .collect::<Vec<_>>();
    Ok(json!({"available":true,"jobs":jobs}))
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
    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn api(dir: &std::path::Path) -> Api {
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                sequence_core::store::Store::open(dir.join("sequence.db")).unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: Default::default(),
            runs: Default::default(),
            events: std::sync::Arc::new(seq_shell::NoEvents),
            live: Default::default(),
        }
    }

    #[test]
    fn memory_health_shows_stale_anchors_and_a_recheck_counts_them() {
        use sequence_core::memlayers::{CodeAnchor, Layer, MemOpts, Origin, Place, Who};
        let dir =
            Folder(std::env::temp_dir().join(format!("nova-views-{}", getrandom::u64().unwrap())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let api = api(&dir.0);
        let repo = dir.0.to_str().unwrap().to_owned();
        let file = dir.0.join("api.rs");
        std::fs::write(&file, "original").unwrap();
        let thread = {
            let s = api.store.lock().unwrap();
            let place = Place {
                project: Some(repo.clone()),
                ..Default::default()
            };
            let anchored = MemOpts {
                origin: Origin {
                    anchor: Some(CodeAnchor::capture(&repo, "api.rs", None).unwrap()),
                    ..Default::default()
                },
                ..Default::default()
            };
            let me = Who::Person("me".into());
            s.mem_remember(
                &me,
                &place,
                Layer::Project,
                "The API answers in JSON",
                &anchored,
            )
            .unwrap();
            s.mem_remember(
                &me,
                &place,
                Layer::Project,
                "Unanchored",
                &MemOpts::default(),
            )
            .unwrap();
            s.add_project("p", "Repo", &repo).unwrap();
            s.create_thread("Quiet", "claude", None).unwrap()
        };
        let view = memory(&api).unwrap();
        assert_eq!(
            view["anchors"].as_array().unwrap().len(),
            1,
            "only the anchored note"
        );
        assert_eq!(view["anchors"][0]["path"], "api.rs");
        assert_eq!(view["anchors"][0]["stale"], false);
        assert_eq!(view["compact"], json!([]), "a quiet thread is not listed");
        assert_eq!(recheck(&api, None).unwrap()["stale"], 0);

        std::fs::write(&file, "changed").unwrap();
        assert_eq!(memory(&api).unwrap()["anchors"][0]["stale"], true);
        let all = recheck(&api, None).unwrap();
        assert_eq!(
            (all["checked"].clone(), all["stale"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(all["projects"][0]["project"], json!(repo));
        assert_eq!(recheck(&api, Some(repo.clone())).unwrap()["stale"], 1);
        let status = json!(api.idle_compact_status(thread).unwrap());
        assert_eq!(status["ready"], false);
        assert!(status["threshold_percent"].as_u64().unwrap() > 0);
    }

    #[test]
    fn remote_jobs_say_unavailable_without_the_device_mesh() {
        let dir =
            Folder(std::env::temp_dir().join(format!("nova-jobs-{}", getrandom::u64().unwrap())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let api = api(&dir.0);
        assert_eq!(
            remote_jobs(&api).unwrap(),
            json!({"available":false,"jobs":[]}),
            "never an empty list passed off as the truth"
        );
        assert!(api.job_review("x").is_err(), "a review fails closed");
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
