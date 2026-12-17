import sys
root = sys.argv[1]
files = {}
def load(p):
    if p not in files:
        files[p] = open(f"{root}/{p}", encoding="utf-8", newline="").read()
    return files[p]
def rep(p, a, b, n=1):
    s = load(p)
    c = s.count(a)
    assert c == n, (p, a[:80], c)
    files[p] = s.replace(a, b)

T = "crates/core/src/teammates.rs"
rep(T, """    /// Epoch ms what a run does last changed (its prompt, access or folder), stamped by [`check_routine_at`]; a value sent
    /// by a caller is ignored. A question a run asked is answered only while this is unchanged ([`may_resume`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
}""", """}""")
rep(T, """/// Whether an answer to a question asked by a run of `r` that started at `run_started` may start `r` again: it is on, and
/// what a run does has not changed since that run started. A routine from before [`Routine::rev`] has no version to
/// compare and counts as unchanged.
pub fn may_resume(r: &Routine, run_started: i64) -> bool {
    r.enabled && r.rev.is_none_or(|rev| rev <= run_started)
}""", """/// The version of what a run of `t`'s routine does: a hash of who runs it and with what access (the Pilot, its agent and
/// computer, its permission, approval words, sandbox, mode and tools) and of the routine's prompt, access, folder and
/// trigger. Its name, its switch and its missed-slot rule are not in it. A run records it when it starts; a value made
/// from content, never a clock, so an edit made earlier on another computer and synced in later moves it all the same.
/// `None` without a routine.
pub fn routine_rev(t: &Teammate) -> Option<String> {
    use sha2::{Digest, Sha256};
    let r = t.routine.as_ref()?;
    let what = serde_json::json!([
        t.id,
        t.agent,
        t.device,
        t.approval,
        t.tools,
        t.pilot.permission,
        t.pilot.ask_before,
        t.pilot.sandbox,
        r.prompt,
        r.access.unwrap_or(Access::Read),
        r.project,
        r.every_minutes,
        r.on,
        r.at.as_ref().map(|a| (&a.time, &a.weekdays, &a.tz)),
    ]);
    let digest = Sha256::digest(what.to_string().as_bytes());
    Some(digest[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether an answer to a question a run of `t`'s routine asked may start the routine again: it is on, and what a run
/// does is what it was when that run started (`asked`, the [`routine_rev`] the run recorded). A run with no recorded
/// version (one an older build started) never may.
pub fn may_resume(t: &Teammate, asked: Option<&str>) -> bool {
    t.routine.as_ref().is_some_and(|r| r.enabled)
        && asked.is_some()
        && routine_rev(t).as_deref() == asked
}""")
rep(T, """    let rev = match prev {
        Some(p) if p.prompt == prompt && p.access == access && p.project == project => p.rev,
        _ => Some(now_ms),
    };
    Ok(Routine {""", """    Ok(Routine {""")
rep(T, """        project,
        rev,
        notice: None,
    })""", """        project,
        notice: None,
    })""")
rep(T, """                rev: v["rev"].as_i64(),""", """                rev: v["rev"].as_str().map(String::from),""")
rep(T, """    pub fn begin_routine_run_for_intent(
        &self,
        key: &str,
        teammate: &str,
        trigger: &str,
    ) -> Result<Option<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        if tx.execute("DELETE FROM app_kv WHERE key=?1", [key])? == 0 {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO routine_runs(teammate, trigger, status, note, started_at, ended_at) VALUES(?1, ?2, 'running', '', ?3, NULL)",
            params![teammate, trigger, now()],
        )?;""", """    pub fn begin_routine_run_for_intent(
        &self,
        key: &str,
        teammate: &str,
        trigger: &str,
        rev: Option<&str>,
    ) -> Result<Option<i64>> {
        let tx = self.conn.unchecked_transaction()?;
        if tx.execute("DELETE FROM app_kv WHERE key=?1", [key])? == 0 {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO routine_runs(teammate, trigger, status, note, started_at, ended_at, rev) VALUES(?1, ?2, 'running', '', ?3, NULL, ?4)",
            params![teammate, trigger, now(), rev],
        )?;""")
rep(T, """    /// Every approved relaunch not started yet""", """    /// Record a run of `teammate`'s routine starting, with the [`routine_rev`] it starts at.
    pub fn start_routine_run(&self, teammate: &str, trigger: &str, rev: Option<&str>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO routine_runs(teammate, trigger, status, note, started_at, ended_at, rev) VALUES(?1, ?2, 'running', '', ?3, NULL, ?4)",
            params![teammate, trigger, now(), rev],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every approved relaunch not started yet""")
