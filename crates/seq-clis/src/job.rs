//! CLI updates as a background job: cached latest versions, `clis://update_available` for unpinned
//! tools, a per-tool policy (`off | notify | auto_when_idle`) and a turn gate over the live run
//! registry. The app owns the thread and the event bus; this module owns the decisions.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The job runs on launch and then every 6 hours.
pub const CHECK_EVERY_MS: i64 = 6 * 3_600_000;
/// A found latest version is trusted for 1 hour.
pub const FOUND_TTL_MS: i64 = 3_600_000;
/// A lookup that found nothing is retried after 1 minute.
pub const MISSING_TTL_MS: i64 = 60_000;

/// What the job does about a newer version of one tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolPolicy {
    /// Never look and never tell.
    Off,
    /// Fire `clis://update_available`; the user decides.
    #[default]
    Notify,
    /// Notify, then update on its own once no turn runs on the tool.
    AutoWhenIdle,
}

/// The app's live run registry, seen from here as the tool of every run in flight.
pub trait RunRegistry {
    /// One entry per live run: the tool (`claude`, `codex`, ...) it uses.
    fn live_runs(&self) -> Vec<String>;
}

/// [`TurnGate`] over a [`RunRegistry`]: an update waits while any run uses the tool.
pub struct RegistryGate<R: RunRegistry>(pub R);

impl<R: RunRegistry> TurnGate for RegistryGate<R> {
    fn busy(&self, tool: &str) -> bool {
        self.running(tool) > 0
    }
    fn running(&self, tool: &str) -> u32 {
        self.0.live_runs().iter().filter(|t| *t == tool).count() as u32
    }
}

/// What the job reports. `name()` is the event channel the app emits it on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", content = "payload", rename_all = "snake_case")]
pub enum CliEvent {
    UpdateAvailable(UpdateCheck),
    UpdateProgress(UpdateProgress),
    Updated(UpdateOutcome),
    UpdateFailed(UpdateOutcome),
    UpdateSkipped(UpdateOutcome),
}

impl CliEvent {
    pub fn name(&self) -> &'static str {
        match self {
            CliEvent::UpdateAvailable(_) => "clis://update_available",
            CliEvent::UpdateProgress(_) => "clis://update_progress",
            CliEvent::Updated(_) => "clis://updated",
            CliEvent::UpdateFailed(_) => "clis://update_failed",
            CliEvent::UpdateSkipped(_) => "clis://update_skipped",
        }
    }
}

/// Where the job looks up latest versions.
pub struct Sources<'a> {
    pub http: &'a dyn Http,
    pub registry: &'a str,
    pub github: &'a str,
}

