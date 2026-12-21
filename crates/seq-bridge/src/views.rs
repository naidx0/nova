use crate::files;
use seq_shell::peers::sync::name_peers;
use seq_shell::{accounts::AccountLimits, e, Api, R};
use sequence_core::accounts::ProviderAccounts;
use serde_json::{json, Value};

const KEY: &str = "desktop.preferences";

/// Older releases recorded automatic imports by provider, never by account. A second account or an
/// isolated home is an explicit choice even if that provider was once imported automatically.
fn configured_providers(api: &Api, accounts: &[ProviderAccounts]) -> R<Vec<String>> {
    let adopted = api
        .store
        .lock()
        .map_err(e)?
        .kv("accounts.adopted")
        .map_err(e)?
        .unwrap_or_default();
    let mut configured = Vec::new();
    for group in accounts {
        if group.accounts.len() == 1 && adopted.lines().any(|id| id == group.provider) {
            let live = api.live.get().ok_or("Accounts unavailable")?;
            let db =
                seq_accounts::Accounts::open(live.data.clone(), live.home.clone()).map_err(e)?;
            let row = db.get(&group.accounts[0].id).map_err(e)?;
            if row.imported && row.model.as_deref() == Some("default") {
                continue;
            }
        }
        configured.push(group.provider.clone());
    }
    Ok(configured)
}

// The caller can narrow this computer's choices, never add to them. Bare hidden IDs only hide picker rows.
pub fn refresh_providers(api: &Api, requested: Option<Vec<String>>) -> R<Vec<String>> {
    let mut allowed = configured_providers(api, &api.accounts_list()?)?;
    let prefs = settings(api, None)?;
    let ids = |key: &str| -> R<Vec<String>> {
        Ok(prefs
            .get(key)
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(e)?
            .unwrap_or_default())
    };
    allowed.extend(ids("added")?);
    let hidden = ids("hidden")?;
    allowed.retain(|id| {
        requested.as_ref().is_none_or(|list| list.contains(id))
            && !hidden.contains(&format!("removed:{id}"))
    });
    Ok(allowed)
}

pub fn refresh_offers(live: &seq_shell::live::Live) {
    let Some(peers) = live.peers.get() else {
        return;
    };
    seq_shell::peers::commands::offer_allowed_agents(live, peers, || {
        live.api()
            .and_then(|api| refresh_providers(&api, None).ok())
            .unwrap_or_default()
    });
}

pub fn models(api: &Api) -> R<Value> {
    let accounts = api.accounts_list()?;
    let configured = configured_providers(api, &accounts)?;
    Ok(
        json!({"providers": Api::list_models().providers, "defaults": api.v2_model_defaults()?,
        "accounts": accounts, "configured": configured}),
    )
}

pub fn settings(api: &Api, patch: Option<&Value>) -> R<Value> {
    let db = api.store.lock().map_err(e)?;
    let mut prefs: serde_json::Map<String, Value> = db
        .kv(KEY)
        .map_err(e)?
        .map(|raw| serde_json::from_str(&raw))
        .transpose()
        .map_err(e)?
        .unwrap_or_default();
    if let Some(patch) = patch {
        let patch = patch.as_object().ok_or("Expected settings object")?;
        if let Some(styles) = patch.get("projectStyles").filter(|_| patch.len() == 1) {
            db.save_project_styles(styles).map_err(e)?;
            drop(db);
            api.events
                .emit("settings://changed", json!({"desktop":true}));
            return settings(api, None);
        }
        // Every key is checked before anything is written: a wrong one changes nothing.
        for (key, value) in patch {
            if !valid_setting(key, value) && !valid_continuity(key, value) {
                return Err(format!("Invalid setting {key}"));
            }
        }
        for (key, value) in patch {
            match key.as_str() {
                "auto_resume_on_reset" => db.set_auto_resume(value == true).map_err(e)?,
                "auto_failover" => db.set_failover_default(value == true).map_err(e)?,
                "failover_order" => {
                    let order: Vec<String> = serde_json::from_value(value.clone()).map_err(e)?;
                    db.set_failover_backups(&order).map_err(e)?
                }
                _ => {
                    prefs.insert(key.clone(), value.clone());
                }
            }
        }
        db.save_desktop_preferences(&Value::Object(prefs))
            .map_err(e)?;
        drop(db);
        if patch.contains_key("added") || patch.contains_key("hidden") {
            if let Some(live) = api.live.get() {
                refresh_offers(live);
            }
        }
        if patch.contains_key("profile") {
            if let Some(peers) = api.live.get().and_then(|l| l.peers.get()) {
                name_peers(&api.store, peers)?;
            }
        }
        api.events
            .emit("settings://changed", json!({"desktop":true}));
        return settings(api, None);
    }
    prefs.insert("projectStyles".into(), db.project_styles().map_err(e)?);
    // Leave malformed data on disk for repair, but never pass it to the profile editor.
    if let Some(profile) = prefs.get_mut("profile") {
        if let Some(fields) = profile.as_object_mut() {
            fields.retain(|field, value| {
                value
                    .as_str()
                    .is_some_and(|s| field != "name" || sequence_core::Store::valid_desktop_name(s))
            });
        } else {
            prefs.remove("profile");
        }
    }
    // Continuity (Settings > Usage) lives in the engine's own settings, which turns read: never in the desktop's.
    prefs.insert(
        "auto_resume_on_reset".into(),
        json!(db.auto_resume().map_err(e)?),
    );
    prefs.insert(
        "auto_failover".into(),
        json!(db.failover_default().map_err(e)?),
    );
    prefs.insert(
        "failover_order".into(),
        json!(db.failover_backups().map_err(e)?),
    );
    Ok(Value::Object(prefs))
}