rep(T, """    /// When the routine run that thread `thread_id` belongs to started, if it is one.
    pub fn routine_run_started_of_thread(&self, thread_id: i64) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT started_at FROM routine_runs WHERE thread_id=?1 ORDER BY id DESC LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }""", """    /// The [`routine_rev`] the routine run that thread `thread_id` belongs to started at, if it is one and recorded it.
    pub fn routine_run_rev_of_thread(&self, thread_id: i64) -> Option<String> {
        self.conn
            .query_row(
                "SELECT rev FROM routine_runs WHERE thread_id=?1 ORDER BY id DESC LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
    }""")
rep(T, """    /// The routine's [`Routine::rev`] the Allow was given for; a relaunch of a changed routine is refused.
    pub rev: Option<i64>,""", """    /// The [`routine_rev`] of the run whose question was allowed; a relaunch of a changed routine is refused.
    pub rev: Option<String>,""")
rep(T, """pub fn record_resume_intent(tx: &Transaction<'_>, h: &HeldAsk, rev: Option<i64>) -> Result<()> {""",
    """pub fn record_resume_intent(tx: &Transaction<'_>, h: &HeldAsk, rev: Option<&str>) -> Result<()> {""")
rep(T, """.begin_routine_run_for_intent(&intents[0].key, "juniper", "resume")""",
    """.begin_routine_run_for_intent(&intents[0].key, "juniper", "resume", None)""", 2)
rep(T, """    #[test]
    fn a_routines_version_moves_when_what_a_run_does_changes() {
        let first = check_routine_at(None, &timed(at("08:00", &[])), 100).unwrap();
        assert_eq!(first.rev, Some(100));
        let same = check_routine_at(Some(&first), &first, 200).unwrap();
        assert_eq!(same.rev, Some(100), "an unchanged save keeps it");
        let off = Routine {
            enabled: false,
            ..first.clone()
        };
        assert_eq!(
            check_routine_at(Some(&first), &off, 200).unwrap().rev,
            Some(100)
        );
        for changed in [
            Routine {
                prompt: "Evening brief".into(),
                ..first.clone()
            },
            Routine {
                access: Some(Access::Work),
                ..first.clone()
            },
            Routine {
                project: Some("C:/src/other".into()),
                ..first.clone()
            },
        ] {
            assert_eq!(
                check_routine_at(Some(&first), &changed, 300).unwrap().rev,
                Some(300)
            );
        }
        assert!(may_resume(&first, 100));
        assert!(
            !may_resume(&first, 99),
            "changed after the run that asked started"
        );
        assert!(!may_resume(&off, 100), "switched off");
        let legacy = Routine {
            rev: None,
            ..first.clone()
        };
        assert!(may_resume(&legacy, 0));
    }""", """    // Changed contract: a routine's version is a hash of what a run does, not the time it last changed, so an edit made
    // earlier on another computer and synced in later still moves it; a run with no recorded version never resumes.
    #[test]
    fn a_routines_version_moves_when_what_a_run_does_changes() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(check_routine_at(None, &timed(at("08:00", &[])), 100).unwrap());
        let first = routine_rev(&t).unwrap();
        let with = |change: &dyn Fn(&mut Teammate)| {
            let mut u = t.clone();
            change(&mut u);
            routine_rev(&u).unwrap()
        };
        fn r(u: &mut Teammate) -> &mut Routine {
            u.routine.as_mut().unwrap()
        }
        assert_eq!(with(&|_| {}), first, "the same content, the same version");
        for same in [
            with(&|u| r(u).enabled = false),
            with(&|u| r(u).name = Some("Brief".into())),
            with(&|u| r(u).missed = Some(Missed::Skip)),
            with(&|u| r(u).since = Some(999)),
            with(&|u| u.name = "Juniper Two".into()),
        ] {
            assert_eq!(same, first);
        }
        for changed in [
            with(&|u| r(u).prompt = "Evening brief".into()),
            with(&|u| r(u).access = Some(Access::Work)),
            with(&|u| r(u).project = Some("C:/src/other".into())),
            with(&|u| r(u).at.as_mut().unwrap().time = "09:00".into()),
            with(&|u| r(u).at.as_mut().unwrap().tz = Some("Asia/Tokyo".into())),
            with(&|u| {
                r(u).at = None;
                r(u).on = Some("app_start".into());
            }),
            with(&|u| u.pilot.permission = Some(crate::pilots::Permission::ReadOnly)),
            with(&|u| u.agent = "codex".into()),
        ] {
            assert_ne!(changed, first);
        }
        assert!(may_resume(&t, Some(&first)));
        assert!(!may_resume(&t, Some("an earlier version")), "changed");
        assert!(!may_resume(&t, None), "no version recorded");
        let mut off = t.clone();
        r(&mut off).enabled = false;
        assert!(!may_resume(&off, Some(&first)), "switched off");
        assert_eq!(routine_rev(&Teammate { routine: None, ..t.clone() }), None);
        let s = Store::memory_db().unwrap();
        let run = s.start_routine_run("juniper", "every", Some(&first)).unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, thread).unwrap();
        assert_eq!(s.routine_run_rev_of_thread(thread).as_deref(), Some(first.as_str()));
    }""")

