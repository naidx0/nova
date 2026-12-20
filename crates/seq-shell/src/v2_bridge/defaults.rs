//! The model and effort new threads start on, and the effort and speed last chosen for each model: kept on this
//! computer only, in `app_kv` (never Settings' Main document, which joins the device log and keeps neither).
use super::off_ui;
use crate::{Api, R};
use sequence_core::providers::Registry;
use sequence_core::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const DEFAULT_KEY: &str = "v2.default_model";
const EFFORTS_KEY: &str = "v2.model_efforts";
const SPEEDS_KEY: &str = "v2.model_speeds";

/// A model as a provider lists it, at an effort (`None`: the model lists no effort and none was kept).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2ModelPick {
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
}

/// What the picker reads: the model new threads start on and the effort last chosen for each model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2ModelDefaults {
    /// `None`: no default was made on this computer. A kept default whose model is no longer offered reads as its
    /// provider's first model (the first provider's, when the provider is gone too).
    pub default: Option<V2ModelPick>,
    /// The effort last chosen for each model, keyed `provider/model`.
    pub efforts: BTreeMap<String, String>,
    /// The speed picked for each model, keyed `provider/model`: only a speed the model advertises now. A model with
    /// none runs at its CLI's own default.
    #[serde(default)]
    pub speeds: BTreeMap<String, String>,
}

fn effort_key(provider: &str, model: &str) -> String {
    format!("{provider}/{model}")
}

/// Prefer the model's advertised IDs. Older entries without a list use the registry's levels.
fn check_effort(reg: &Registry, provider: &str, model: &str, effort: &str) -> R<()> {
    let m = reg
        .provider(provider)
        .and_then(|p| p.model(model))
        .ok_or_else(|| format!("{provider} offers no model called {model}."))?;
    let offered = if m.efforts.is_empty() {
        reg.effort_labels.contains_key(effort)
    } else {
        m.efforts.iter().any(|e| e == effort)
    };
    if !offered || !sequence_core::providers::safe_model_id(effort) {
        return Err(format!("{model} has no effort called {effort}."));
    }
    Ok(())
}

/// The kept default as the registry offers it now: a model no longer listed falls back to its provider's first model,
/// a provider no longer listed to the first provider's; the effort is the kept one when the model takes it, else the
/// model's recommended one.
pub fn resolve_default(reg: &Registry, kept: &V2ModelPick) -> Option<V2ModelPick> {
    let (p, m) = match reg.provider(&kept.provider) {
        Some(p) => (p, p.model(&kept.model).or_else(|| p.models.first())?),
        None => reg
            .providers
            .iter()
            .find_map(|p| Some((p, p.models.first()?)))?,
    };
    let effort = (kept.effort.clone())
        .filter(|e| check_effort(reg, &p.id, &m.id, e).is_ok())
        .or_else(|| m.recommended.clone());
    Some(V2ModelPick {
        provider: p.id.clone(),
        model: m.id.clone(),
        effort,
    })
}

fn kept_default(s: &Store) -> Option<V2ModelPick> {
    let raw = s.kv(DEFAULT_KEY).ok().flatten()?;
    crate::json_from_str(&raw).ok()
}

fn kept_efforts(s: &Store) -> BTreeMap<String, String> {
    (s.kv(EFFORTS_KEY).ok().flatten())
        .and_then(|raw| crate::json_from_str(&raw).ok())
        .unwrap_or_default()
}

fn remember_effort(s: &Store, provider: &str, model: &str, effort: &str) -> R<()> {
    let mut all = kept_efforts(s);
    all.insert(effort_key(provider, model), effort.to_string());
    let body = serde_json::to_string(&all).map_err(crate::e)?;
    s.set_kv(EFFORTS_KEY, &body).map_err(crate::e)
}

fn kept_speeds(s: &Store) -> BTreeMap<String, String> {
    (s.kv(SPEEDS_KEY).ok().flatten())
        .and_then(|raw| crate::json_from_str(&raw).ok())
        .unwrap_or_default()
}

