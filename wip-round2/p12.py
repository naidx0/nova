import sys
root = sys.argv[1]
mutant = len(sys.argv) > 2 and sys.argv[2] == "mutant"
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

R = "crates/seq-shell/src/routines.rs"
rep(R, """/// How a start was asked for. [`claim`] reads the routine again under the store lock for each.
#[derive(Debug, Clone, Copy)]
enum Ask<'a> {
    /// The person's Run now.
    Now,
    /// A scheduler pass: the routine's slot came, or an event it wakes on.
    Planned,
    /// An approved relaunch, saved under this key.
    Resume(&'a str),
}""", """/// How a start was asked for. [`claim`] reads the routine again under the store lock for each.
#[derive(Debug, Clone)]
enum Ask<'a> {
    /// The person's Run now.
    Now,
    /// A scheduler pass (the routine's slot came, or an event it wakes on), with what the pass saw.
    Planned(Plan),
    /// An approved relaunch, saved under this key.
    Resume(&'a str),
}

/// What a scheduler pass saw of a routine when it decided to start it: the version of what a run does
/// ([`tm::routine_rev`]) and its last start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    rev: Option<String>,
    last: Option<i64>,
}""")
check = "" if mutant else """    // A pass decided on what it saw. An edit (its trigger switched included) or a run started since (Run now, another
    // pass) means that slot is no longer owed as planned: nothing starts, and the next pass decides again.
    if let Ask::Planned(plan) = ask {
        if tm::routine_rev(&t) != plan.rev || s.last_routine_start(id) != plan.last {
            return Ok(None);
        }
    }
"""
rep(R, """    let r = t.routine.clone().filter(|r| r.enabled).ok_or(OFF_OR_GONE)?;
""", """    let r = t.routine.clone().filter(|r| r.enabled).ok_or(OFF_OR_GONE)?;
""" + check)
rep(R, """    why: &str,
    ask: Ask,
) -> Result<Option<(Teammate, tm::Routine, i64)>, String> {""", """    why: &str,
    ask: &Ask,
) -> Result<Option<(Teammate, tm::Routine, i64)>, String> {""")
rep(R, """        Ask::Now | Ask::Planned => s""", """        Ask::Now | Ask::Planned(_) => s""")
rep(R, """        match claim(&s, &t.id, why, ask) {""", """        match claim(&s, &t.id, why, &ask) {""")
rep(R, """                if let Ask::Resume(key) = ask {""", """                if let Ask::Resume(key) = &ask {""")
rep(R, """    let plan: Vec<(Teammate, Wake)> = {""", """    let plan: Vec<(Teammate, Wake, Plan)> = {""")
rep(R, """                let running = s.routine_running(&t.id);
                let w = wake(
                    &t,
                    event,
                    s.last_routine_start(&t.id),
                    now,
                    braked,
                    last_skip,
                    running,
                );
                (t, w)""", """                let running = s.routine_running(&t.id);
                let last = s.last_routine_start(&t.id);
                let w = wake(&t, event, last, now, braked, last_skip, running);
                let p = Plan {
                    rev: tm::routine_rev(&t),
                    last,
                };
                (t, w, p)""")
rep(R, """    for (t, w) in plan {""", """    for (t, w, p) in plan {""")
rep(R, """                let _ = run_with(live, &t, why, Ask::Planned);""", """                let _ = run_with(live, &t, why, Ask::Planned(p));""")
rep(R, """    /// A routine edited on another computer before its run started,""", """    /// A pass plans to start a routine; then a Run now starts and ends, or the routine is switched to wake only on an
    /// event, before the pass claims it. The planned start starts nothing: the slot is not run twice, or run as it was.
    #[test]
    fn a_planned_start_starts_nothing_once_a_run_or_an_edit_came_between() {
        let (_live, store, _dir, _asks) = live_on();
        let t = hourly(tm::Access::Work);
        store.lock().unwrap().put_teammate(&t).unwrap();
        let plan = |t: &Teammate| Plan {
            rev: tm::routine_rev(t),
            last: store.lock().unwrap().last_routine_start(&t.id),
        };
        let p = plan(&t);
        {
            let s = store.lock().unwrap();
            let (_, _, run) = claim(&s, &t.id, "manual", &Ask::Now).unwrap().unwrap();
            s.end_routine_run(run, "done", "").unwrap();
            let planned = claim(&s, &t.id, "every", &Ask::Planned(p)).unwrap();
            assert!(planned.is_none(), "a run came between");
        }
        let p = plan(&t);
        let mut event = t.clone();
        let r = event.routine.as_mut().unwrap();
        r.every_minutes = None;
        r.on = Some("app_start".into());
        store.lock().unwrap().put_teammate(&event).unwrap();
        let s = store.lock().unwrap();
        let planned = claim(&s, &t.id, "every", &Ask::Planned(p)).unwrap();
        assert!(planned.is_none(), "its trigger changed");
        drop(s);
        let p = plan(&event);
        let s = store.lock().unwrap();
        assert!(
            claim(&s, &t.id, "app_start", &Ask::Planned(p)).unwrap().is_some(),
            "a plan that still holds starts it"
        );
        assert_eq!(s.routine_runs(Some(&t.id), 10).unwrap().len(), 2);
    }

    /// A routine edited on another computer before its run started,""")
rep(R, """            let (_, _, run) = claim(&s, &t.id, "every", Ask::Now).unwrap().unwrap();""",
    """            let (_, _, run) = claim(&s, &t.id, "every", &Ask::Now).unwrap().unwrap();""")

for p, s in files.items():
    open(f"{root}/{p}", "w", encoding="utf-8", newline="").write(s)
print("ok", list(files), "mutant" if mutant else "")
