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
rep(T, """/// Whether a run of `r` only looks: everything but an explicit [`Access::Work`] (fail closed).
pub fn only_looks(r: &Routine) -> bool {
    r.access != Some(Access::Work)
}""", """/// Whether a run of `t`'s routine `r` only looks: the narrower of the routine's access and its Pilot's. Everything but
/// an explicit [`Access::Work`] only looks (fail closed), and so does every routine of a Read only Pilot. Each start,
/// the routing to another computer, the save check and the Routines row read this one answer.
pub fn only_looks(t: &Teammate, r: &Routine) -> bool {
    r.access != Some(Access::Work) || t.pilot.permission == Some(crate::pilots::Permission::ReadOnly)
}""")
rep(T, """    #[test]
    fn a_run_waiting_on_a_question_keeps_its_routine_busy_after_a_skip() {""", """    #[test]
    fn a_read_only_pilots_routine_only_looks_whatever_it_was_saved_with() {
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        let work = Routine {
            access: Some(Access::Work),
            ..timed(at("08:00", &[]))
        };
        assert!(!only_looks(&t, &work));
        assert!(only_looks(&t, &Routine::default()), "no access only looks");
        t.pilot.permission = Some(crate::pilots::Permission::ReadOnly);
        assert!(only_looks(&t, &work), "its Pilot is Read only");
    }

    #[test]
    fn a_run_waiting_on_a_question_keeps_its_routine_busy_after_a_skip() {""")
rep(T, "/// What a run may do with nobody watching ([`Access`]); absent reads as [`Access::Read`] ([`only_looks`]).",
    "/// What a run may do with nobody watching ([`Access`]); absent reads as [`Access::Read`]. A Read only Pilot's routine\n    /// only looks whatever this says ([`only_looks`]).")

R = "crates/seq-shell/src/routines.rs"
rep(R, """fn run_mate(t: &Teammate) -> Teammate {
    let mut t = t.clone();
    if t.routine.as_ref().is_some_and(tm::only_looks) {""", """fn run_mate(t: &Teammate) -> Teammate {
    let mut t = t.clone();
    if t.routine.as_ref().is_some_and(|r| tm::only_looks(&t, r)) {""")
rep(R, """    if tm::only_looks(&r) && t.device.is_some() {""", """    if tm::only_looks(&t, &r) && t.device.is_some() {""")
rep(R, """    let read_only = tm::only_looks(&r);""", """    let read_only = tm::only_looks(t, &r);""")
rep(R, """/// Send a run of `t`'s routine to the linked computer `key` the router picked, as `parent`'s side thread there.
fn on_computer(
    live: &Arc<Live>,
    parent: i64,
    t: &Teammate,
    key: &str,
    prompt: &str,
) -> Result<i64, String> {
    let d = crate::peers::devices::device_pilot(
        &live.store.lock().unwrap_or_else(|e| e.into_inner()),
        key,
    )
    .ok_or("That computer is unlinked.")?;
    let (tid, _) =
        crate::peers::commands::ask_device(live, parent, &d, prompt, crate::pilot_run_mode(t))?;
    Ok(tid)
}""", """/// Send a run of `t`'s routine to the linked computer `key` the router picked, as `parent`'s side thread there. It goes
/// as its own Pilot, as a chat's delegation placed there does (`ask_pilot_on`), so the Pilot's restrictions go with it,
/// and one the wire cannot carry (Read only, custom approval words) refuses the send.
fn on_computer(
    live: &Arc<Live>,
    parent: i64,
    t: &Teammate,
    key: &str,
    prompt: &str,
) -> Result<i64, String> {
    let device = crate::peers::devices::placement(
        &live.store.lock().unwrap_or_else(|e| e.into_inner()),
        key,
    )
    .ok_or("That computer is unlinked.")?;
    let mode = crate::pilot_run_mode(t);
    let (tid, _) =
        crate::peers::commands::ask_pilot_on(live, parent, &device, t, prompt, mode, None, None)?;
    Ok(tid)
}""")

M = "crates/seq-shell/src/teammates.rs"
rep(M, """            if routine.as_ref().is_some_and(tm::only_looks) && t.device.is_some() {""",
    """            if routine.as_ref().is_some_and(|r| tm::only_looks(&t, r)) && t.device.is_some() {""")
rep(M, """        for t in s.teammates_in_workspace(workspace.as_deref()).map_err(e)? {
            let Some(routine) = t.routine else { continue };""", """        for t in s.teammates_in_workspace(workspace.as_deref()).map_err(e)? {
            let looks = t.routine.as_ref().is_some_and(|r| tm::only_looks(&t, r));
            let pilot_reads_only =
                t.pilot.permission == Some(sequence_core::pilots::Permission::ReadOnly);
            let Some(routine) = t.routine else { continue };""")
rep(M, """                needs_you: asks.iter().find(|a| a.teammate == t.id).cloned(),
                id: t.id,""", """                needs_you: asks.iter().find(|a| a.teammate == t.id).cloned(),
                looks,
                pilot_reads_only,
                id: t.id,""")
rep(M, """    /// The oldest question one of its runs waits on ("needs you").
    pub needs_you: Option<tm::HeldAskSummary>,
}""", """    /// The oldest question one of its runs waits on ("needs you").
    pub needs_you: Option<tm::HeldAskSummary>,
    /// What a run may really do: true when it only looks, by its own access or because its Pilot is Read only
    /// ([`tm::only_looks`]).
    pub looks: bool,
    /// Its Pilot is Read only, so the routine cannot make changes whatever it was saved with.
    pub pilot_reads_only: bool,
}""")
rep(M, """    /// A Pilot on another computer cannot take a routine that only looks:""", """    /// A row says what a run may really do: a routine saved to make changes only looks once its Pilot is Read only.
    #[test]
    fn a_read_only_pilots_routine_row_says_it_only_looks() {
        let api = api();
        let routine = |access| Routine {
            prompt: "Check CI".into(),
            enabled: true,
            every_minutes: Some(30),
            access: Some(access),
            ..Default::default()
        };
        let row = |api: &Api| {
            let rows = api
                .routines_overview_at(None, 0, &jiff::tz::TimeZone::UTC)
                .unwrap();
            (rows[0].looks, rows[0].pilot_reads_only)
        };
        let mut t = pilot(
            &api.store.lock().unwrap(),
            "atlas",
            "Atlas",
            Some(routine(tm::Access::Read)),
        );
        assert_eq!(row(&api), (true, false));
        t.routine = Some(routine(tm::Access::Work));
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        assert_eq!(row(&api), (false, false));
        t.pilot.permission = Some(sequence_core::pilots::Permission::ReadOnly);
        api.store.lock().unwrap().put_teammate(&t).unwrap();
        assert_eq!(row(&api), (true, true));
    }

    /// A Pilot on another computer cannot take a routine that only looks:""")

for p, s in files.items():
    open(f"{root}/{p}", "w", encoding="utf-8", newline="").write(s)
print("ok", list(files))