/// The kept speeds `reg` still offers. One whose model stopped advertising it is left kept, not deleted: a CLI not
/// discovered yet lists no speeds, and the person's pick holds again once it does.
fn live_speeds(reg: &Registry, mut kept: BTreeMap<String, String>) -> BTreeMap<String, String> {
    kept.retain(|key, speed| {
        reg.providers.iter().any(|p| {
            (p.models.iter()).any(|m| {
                effort_key(&p.id, &m.id) == *key && m.speeds.iter().any(|x| x.id == *speed)
            })
        })
    });
    kept
}

/// Read what `s` keeps against `reg`.
pub fn read_defaults(s: &Store, reg: &Registry) -> V2ModelDefaults {
    let mut efforts = kept_efforts(s);
    efforts.retain(|key, effort| {
        key.split_once('/')
            .is_some_and(|(provider, model)| check_effort(reg, provider, model, effort).is_ok())
    });
    V2ModelDefaults {
        default: kept_default(s).and_then(|k| resolve_default(reg, &k)),
        efforts,
        speeds: live_speeds(reg, kept_speeds(s)),
    }
}

/// Keep `speed` as `provider`'s `model`'s speed on this computer: one the model advertises, or blank for the CLI's
/// own default. Anything else is refused and nothing is written.
pub(crate) fn set_speed(
    s: &Store,
    reg: &Registry,
    provider: &str,
    model: &str,
    speed: &str,
) -> R<()> {
    let m = reg
        .provider(provider)
        .and_then(|p| p.model(model))
        .ok_or_else(|| format!("{provider} offers no model called {model}."))?;
    let mut all = kept_speeds(s);
    if speed.is_empty() {
        all.remove(&effort_key(provider, model));
    } else if m.speeds.iter().any(|x| x.id == speed) {
        all.insert(effort_key(provider, model), speed.to_string());
    } else {
        return Err(format!("{model} has no speed called {speed}."));
    }
    let body = serde_json::to_string(&all).map_err(crate::e)?;
    s.set_kv(SPEEDS_KEY, &body).map_err(crate::e)
}

pub(crate) fn local_key(live: Option<&crate::live::Live>) -> Option<String> {
    live?.peers.get()?.with_quiet(|m| Ok(m.key().to_hex())).ok()
}

/// A top-level coding thread whose stored route still belongs to this computer, even if a remote host is offline.
pub(crate) fn local_coding_thread(s: &Store, id: i64, local: Option<&str>) -> R<bool> {
    Ok(s.thread(id).map_err(crate::e)?.is_some_and(|t| {
        t.parent_id.is_none() && !t.archived && matches!(t.kind.as_str(), "chat" | "project")
    }) && s.thread_owner(id)?.is_none()
        && s.dm_teammate(id).map_err(crate::e)?.is_none()
        && s.thread_teammate(id).is_none()
        && s.kv(&crate::peers::devices::run_on_key(id))
            .map_err(crate::e)?
            .is_none_or(|k| k.trim().is_empty())
        && s.room_by_thread_id(id)
            .map_err(crate::e)?
            .and_then(|r| r.host_device_id)
            .is_none_or(|host| host.is_empty() || Some(host.as_str()) == local))
}

/// The speed ask a run of `provider`'s `model` carries: the one picked on this computer while the model still
/// advertises it, else none (the CLI's own default, at no extra cost).
pub(crate) fn speed_args(s: &Store, reg: &Registry, provider: &str, model: &str) -> Vec<String> {
    (live_speeds(reg, kept_speeds(s)).remove(&effort_key(provider, model)))
        .map(|id| seq_providers::speed_arg(&id))
        .into_iter()
        .collect()
}

/// A signed reply continues the owner's current seat. Only a thread without a previous
/// model may take a default, and only for the provider the owner agreed to run.
pub(crate) fn reply_pick(
    s: &Store,
    reg: &Registry,
    thread: i64,
    provider: &str,
    requested: Option<(&str, Option<String>)>,
) -> R<V2ModelPick> {
    let side = s
        .thread_side(thread)
        .map_err(crate::e)?
        .filter(|side| requested.is_some() || side.agent == provider)
        .ok_or("The thread's provider changed. Continue on its own computer.")?;
    let p = reg
        .provider(provider)
        .ok_or("The thread's provider is unavailable on its computer.")?;
    let (model, effort) = if let Some((id, effort)) = requested {
        (p.model(id), effort)
    } else if side.model.is_empty() {
        if let Some(d) = kept_default(s).filter(|d| d.provider == provider) {
            (p.model(&d.model), d.effort)
        } else {
            (p.models.first(), None)
        }
    } else {
        (p.model(&side.model), side.effort)
    };
    let model = model.ok_or("Choose an available model on the thread's own computer.")?;
    if sequence_core::providers::agent_for(provider, Some(&model.id)) != provider {
        return Err("The thread's model belongs to a different provider.".into());
    }
    if let Some(e) = &effort {
        check_effort(reg, provider, &model.id, e)?;
    }
    Ok(V2ModelPick {
        provider: provider.into(),
        model: model.id.clone(),
        effort: effort.or_else(|| model.recommended.clone()),
    })
}

