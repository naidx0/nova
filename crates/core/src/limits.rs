//! What a run may do and when it may start (docs/redesign/GAPS.md 2.9, Home's Control, screens 405 and 406): the spend
//! cap, the guardrails, the runtime settings, and the one check every run start goes through ([`Store::run_start_check`]).
//! Settings live in `app_kv`; a value this build cannot read falls back to the default, which is the narrower choice.
use crate::approval::{ApprovalHub, Mode};
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::home::Spend;
use crate::pilots::{may_start, GUARDRAIL_WORDS};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const CAP_KEY: &str = "control.spend_cap";
const GUARDRAILS_KEY: &str = "control.guardrails";
const RUNTIME_KEY: &str = "control.runtime";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapPeriod {
    Day,
    #[default]
    Month,
}

/// The spend cap: `usd` per `period` (local day or month), or off (`usd: None`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SpendCap {
    pub usd: Option<f64>,
    #[serde(default)]
    pub period: CapPeriod,
}

/// The cap with what was spent in its period: `state` is "off", "under", "over", or "unknown" when the usage store could
/// not be read (a run then does not start while a cap is set).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapState {
    #[serde(flatten)]
    pub cap: SpendCap,
    pub spent_usd: Option<f64>,
    pub unpriced_tokens: Option<u64>,
    pub state: &'static str,
}

/// Ask the person before these, for every pilot (each pilot's own `ask_before` adds to them).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guardrails {
    pub ask_before: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Internet {
    All,
    #[default]
    Approved,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeSettings {
    /// Runs at once; a start past it is refused (`busy`).
    pub parallel_runs: u32,
    /// A run is stopped this long after it started.
    pub run_timeout_min: u32,
    /// How many times a failed run starts again.
    pub retry_failed: u32,
    pub internet: Internet,
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            parallel_runs: crate::team::TEAM_LIMIT as u32,
            run_timeout_min: 45,
            retry_failed: 1,
            internet: Internet::Approved,
        }
    }
}

/// What a run that may start must keep to: the starter stops it at `timeout_ms`, starts a failed one again up to
/// `retries` times, applies `internet` with [`apply_internet`], and asks before what `ask_before` names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunLimits {
    pub timeout_ms: u64,
    pub retries: u32,
    pub internet: Internet,
    pub ask_before: Vec<String>,
}

fn usd(v: f64) -> String {
    format!("${v:.2}")
}