/// Settings > Usage > Continuity: resume a turn a limit stopped when usage resets, fail over to another signed-in
/// provider (off until turned on; never another account of the same one) and the order to try them in.
fn valid_continuity(key: &str, value: &Value) -> bool {
    match key {
        "auto_resume_on_reset" | "auto_failover" => value.is_boolean(),
        "failover_order" => value.as_array().is_some_and(|rows| {
            rows.len() <= 32
                && rows
                    .iter()
                    .all(|k| k.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 80))
        }),
        _ => false,
    }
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
        "stars" | "hidden" | "added" => value
            .as_array()
            .is_some_and(|rows| rows.iter().all(Value::is_string)),
        "keybinds" => value
            .as_object()
            .is_some_and(|map| map.values().all(Value::is_string)),
        "profile" => value.as_object().is_some_and(|map| {
            map.iter()
                .all(|(field, v)| match (field.as_str(), v.as_str()) {
                    ("name", Some(name)) => sequence_core::Store::valid_desktop_name(name),
                    ("photo", Some(photo)) => valid_photo(photo),
                    ("portrait" | "art", Some(s)) => {
                        sequence_core::Store::valid_desktop_portrait(field, s)
                    }
                    _ => false,
                })
        }),
        _ => false,
    }
}

/// Settings > General > Profile's photo (desktop/src/profile.ts): a PNG, JPEG or WebP held inline as whole base64
/// quanta, at most 32 KB. Never SVG, which can carry script, and never a URL, which would load from the network.
fn valid_photo(photo: &str) -> bool {
    let data = ["png", "jpeg", "webp"]
        .iter()
        .find_map(|kind| photo.strip_prefix(&format!("data:image/{kind};base64,")));
    let Some(data) = data else { return false };
    let body = data.trim_end_matches('=');
    photo.len() <= 32 * 1024
        && !body.is_empty()
        && data.len().is_multiple_of(4)
        && data.len() - body.len() <= 2
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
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
        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        let repo = dir.path().to_str().unwrap().to_owned();
        let file = dir.path().join("api.rs");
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
        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        assert_eq!(
            remote_jobs(&api).unwrap(),
            json!({"available":false,"jobs":[]}),
            "never an empty list passed off as the truth"
        );
        assert!(api.job_review("x").is_err(), "a review fails closed");
    }

    /// Continuity is read from and saved to the engine's settings: auto-failover off until turned on, auto-resume on,
    /// no backup order; a wrong value changes nothing, and none of it lands in the desktop's preferences.
    #[test]
    fn continuity_settings_round_trip_through_the_engine() {
        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        let read = settings(&api, None).unwrap();
        assert_eq!(read["auto_failover"], false, "opt-in: off by default");
        assert_eq!(read["auto_resume_on_reset"], true);
        assert_eq!(read["failover_order"], json!([]));
        assert!(settings(&api, Some(&json!({"auto_failover": true, "theme": "neon"}))).is_err());
        assert!(
            !api.store.lock().unwrap().failover_default().unwrap(),
            "nothing was written"
        );
        let saved = settings(
            &api,
            Some(
                &json!({"auto_failover": true, "auto_resume_on_reset": false,
                "failover_order": ["Codex", "claude"], "theme": "dark"}),
            ),
        )
        .unwrap();
        assert_eq!(saved["auto_failover"], true);
        assert_eq!(saved["auto_resume_on_reset"], false);
        assert_eq!(saved["failover_order"], json!(["codex", "claude"]));
        assert_eq!(saved["theme"], "dark");
        let s = api.store.lock().unwrap();
        assert!(s.failover_default().unwrap() && !s.auto_resume().unwrap());
        let prefs = s.kv("desktop.preferences").unwrap().unwrap();
        assert!(!prefs.contains("auto_failover"), "{prefs}");
    }

    #[test]
    fn linked_desktop_profile_carries_only_name_and_portrait() {
        let left = tempfile::tempdir().unwrap();
        let right = tempfile::tempdir().unwrap();
        let a = api(left.path());
        let b = api(right.path());
        let photo = "data:image/png;base64,AAAA";
        let private = json!({"added":["local"],"hidden":["removed:local"],"modes":{"local":"ask"},
            "path":"/local","accounts":true,"devices_enabled":true,"theme":"light","private":true});
        let mut existing = private.clone();
        existing["profile"] = json!({"name":"Ada","portrait":"black","photo":photo,"extra":true});
        let device = {
            let db = a.store.lock().unwrap();
            db.set_kv(KEY, &existing.to_string()).unwrap();
            let id = db.mem_device().unwrap();
            assert!(
                db.mem_vector().unwrap().contains_key(&id),
                "first offer includes old values"
            );
            id
        };
        let offer = || a.store.lock().unwrap().mem_ops_since(&device, 0).unwrap();
        let bodies = || {
            offer()
                .iter()
                .map(|op| {
                    assert_eq!(op.kind, "pref");
                    serde_json::from_str::<Value>(&op.body).unwrap()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            bodies(),
            [json!({"key":"desktop.profile","patch":{"name":"Ada","portrait":"black"}})]
        );
        let mut local =
            json!({"hidden":["mine"],"profile":{"photo":"data:image/webp;base64,BBBB"}});
        let apply = || b.store.lock().unwrap().mem_apply(&offer()).unwrap();
        settings(&b, Some(&local)).unwrap();
        assert_eq!(apply(), 1);
        local["profile"]["name"] = json!("Ada");
        local["profile"]["portrait"] = json!("black");
        let read = || {
            serde_json::from_str::<Value>(&b.store.lock().unwrap().kv(KEY).unwrap().unwrap())
                .unwrap()
        };
        assert_eq!(read(), local);
        settings(
            &a,
            Some(&json!({"profile":{"name":"Ada","portrait":"black"}})),
        )
        .unwrap();
        assert_eq!(bodies().len(), 1, "removing a photo is local");
        settings(&a, Some(&json!({"profile":{"portrait":"black"}}))).unwrap();
        assert_eq!(
            bodies()[1],
            json!({"key":"desktop.profile","patch":{"name":null}})
        );
        assert_eq!(apply(), 1);
        local["profile"].as_object_mut().unwrap().remove("name");
        assert_eq!(read(), local);
        settings(&a, Some(&json!({"profile":{"portrait":"purple"}}))).unwrap();
        assert_eq!(
            bodies()[2],
            json!({"key":"desktop.profile","patch":{"portrait":"purple"}})
        );
        assert_eq!(apply(), 1);
        local["profile"]["portrait"] = json!("purple");
        assert_eq!(read(), local);
        let choice = json!({"profile":{"portrait":"purple","art":"galaxy"}});
        settings(&a, Some(&choice)).unwrap();
        assert_eq!(
            bodies()[3],
            json!({"key":"desktop.profile","patch":{"art":"galaxy"}})
        );
        assert_eq!(apply(), 1);
        local["profile"]["art"] = json!("galaxy");
        assert_eq!(read(), local);
        settings(&a, Some(&json!({"profile":{"portrait":"mint"}}))).unwrap();
        assert_eq!(apply(), 1);
        local["profile"].as_object_mut().unwrap().remove("art");
        local["profile"]["portrait"] = json!("mint");
        assert_eq!(read(), local);
        assert_eq!(apply(), 0);
    }

    #[test]
    fn profile_art_is_independent_of_color() {
        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        for art in [
            "planet", "triple", "galaxy", "ringed", "crescent", "comet", "eclipse", "nebula",
            "initial",
        ] {
            let patch = json!({"profile":{"art":art,"portrait":"black","name":"Ada"}});
            settings(&api, Some(&patch)).unwrap();
            assert_eq!(settings(&api, None).unwrap()["profile"], patch["profile"]);
        }
        for bad in [json!("purple"), json!(null), json!(1)] {
            assert!(settings(&api, Some(&json!({"profile":{"art":bad}}))).is_err());
            assert_eq!(settings(&api, None).unwrap()["profile"]["art"], "initial");
        }
    }

    #[test]
    fn profile_portrait_accepts_only_known_colors() {
        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        for color in [
            "purple", "azure", "mint", "amber", "coral", "rose", "silver", "black",
        ] {
            let patch = json!({"profile": {"name": "Ada", "portrait": color}});
            settings(&api, Some(&patch)).unwrap();
            assert_eq!(settings(&api, None).unwrap()["profile"], patch["profile"]);
        }
        for bad in [
            json!("Black"),
            json!("red"),
            json!(""),
            json!(null),
            json!(1),
        ] {
            let patch = json!({"profile": {"portrait": bad}});
            assert!(settings(&api, Some(&patch)).is_err());
            assert_eq!(
                settings(&api, None).unwrap()["profile"]["portrait"],
                "black"
            );
        }
    }

    /// Settings > General > Profile: a display name of one plain line and an inline raster photo under 32 KB. An SVG,
    /// a URL, an oversized picture or an unknown field is refused, and a refused save writes nothing.
    #[test]
    fn a_profile_is_a_plain_name_and_a_small_inline_photo() {
        const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let ok = |v: Value| valid_setting("profile", &v);
        assert!(ok(json!({})));
        assert!(ok(json!({"name": "Ada Lovelace"})));
        assert!(ok(json!({"name": "Ada", "photo": PNG})));
        assert!(ok(
            json!({"photo": "data:image/jpeg;base64,/9j/4AAQSkZJRg=="})
        ));
        assert!(ok(
            json!({"photo": "data:image/webp;base64,UklGRhoAAABXRUJQ"})
        ));
        // The most whole base64 quanta that fit under the cap; one more quantum goes over it.
        let head = "data:image/webp;base64,";
        let fits = format!("{head}{}", "A".repeat((32 * 1024 - head.len()) / 4 * 4));
        assert!(fits.len() <= 32 * 1024 && fits.len() + 4 > 32 * 1024);
        assert!(
            ok(json!({ "photo": fits })),
            "the largest photo under the cap"
        );
        for bad in [
            json!("Ada"),
            json!({"name": ""}),
            json!({"name": "x".repeat(65)}),
            json!({"name": "Ada\u{202e}"}),
            json!({"name": "Ada\nLovelace"}),
            // Stored as sent, so a name is refused unless it is already trimmed: no padding past the cap, no line
            // breaks around it, and no Unicode line or paragraph separator inside it.
            json!({"name": "\nAda\n"}),
            json!({"name": " Ada"}),
            json!({ "name": format!("{}A", " ".repeat(100_000)) }),
            json!({"name": "Ada\u{2028}Lovelace"}),
            json!({"name": "Ada\u{2029}Lovelace"}),
            json!({"name": 7}),
            // Whole base64 quanta only.
            json!({"photo": "data:image/png;base64,AAAAA"}),
            json!({"photo": "data:image/webp;base64,AAA"}),
            json!({"photo": "data:image/jpeg;base64,AAAAAA="}),
            json!({"photo": "data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+"}),
            json!({"photo": "data:image/svg+xml,<svg onload=\"alert(1)\"/>"}),
            json!({"photo": "https://example.test/me.png"}),
            json!({"photo": "javascript:alert(1)"}),
            json!({"photo": "data:image/png;base64,abc\"><img src=x>"}),
            json!({"photo": "data:image/gif;base64,R0lGODlhAQABAAAAACw="}),
            json!({"photo": ""}),
            json!({ "photo": format!("{fits}AAAA") }),
            json!({"name": "Ada", "email": "a@example.test"}),
        ] {
            assert!(!ok(bad.clone()), "{bad}");
        }

        let dir = tempfile::tempdir().unwrap();
        let api = api(dir.path());
        let saved = settings(
            &api,
            Some(&json!({"profile": {"name": "Ada", "photo": PNG}})),
        )
        .unwrap();
        assert_eq!(saved["profile"], json!({"name": "Ada", "photo": PNG}));
        assert!(settings(
            &api,
            Some(&json!({"profile": {"photo": "https://example.test/x.png"}}))
        )
        .is_err());
        assert_eq!(
            settings(&api, None).unwrap()["profile"]["photo"],
            PNG,
            "a refused photo changes nothing"
        );
        let removed = settings(&api, Some(&json!({"profile": {"name": "Ada"}}))).unwrap();
        assert_eq!(removed["profile"], json!({"name": "Ada"}), "Remove photo");
    }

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