/// What a prompt runs on when it leaves something out: with no `model`, the default (`None`: none is kept, and the
/// agent is picked as before) at its effort; with a model and no `effort`, the effort last chosen for that model.
pub(super) fn prompt_pick(
    s: &Store,
    reg: &Registry,
    provider: Option<&str>,
    model: Option<&str>,
    effort: Option<String>,
) -> (Option<V2ModelPick>, Option<String>) {
    let d = read_defaults(s, reg);
    let Some(m) = model else {
        let effort = effort.or_else(|| d.default.as_ref().and_then(|p| p.effort.clone()));
        return (d.default, effort);
    };
    let effort = effort.or_else(|| {
        let p = reg
            .providers
            .iter()
            .find(|p| provider.is_none_or(|id| p.id == id) && p.model(m).is_some())?;
        d.efforts.get(&effort_key(&p.id, m)).cloned()
    });
    (None, effort)
}

impl Api {
    /// The default model and effort for new threads on this computer, and the effort last chosen for each model,
    /// read off the UI thread.
    pub fn v2_model_defaults(&self) -> R<V2ModelDefaults> {
        let store = std::sync::Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            read_defaults(&s, &reg)
        })
    }

    /// Make `provider`'s `model` at `effort` the default for new threads on this computer, off the UI thread; the
    /// effort is also remembered for that model. A model the provider does not offer, or an effort it does not take,
    /// is refused and nothing is written.
    pub fn v2_set_default_model(
        &self,
        provider: String,
        model: String,
        effort: String,
    ) -> R<V2ModelDefaults> {
        let store = std::sync::Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            check_effort(&reg, &provider, &model, &effort)?;
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            let pick = V2ModelPick {
                provider,
                model,
                effort: Some(effort),
            };
            let body = serde_json::to_string(&pick).map_err(crate::e)?;
            s.set_kv(DEFAULT_KEY, &body).map_err(crate::e)?;
            remember_effort(
                &s,
                &pick.provider,
                &pick.model,
                pick.effort.as_deref().unwrap_or(""),
            )?;
            Ok(read_defaults(&s, &reg))
        })?
    }

    /// Keep `speed` for `provider`'s `model` on this computer, off the UI thread; blank goes back to the CLI's own
    /// default. A speed the model does not advertise is refused and nothing is written.
    pub fn v2_set_model_speed(
        &self,
        provider: String,
        model: String,
        speed: String,
        thread_id: Option<String>,
    ) -> R<()> {
        let store = std::sync::Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            let key = local_key(live.as_deref());
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(id) = thread_id {
                if !local_coding_thread(
                    &s,
                    id.parse().map_err(|_| "Invalid thread id")?,
                    key.as_deref(),
                )? {
                    return Err("Choose a speed in a local chat.".into());
                }
            }
            set_speed(&s, &reg, &provider, &model, &speed)
        })?
    }

    /// Remember `effort` as the one last chosen for `provider`'s `model` on this computer, off the UI thread; the next
    /// pick of that model starts there. Refused like [`Api::v2_set_default_model`].
    pub fn v2_set_model_effort(&self, provider: String, model: String, effort: String) -> R<()> {
        let store = std::sync::Arc::clone(&self.store);
        let live = self.live.get().cloned();
        off_ui(move || {
            let reg = Api::models_for(live.as_deref());
            check_effort(&reg, &provider, &model, &effort)?;
            let s = store.lock().unwrap_or_else(|e| e.into_inner());
            remember_effort(&s, &provider, &model, &effort)
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::providers::builtin_registry;

    fn pick(p: &str, m: &str, e: Option<&str>) -> V2ModelPick {
        V2ModelPick {
            provider: p.into(),
            model: m.into(),
            effort: e.map(String::from),
        }
    }

    #[test]
    fn discovered_efforts_are_scoped_to_the_model_that_advertised_them() {
        let mut reg = builtin_registry();
        let p = reg.providers.iter_mut().find(|p| p.id == "claude").unwrap();
        let m = &mut p.models[0];
        m.efforts.push("Deep-v2".into());
        let id = m.id.clone();
        let other = p.models[1].id.clone();
        assert!(check_effort(&reg, "claude", &id, "Deep-v2").is_ok());
        assert!(check_effort(&reg, "claude", &other, "Deep-v2").is_err());
        let kept = pick("claude", &id, Some("Deep-v2"));
        assert_eq!(resolve_default(&reg, &kept), Some(kept));
        let api = super::super::tests::test_api();
        let store = api.store.lock().unwrap();
        remember_effort(&store, "claude", &id, "Deep-v2").unwrap();
        assert_eq!(
            prompt_pick(&store, &reg, Some("claude"), Some(&id), None)
                .1
                .as_deref(),
            Some("Deep-v2")
        );
        assert_eq!(
            prompt_pick(&store, &builtin_registry(), Some("claude"), Some(&id), None).1,
            None
        );
    }

    /// A default naming a model its provider no longer offers reads as that provider's first model, at that model's
    /// recommended effort when it does not take the kept one; a gone provider falls to the first provider's first.
    #[test]
    fn an_unknown_default_falls_back_to_the_providers_first_model() {
        let reg = builtin_registry();
        let claude = reg.provider("claude").unwrap();
        let first = &claude.models[0];
        let listed = &claude.models[1];
        assert_eq!(
            resolve_default(&reg, &pick("claude", &listed.id, Some("high"))),
            Some(pick("claude", &listed.id, Some("high"))),
            "a listed model stays as kept"
        );
        assert_eq!(
            resolve_default(&reg, &pick("claude", "opus-1999", Some("high"))),
            Some(pick("claude", &first.id, Some("high")))
        );
        assert_eq!(
            resolve_default(&reg, &pick("claude", &listed.id, Some("ultra"))),
            Some(pick("claude", &listed.id, listed.recommended.as_deref())),
            "an effort the model does not take reads as its recommended"
        );
        let top = reg.providers.iter().find(|p| !p.models.is_empty()).unwrap();
        assert_eq!(
            resolve_default(&reg, &pick("gone-agent", "x", None)).map(|p| (p.provider, p.model)),
            Some((top.id.clone(), top.models[0].id.clone()))
        );
    }

    /// The default and each model's effort are kept on this computer (`app_kv`), never in Settings' Main document,
    /// which syncs to the person's other computers and keeps no effort.
    #[test]
    fn the_default_and_each_models_effort_are_kept_on_this_computer() {
        let api = super::super::tests::test_api();
        assert_eq!(api.v2_model_defaults().unwrap(), V2ModelDefaults::default());
        let reg = Api::list_models();
        let claude = reg.provider("claude").unwrap();
        let (a, b) = (claude.models[0].id.clone(), claude.models[1].id.clone());
        let d = api
            .v2_set_default_model("claude".into(), a.clone(), "high".into())
            .unwrap();
        assert_eq!(d.default, Some(pick("claude", &a, Some("high"))));
        api.v2_set_model_effort("claude".into(), b.clone(), "low".into())
            .unwrap();
        let read = api.v2_model_defaults().unwrap();
        assert_eq!(read.default, Some(pick("claude", &a, Some("high"))));
        assert_eq!(
            read.efforts.get(&format!("claude/{a}")).map(String::as_str),
            Some("high")
        );
        assert_eq!(
            read.efforts.get(&format!("claude/{b}")).map(String::as_str),
            Some("low")
        );
        let s = api.store.lock().unwrap();
        assert!(
            s.app_settings(None).unwrap().values["default_model"].is_null(),
            "Settings' synced default is untouched"
        );
    }

    /// A speed is kept per model on this computer, and only one the model advertises; blank goes back to the CLI's own
    /// default. A run carries the pick only while the model still advertises it, and the picker never shows a stale one.
    #[test]
    fn a_models_speed_is_one_it_advertises_and_blank_inherits() {
        use sequence_core::providers::Speed;
        let s = Store::memory_db().unwrap();
        let mut reg = builtin_registry();
        let advertise = |reg: &mut Registry, p: &str, m: &str, ids: &[&str]| {
            let p = reg.providers.iter_mut().find(|x| x.id == p).unwrap();
            let m = p.models.iter_mut().find(|x| x.id == m).unwrap();
            m.speeds = (ids.iter())
                .map(|id| Speed {
                    id: id.to_string(),
                    name: id.to_string(),
                    desc: String::new(),
                })
                .collect();
        };
        advertise(&mut reg, "claude", "opus", &["fast"]);
        advertise(&mut reg, "codex", "gpt-6.1-sol", &["priority"]);
        for (p, m, sp) in [
            ("claude", "opus", "priority"),
            ("claude", "opus", "FAST"),
            ("claude", "sonnet", "fast"),
            ("claude", "opus-1999", "fast"),
            ("nobody", "x", "fast"),
        ] {
            assert!(set_speed(&s, &reg, p, m, sp).is_err(), "{p} {m} {sp}");
        }
        assert!(read_defaults(&s, &reg).speeds.is_empty(), "nothing kept");
        set_speed(&s, &reg, "claude", "opus", "fast").unwrap();
        set_speed(&s, &reg, "codex", "gpt-6.1-sol", "priority").unwrap();
        assert_eq!(
            read_defaults(&s, &reg).speeds,
            BTreeMap::from([
                ("claude/opus".to_string(), "fast".to_string()),
                ("codex/gpt-6.1-sol".to_string(), "priority".to_string()),
            ])
        );
        // The internal marker must contain a character no model id can use.
        assert_eq!(speed_args(&s, &reg, "claude", "opus"), ["seq-speed=fast"]);
        assert_eq!(
            speed_args(&s, &reg, "codex", "gpt-6.1-sol"),
            ["seq-speed=priority"]
        );
        assert!(
            speed_args(&s, &reg, "claude", "sonnet").is_empty(),
            "control: no pick"
        );
        assert!(
            speed_args(&s, &reg, "codex", "opus").is_empty(),
            "another provider's model"
        );
        // Blank: the CLI's own default again.
        set_speed(&s, &reg, "codex", "gpt-6.1-sol", "").unwrap();
        assert!(speed_args(&s, &reg, "codex", "gpt-6.1-sol").is_empty());
        assert!(!read_defaults(&s, &reg)
            .speeds
            .contains_key("codex/gpt-6.1-sol"));
        // The CLI stops advertising it: no run asks, and the picker shows none.
        advertise(&mut reg, "claude", "opus", &[]);
        assert!(speed_args(&s, &reg, "claude", "opus").is_empty());
        assert!(read_defaults(&s, &reg).speeds.is_empty());
        assert!(
            s.app_settings(None)
                .unwrap()
                .values
                .get("model_speeds")
                .is_none(),
            "never Settings' synced document"
        );
    }

    /// Fail closed: a model not offered or an effort the model does not take is refused, and nothing is written.
    #[test]
    fn an_unoffered_model_or_effort_is_refused_and_nothing_is_kept() {
        let api = super::super::tests::test_api();
        let reg = Api::list_models();
        let a = reg.provider("claude").unwrap().models[0].id.clone();
        for (p, m, e) in [
            ("claude", "opus-1999", "high"),
            ("nobody", "x", "high"),
            ("claude", a.as_str(), "ultra"),
            ("claude", a.as_str(), "loud"),
        ] {
            assert!(
                api.v2_set_default_model(p.into(), m.into(), e.into())
                    .is_err(),
                "{p} {m} {e}"
            );
            assert!(
                api.v2_set_model_effort(p.into(), m.into(), e.into())
                    .is_err(),
                "{p} {m} {e}"
            );
        }
        assert_eq!(api.v2_model_defaults().unwrap(), V2ModelDefaults::default());
        // Control: the same model at an effort it takes is kept.
        assert!(api
            .v2_set_model_effort("claude".into(), a, "high".into())
            .is_ok());
    }
}