impl Store {
    fn setting<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> rusqlite::Result<T> {
        Ok(self
            .kv(key)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }

    fn put_setting(&self, key: &str, v: &impl Serialize) -> Result<(), ApiError> {
        self.set_kv(key, &crate::json_to_string(v).unwrap_or_default())?;
        self.changed(Change::Control);
        Ok(())
    }

    /// The cap with what was spent in its period, from `spend` (the usage store's answer).
    /// When no explicit spend cap is configured in `control.spend_cap`, `app_settings.daily_spend_limit` applies as a daily cap.
    pub fn spend_cap(&self, spend: &Result<Spend, String>) -> Result<CapState, ApiError> {
        let mut cap: SpendCap = self.setting(CAP_KEY)?;
        if cap.usd.is_none() {
            if let Some(daily) = self.app_settings(None)?.values["daily_spend_limit"].as_f64() {
                cap = SpendCap {
                    usd: Some(daily),
                    period: CapPeriod::Day,
                };
            }
        }
        let spent = spend.as_ref().ok().map(|s| match cap.period {
            CapPeriod::Day => s.today_usd,
            CapPeriod::Month => s.month_usd,
        });
        let state = match (cap.usd, spent) {
            (None, _) => "off",
            (Some(_), None) => "unknown",
            (Some(c), Some(s)) if s >= c => "over",
            _ => "under",
        };
        let unpriced_tokens = spend.as_ref().ok().map(|s| s.unpriced_tokens);
        Ok(CapState {
            cap,
            spent_usd: spent,
            unpriced_tokens,
            state,
        })
    }

    /// Set the cap: `usd` positive (at most a million) or `None` for off; the period stays when not given.
    pub fn set_spend_cap(
        &self,
        usd: Option<f64>,
        period: Option<CapPeriod>,
    ) -> Result<SpendCap, ApiError> {
        if usd.is_some_and(|u| !u.is_finite() || u <= 0.0 || u > 1_000_000.0) {
            return Err(ApiError::invalid(
                "A spend cap is a positive number of dollars, or null for off.",
            ));
        }
        let old: SpendCap = self.setting(CAP_KEY)?;
        let cap = SpendCap {
            usd,
            period: period.unwrap_or(old.period),
        };
        self.put_setting(CAP_KEY, &cap)?;
        Ok(cap)
    }

    pub fn guardrails(&self) -> Result<Guardrails, ApiError> {
        Ok(self.setting(GUARDRAILS_KEY)?)
    }

    pub fn set_guardrails(&self, ask_before: Vec<String>) -> Result<Guardrails, ApiError> {
        if let Some(a) = ask_before
            .iter()
            .find(|a| !GUARDRAIL_WORDS.contains(&a.as_str()))
        {
            return Err(ApiError::invalid(format!(
                "{a}: ask before takes email, spend, delete, publish or install."
            )));
        }
        let g = Guardrails {
            ask_before: GUARDRAIL_WORDS
                .iter()
                .filter(|a| ask_before.iter().any(|b| b == *a))
                .map(|a| a.to_string())
                .collect(),
        };
        self.put_setting(GUARDRAILS_KEY, &g)?;
        Ok(g)
    }

    pub fn runtime_settings(&self) -> Result<RuntimeSettings, ApiError> {
        Ok(self.setting(RUNTIME_KEY)?)
    }

    /// Change some runtime settings: `patch` holds the keys to replace.
    pub fn set_runtime_settings(&self, patch: &Value) -> Result<RuntimeSettings, ApiError> {
        let obj = patch
            .as_object()
            .ok_or_else(|| ApiError::invalid("Send the settings as an object."))?;
        let mut merged = serde_json::to_value(self.runtime_settings()?).unwrap_or_default();
        for (k, v) in obj {
            if merged.get(k).is_none() {
                return Err(ApiError::invalid(format!("{k} is not a runtime setting.")));
            }
            merged[k] = v.clone();
        }
        let r: RuntimeSettings =
            serde_json::from_value(merged).map_err(|e| ApiError::invalid(e.to_string()))?;
        if !(1..=16).contains(&r.parallel_runs)
            || !(1..=1440).contains(&r.run_timeout_min)
            || r.retry_failed > 3
        {
            return Err(ApiError::invalid(
                "Parallel runs is 1 to 16, the run timeout 1 to 1440 minutes, retries 0 to 3.",
            ));
        }
        self.put_setting(RUNTIME_KEY, &r)?;
        Ok(r)
    }

    /// The one check before a run starts, for a pilot's run or any other. Refused (fail closed): a paused or unknown
    /// pilot (`conflict`, `not_found`), spend at or past the cap (`over_cap`), spend that could not be read while a cap is
    /// set (`spend_unknown`), or as many runs going as parallel runs allows (`busy`). Else what the run must keep to.
    /// `spend` is read only while a cap is set, the app's or the pilot's own monthly one (#1042).
    pub fn run_start_check(
        &self,
        spend: impl FnOnce() -> Result<Spend, String>,
        pilot: Option<&str>,
    ) -> Result<RunLimits, ApiError> {
        let mut ask_before = self.guardrails()?.ask_before;
        let mut own = None;
        if let Some(id) = pilot {
            let t = self
                .teammate(id)?
                .ok_or_else(|| ApiError::not_found(format!("There is no pilot @{id}.")))?;
            may_start(&t).map_err(ApiError::conflict)?;
            own = t.pilot.spend_cap_month_usd.map(|c| (id, t.name.clone(), c));
            ask_before.extend(
                t.pilot
                    .ask_before
                    .into_iter()
                    .filter(|a| !ask_before.contains(a))
                    .collect::<Vec<_>>(),
            );
        }
        let set: SpendCap = self.setting(CAP_KEY)?;
        let daily = self.app_settings(None)?.values["daily_spend_limit"].as_f64();
        let spend = if set.usd.is_some() || daily.is_some() || own.is_some() {
            spend()
        } else {
            Ok(Spend::default())
        };
        let cap = self.spend_cap(&spend)?;
        let limit = cap.cap.usd.unwrap_or_default();
        match (cap.state, &spend) {
            ("over", _) => {
                let spent = cap.spent_usd.unwrap_or_default();
                let per = if cap.cap.period == CapPeriod::Day {
                    "a day"
                } else {
                    "a month"
                };
                return Err(ApiError {
                    code: "over_cap",
                    message: format!(
                        "Spend reached the {} {per} cap ({} spent).",
                        usd(limit),
                        usd(spent)
                    ),
                });
            }
            ("unknown", Err(why)) => {
                return Err(ApiError {
                    code: "spend_unknown",
                    message: format!(
                        "Spend could not be read, so the {} cap cannot be checked: {why}. Turn off the Spend limit in Settings > Workspaces to run anyway.",
                        usd(limit)
                    ),
                });
            }
            _ => {}
        }
        if let Some(day_limit) = daily {
            match &spend {
                Ok(s) if s.today_usd >= day_limit => {
                    return Err(ApiError {
                        code: "over_cap",
                        message: format!(
                            "Spend reached the {} a day cap ({} spent).",
                            usd(day_limit),
                            usd(s.today_usd)
                        ),
                    });
                }
                Err(why) => {
                    return Err(ApiError {
                        code: "spend_unknown",
                        message: format!(
                            "Spend could not be read, so the {} cap cannot be checked: {why}. Turn off the Spend limit in Settings > Workspaces to run anyway.",
                            usd(day_limit)
                        ),
                    });
                }
                _ => {}
            }
        }
        if let Some((id, name, limit)) = own {
            let spent = match &spend {
                Ok(s) => s.pilots.get(id).copied().unwrap_or_default(),
                Err(why) => {
                    return Err(ApiError {
                        code: "spend_unknown",
                        message: format!("Spend could not be read, so {name}'s {} a month limit cannot be checked: {why}. Remove {name}'s limit in Settings > Pilots to run anyway.", usd(limit)),
                    })
                }
            };
            if spent >= limit {
                return Err(ApiError {
                    code: "over_cap",
                    message: format!(
                        "{name} reached its {} a month limit ({} spent).",
                        usd(limit),
                        usd(spent)
                    ),
                });
            }
        }
        let r = self.runtime_settings()?;
        let running: i64 = self.conn.query_row(
            "SELECT count(*) FROM threads WHERE status='running'",
            [],
            |x| x.get(0),
        )?;
        if running >= i64::from(r.parallel_runs) {
            return Err(ApiError {
                code: "busy",
                message: format!(
                    "{running} runs are going; parallel runs is {}.",
                    r.parallel_runs
                ),
            });
        }
        Ok(RunLimits {
            timeout_ms: u64::from(r.run_timeout_min) * 60_000,
            retries: r.retry_failed,
            internet: r.internet,
            ask_before,
        })
    }
}

/// Hold a run to the internet policy through the approval hub. `approved`: never above Auto, so every web call or other
/// network step asks (an "Always allow" rule is how a site is approved). `none`: the run declines whatever it would ask,
/// web calls among it, at once. `all`: as the run's mode says.
pub fn apply_internet(hub: &ApprovalHub, run_id: &str, internet: Internet) {
    match internet {
        Internet::All => {}
        Internet::Approved => hub.set_run_ceiling(run_id, Mode::Auto),
        Internet::None => hub.set_run_declining(
            run_id,
            crate::profiles::effective_mode(hub.run_mode(run_id), Some(Mode::Auto)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spent(month: f64, today: f64) -> Result<Spend, String> {
        Ok(Spend {
            today_usd: today,
            month_usd: month,
            ..Spend::default()
        })
    }

    fn never() -> Result<Spend, String> {
        panic!("spend is read only while a cap is set")
    }

    #[test]
    fn the_cap_reads_its_period_and_refuses_a_run_at_it_or_when_spend_is_unknown() {
        let s = Store::memory_db().unwrap();
        assert_eq!(s.spend_cap(&spent(9.0, 1.0)).unwrap().state, "off");
        assert!(s.run_start_check(never, None).is_ok(), "no cap, no read");
        s.set_spend_cap(Some(50.0), None).unwrap();
        let c = s.spend_cap(&spent(49.99, 1.0)).unwrap();
        assert_eq!(
            (c.cap.period, c.spent_usd, c.state),
            (CapPeriod::Month, Some(49.99), "under")
        );
        assert!(s.run_start_check(|| spent(49.99, 1.0), None).is_ok());
        let e = s.run_start_check(|| spent(50.0, 1.0), None).unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            (
                "over_cap",
                "Spend reached the $50.00 a month cap ($50.00 spent)."
            )
        );
        let e = s
            .run_start_check(|| Err("usage.db is locked".into()), None)
            .unwrap_err();
        assert_eq!(e.code, "spend_unknown", "fail closed");
        assert!(
            e.message
                .ends_with("Turn off the Spend limit in Settings > Workspaces to run anyway."),
            "{}",
            e.message
        );
        s.set_spend_cap(Some(50.0), Some(CapPeriod::Day)).unwrap();
        assert!(
            s.run_start_check(|| spent(400.0, 10.0), None).is_ok(),
            "a day cap reads today"
        );
        assert_eq!(
            s.set_spend_cap(Some(60.0), None).unwrap().period,
            CapPeriod::Day,
            "the period stays"
        );
        assert_eq!(
            s.run_start_check(|| spent(400.0, 60.0), None)
                .unwrap_err()
                .code,
            "over_cap"
        );
        assert_eq!(
            s.set_spend_cap(Some(-1.0), None).unwrap_err().code,
            "invalid"
        );
        s.set_spend_cap(None, None).unwrap();
        assert!(s.run_start_check(never, None).is_ok(), "off again");
    }

    #[test]
    fn parallel_runs_refuses_a_start_past_it() {
        let s = Store::memory_db().unwrap();
        s.set_runtime_settings(&json!({ "parallel_runs": 2 }))
            .unwrap();
        let a = s.create_thread("a", "claude", None).unwrap();
        s.set_status(a, "running").unwrap();
        assert!(s.run_start_check(never, None).is_ok());
        let b = s.create_thread("b", "claude", None).unwrap();
        s.set_status(b, "running").unwrap();
        let e = s.run_start_check(never, None).unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            ("busy", "2 runs are going; parallel runs is 2.")
        );
    }

    /// #1042: a Pilot's own monthly limit is checked at run start against what its runs spent this month.
    #[test]
    fn a_pilot_over_its_own_monthly_limit_is_refused_and_one_under_it_starts() {
        let s = Store::memory_db().unwrap();
        let t: crate::teammates::Teammate = serde_json::from_value(
            json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "spend_cap_month_usd": 50.0 }),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        let by = |usd: f64| {
            move || {
                Ok(Spend {
                    month_usd: 400.0,
                    pilots: [("atlas".to_string(), usd)].into(),
                    ..Spend::default()
                })
            }
        };
        assert!(s.run_start_check(by(49.99), Some("atlas")).is_ok());
        let e = s.run_start_check(by(50.0), Some("atlas")).unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            (
                "over_cap",
                "Atlas reached its $50.00 a month limit ($50.00 spent)."
            )
        );
        assert!(
            s.run_start_check(never, None).is_ok(),
            "another run is not held to Atlas's limit"
        );
        let e = s
            .run_start_check(|| Err("usage.db is locked".into()), Some("atlas"))
            .unwrap_err();
        assert_eq!(e.code, "spend_unknown");
        assert!(
            e.message
                .ends_with("Remove Atlas's limit in Settings > Pilots to run anyway."),
            "{}",
            e.message
        );
        let old: crate::teammates::Teammate =
            serde_json::from_value(json!({ "id": "old", "name": "Old", "agent": "claude" }))
                .unwrap();
        s.put_teammate(&old).unwrap();
        assert!(
            s.run_start_check(never, Some("old")).is_ok(),
            "an old Pilot with no limit reads none"
        );
    }