impl Clis {
    pub fn tool_policy(&self, tool: &str) -> Result<ToolPolicy> {
        let v: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM cli_settings WHERE key=?1",
                [format!("tool_policy:{tool}")],
                |r| r.get(0),
            )
            .optional()?;
        Ok(
            v.and_then(|v| crate::json_from_str(&format!("\"{v}\"")).ok())
                .unwrap_or_default(),
        )
    }

    pub fn set_tool_policy(&self, tool: &str, p: ToolPolicy) -> Result<()> {
        self.set_setting(&format!("tool_policy:{tool}"), &tag(&p))
    }

    fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT value FROM cli_settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO cli_settings VALUES(?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    /// Latest version of `tool` through the `cli_latest` cache: 1 h when found, 1 min when
    /// missing. `now` is Unix ms. `None` when no source knows the tool.
    pub fn latest_cached(&self, src: &Sources, tool: &str, now: i64) -> Result<Option<LatestInfo>> {
        let row: Option<LatestInfo> = self
            .db
            .query_row(
                "SELECT version, source, fetched_at FROM cli_latest WHERE tool=?1",
                [tool],
                |r| {
                    Ok(LatestInfo {
                        tool: tool.into(),
                        version: r.get(0)?,
                        source: r.get(1)?,
                        fetched_at: r.get(2)?,
                    })
                },
            )
            .optional()?;
        if let Some(c) = row {
            let ttl = if c.version.is_empty() {
                MISSING_TTL_MS
            } else {
                FOUND_TTL_MS
            };
            let age = now - c.fetched_at;
            if (0..ttl).contains(&age) {
                return Ok((!c.version.is_empty()).then_some(c));
            }
        }
        let found = latest(src.http, tool, src.registry, src.github).ok();
        let (version, source) = found
            .as_ref()
            .map(|l| (l.version.as_str(), l.source.as_str()))
            .unwrap_or(("", ""));
        self.db.execute(
            "INSERT OR REPLACE INTO cli_latest VALUES(?1, ?2, ?3, ?4)",
            params![tool, version, source, now],
        )?;
        Ok(found.map(|l| LatestInfo {
            fetched_at: now,
            ..l
        }))
    }

    /// The latest version of `tool` the last lookup found, at any age, without asking the network: what the settings
    /// page shows between the background checks. `None` before the first lookup and when it found nothing.
    pub fn latest_known(&self, tool: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT version FROM cli_latest WHERE tool=?1",
                [tool],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .filter(|v| !v.is_empty()))
    }

    /// Whether [`tick`](Self::tick) checks at `now`: no check yet, or the last one is
    /// [`CHECK_EVERY_MS`] old (a deferred pass leaves it unset, so it comes round again).
    pub fn due(&self, now: i64) -> Result<bool> {
        Ok(self.next_due_ms(now)? == 0)
    }

    /// Milliseconds until [`tick`](Self::tick) is due (`0` when due now).
    pub fn next_due_ms(&self, now: i64) -> Result<i64> {
        let Some(last) = self
            .setting("job:last_check")?
            .and_then(|v| v.parse::<i64>().ok())
        else {
            return Ok(0);
        };
        let elapsed = now - last;
        if !(0..CHECK_EVERY_MS).contains(&elapsed) {
            return Ok(0);
        }
        Ok(CHECK_EVERY_MS - elapsed)
    }

    /// One pass of the background job. Runs when it never ran or the last pass was 6 h ago; a pass
    /// that had to defer an `auto_when_idle` update because a turn was running does not count, so
    /// the next call retries. Returns whether a pass ran.
    ///
    /// For each active install whose tool policy is not `off`: take the cached latest version,
    /// fire `update_available` once per (tool, version) when it is newer and the tool is unpinned,
    /// and for `auto_when_idle` run the update when no turn runs on the tool.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &self,
        installs: &[CliInstall],
        src: &Sources,
        gate: &dyn TurnGate,
        run_env: &[(String, String)],
        opt: &UpdateOptions,
        now: i64,
        on: &mut dyn FnMut(CliEvent),
    ) -> Result<bool> {
        if !self.due(now)? {
            return Ok(false);
        }
        let policy = self.policy()?;
        let mut deferred = false;
        for i in installs.iter().filter(|i| i.shadowed_by.is_none()) {
            let mode = self.tool_policy(&i.tool)?;
            if mode == ToolPolicy::Off {
                continue;
            }
            let Some(l) = self.latest_cached(src, &i.tool, now)? else {
                continue;
            };
            let mut inst = i.clone();
            inst.pinned = self.pinned(&i.tool)?;
            let check = decide(&policy, &inst, &l.version);
            if matches!(check.action, CheckAction::None | CheckAction::Pinned) {
                continue;
            }
            let key = format!("job:notified:{}", i.tool);
            if self.setting(&key)?.as_deref() != Some(l.version.as_str()) {
                self.set_setting(&key, &l.version)?;
                on(CliEvent::UpdateAvailable(check.clone()));
            }
            if mode != ToolPolicy::AutoWhenIdle || check.action == CheckAction::Never {
                continue;
            }
            // A pass that was deferred for another tool comes round again within minutes; an
            // installer that already ran for this version in this window is not run again.
            let tried = format!("job:tried:{}", i.tool);
            if let Some((v, at)) = self
                .setting(&tried)?
                .as_deref()
                .and_then(|t| t.split_once('|'))
            {
                let at = at.parse::<i64>().unwrap_or(i64::MIN);
                if v == l.version && (0..CHECK_EVERY_MS).contains(&now.saturating_sub(at)) {
                    continue;
                }
            }
            if gate.busy(&i.tool) {
                deferred = true;
                continue;
            }
            let mut p = plan(&inst, &l.version, vec![]);
            p.running_chats = gate.running(&i.tool);
            let o = self.update_with_progress(&inst, &p, gate, run_env, opt, &mut |e| {
                on(CliEvent::UpdateProgress(e))
            })?;
            if o.status != UpdateStatus::Waiting {
                self.set_setting(&tried, &format!("{}|{now}", l.version))?;
            }
            match o.status {
                UpdateStatus::Updated => on(CliEvent::Updated(o)),
                UpdateStatus::Failed | UpdateStatus::RolledBack => on(CliEvent::UpdateFailed(o)),
                UpdateStatus::Skipped => on(CliEvent::UpdateSkipped(o)),
                UpdateStatus::Waiting => {
                    deferred = true;
                    on(CliEvent::UpdateSkipped(o));
                }
            }
        }
        if !deferred {
            self.set_setting("job:last_check", &now.to_string())?;
        }
        Ok(true)
    }
}

/// Drive [`Clis::tick`] until `stop` is set: `scan` supplies the installs for each pass, `poll`
/// is how often the 6 h / deferred check is looked at. The app runs this on its own thread.
#[allow(clippy::too_many_arguments)]
pub fn run_loop(
    clis: &Clis,
    scan: &dyn Fn() -> Vec<CliInstall>,
    src: &Sources,
    gate: &dyn TurnGate,
    run_env: &[(String, String)],
    opt: &UpdateOptions,
    poll: Duration,
    stop: &AtomicBool,
    on: &mut dyn FnMut(CliEvent),
) -> Result<()> {
    while !stop.load(Ordering::Relaxed) {
        clis.tick(&scan(), src, gate, run_env, opt, now_ms(), on)?;
        let t0 = Instant::now();
        while t0.elapsed() < poll && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20).min(poll));
        }
    }
    Ok(())
}