F = "crates/core/src/teamfile.rs"
rep(F, """        missed: _,
        rev: _,
        notice: _,""", """        missed: _,
        notice: _,""")
rep(F, """                r.since = None;
                r.rev = None;""", """                r.since = None;""")

S = "crates/core/src/store.rs"
rep(S, """  note TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL, ended_at INTEGER);
CREATE INDEX IF NOT EXISTS routine_runs_teammate""", """  note TEXT NOT NULL DEFAULT '', started_at INTEGER NOT NULL, ended_at INTEGER, rev TEXT);
CREATE INDEX IF NOT EXISTS routine_runs_teammate""")
rep(S, """        // Version 58: a routine with no access only looks.""", """        // Version 58: a routine run records the version of what it does (`teammates::routine_rev`).
        if !has("routine_runs", "rev")? {
            conn.execute_batch("ALTER TABLE routine_runs ADD COLUMN rev TEXT")?;
        }
        // Version 58: a routine with no access only looks.""")
rep(S, """///    only looks too (`access: "read"`), and its row says so (`notice`) until the person saves it.""",
    """///    only looks too (`access: "read"`), and its row says so (`notice`) until the person saves it. A routine run records
///    the version of what it does (`routine_runs.rev`, `teammates::routine_rev`).""")

R = "crates/seq-shell/src/routines.rs"
rep(R, """            let r = t
                .routine
                .as_ref()
                .filter(|r| r.enabled)
                .ok_or(OFF_OR_GONE)?;
            let asked = h
                .thread_id
                .and_then(|thread| s.routine_run_started_of_thread(thread))
                .ok_or(CHANGED_SINCE_ASKED)?;
            if !tm::may_resume(r, asked) {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            Some(t)
        } else {
            None
        };
        let rev = mate
            .as_ref()
            .and_then(|t| t.routine.as_ref())
            .and_then(|r| r.rev);""", """            if !t.routine.as_ref().is_some_and(|r| r.enabled) {
                return Err(OFF_OR_GONE.into());
            }
            // The version of the run that asked: the routine must still be exactly that.
            let asked = h
                .thread_id
                .and_then(|thread| s.routine_run_rev_of_thread(thread));
            if !tm::may_resume(&t, asked.as_deref()) {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            Some((t, asked))
        } else {
            None
        };
        let rev = mate.as_ref().and_then(|(_, rev)| rev.clone());""")
rep(R, """                tm::record_resume_intent(tx, h, rev)?;""", """                tm::record_resume_intent(tx, h, rev.as_deref())?;""")
rep(R, """        let t = mate.expect("validated above");""", """        let (t, _) = mate.expect("validated above");""")
rep(R, """            if saved.rev != r.rev {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            match s
                .begin_routine_run_for_intent(key, id, why)""", """            if !tm::may_resume(&t, saved.rev.as_deref()) {
                return Err(CHANGED_SINCE_ASKED.into());
            }
            match s
                .begin_routine_run_for_intent(key, id, why, rev.as_deref())""")
rep(R, """        Ask::Now | Ask::Planned => s
            .begin_routine_run(id, why, "running", "")""", """        Ask::Now | Ask::Planned => s
            .start_routine_run(id, why, rev.as_deref())""")
rep(R, """    let run = match ask {
        Ask::Resume(key) => {""", """    let rev = tm::routine_rev(&t);
    let run = match ask {
        Ask::Resume(key) => {""")
# the old-question test: record runs with their version, and an intent from an earlier version
rep(R, """            let run = s.begin_routine_run(&t.id, "every", "running", "").unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            let id = s
                .put_held(
                    &format!("a{run}"),""", """            let run = s
                .start_routine_run(&t.id, "every", tm::routine_rev(t).as_deref())
                .unwrap();
            let thread = s.create_thread("Routine", "claude", None).unwrap();
            s.set_routine_thread(run, thread).unwrap();
            let id = s
                .put_held(
                    &format!("a{run}"),""")
rep(R, """                &serde_json::json!({ "teammate": t.id, "rev": 1 }).to_string(),""",
    """                &serde_json::json!({ "teammate": t.id, "rev": "an earlier version" }).to_string(),""")

for p, s in files.items():
    open(f"{root}/{p}", "w", encoding="utf-8", newline="").write(s)
print("ok", list(files))