    #[test]
    fn a_paused_pilot_does_not_start_and_its_ask_before_adds_to_the_guardrails() {
        let s = Store::memory_db().unwrap();
        let t: crate::teammates::Teammate = serde_json::from_value(
            json!({ "id": "atlas", "name": "Atlas", "agent": "claude", "ask_before": ["merge"] }),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        assert_eq!(
            s.guardrails().unwrap().ask_before,
            Vec::<String>::new(),
            "no guardrail by default"
        );
        s.set_guardrails(vec!["spend".into(), "email".into(), "email".into()])
            .unwrap();
        let l = s.run_start_check(never, Some("atlas")).unwrap();
        assert_eq!(l.ask_before, ["email", "spend", "merge"]);
        assert_eq!(
            (l.timeout_ms, l.retries, l.internet),
            (45 * 60_000, 1, Internet::Approved)
        );
        s.pilots_pause_all(true).unwrap();
        let e = s.run_start_check(never, Some("atlas")).unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            ("conflict", "Atlas is paused.")
        );
        assert!(
            s.run_start_check(never, None).is_ok(),
            "a run that is no pilot's still starts"
        );
        assert_eq!(
            s.run_start_check(never, Some("nobody")).unwrap_err().code,
            "not_found"
        );
        assert_eq!(
            s.set_guardrails(vec!["sms".into()]).unwrap_err().code,
            "invalid"
        );
    }

    #[test]
    fn runtime_settings_change_by_patch_and_refuse_what_they_do_not_know() {
        let mut s = Store::memory_db().unwrap();
        let seen = std::sync::Arc::new(crate::sync::Mutex::new(vec![]));
        let to = seen.clone();
        s.set_change_hook(move |c| to.lock().unwrap().push(c.clone()));
        assert_eq!(s.runtime_settings().unwrap(), RuntimeSettings::default());
        let r = s
            .set_runtime_settings(&json!({ "internet": "none", "run_timeout_min": 30 }))
            .unwrap();
        assert_eq!(
            (r.internet, r.run_timeout_min, r.parallel_runs),
            (Internet::None, 30, 3)
        );
        for bad in [
            json!({ "parallel_runs": 0 }),
            json!({ "retry_failed": 4 }),
            json!({ "internet": "some" }),
            json!({ "mode": "auto" }),
            json!([]),
        ] {
            assert_eq!(
                s.set_runtime_settings(&bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
        assert_eq!(
            s.runtime_settings().unwrap(),
            r,
            "a refusal changes nothing"
        );
        assert_eq!(*seen.lock().unwrap(), [Change::Control]);
    }

    #[test]
    fn the_internet_policy_holds_the_run_in_the_hub() {
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        apply_internet(&hub, "all", Internet::All);
        assert_eq!(hub.run_mode("all"), Mode::Skip);
        apply_internet(&hub, "approved", Internet::Approved);
        assert_eq!(hub.run_mode("approved"), Mode::Auto, "web calls ask");
        hub.set_run_mode("approved", Mode::Skip);
        assert_eq!(hub.run_mode("approved"), Mode::Auto, "and stay asking");
        apply_internet(&hub, "none", Internet::None);
        assert!(hub.is_declining("none"), "what would ask is refused");
        assert_eq!(hub.run_mode("none"), Mode::Auto);
    }

    #[test]
    fn daily_spend_limit_is_enforced_by_spend_cap_and_run_start_check() {
        let s = Store::memory_db().unwrap();
        s.app_settings_set(None, &json!({ "daily_spend_limit": 10.0 }))
            .unwrap();
        let under = s.spend_cap(&spent(12.0, 4.0)).unwrap();
        assert_eq!((under.cap.period, under.state), (CapPeriod::Day, "under"));
        assert!(s.run_start_check(|| spent(12.0, 4.0), None).is_ok());

        let over = s.spend_cap(&spent(12.0, 10.0)).unwrap();
        assert_eq!(over.state, "over");
        let err = s.run_start_check(|| spent(12.0, 10.0), None).unwrap_err();
        assert_eq!(err.code, "over_cap");
        assert!(err.message.contains("a day cap"), "{}", err.message);

        // Even with a higher monthly cap set, daily_spend_limit still blocks when today's spend reaches it.
        s.set_spend_cap(Some(100.0), Some(CapPeriod::Month))
            .unwrap();
        let err = s.run_start_check(|| spent(12.0, 10.5), None).unwrap_err();
        assert_eq!(err.code, "over_cap");
        assert!(err.message.contains("a day cap"), "{}", err.message);
    }
}
