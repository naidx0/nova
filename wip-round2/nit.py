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
if sys.argv[2] == "test": rep(T, """/// Why a question that asks the person to pick or type an answer offers no Allow: a yes carries no answer.""",
    """/// Why a question from an earlier session offers no Allow once its routine is off: a yes would start nothing.
pub const ALLOW_OFF: &str = "This routine is off now, so a yes would start nothing.";
/// Why a question from an earlier session offers no Allow once its routine changed after the run that asked started.
pub const ALLOW_CHANGED: &str = "This routine changed after it asked, so a yes would start nothing.";

/// Why a question that asks the person to pick or type an answer offers no Allow: a yes carries no answer.""")
mode = sys.argv[2]
if mode == "fix": rep(T, """                    Some(t) if t.routine.is_some() => (true, None),""", """                    // Allow is offered only when the answer would start the routine again (`may_resume`).
                    Some(t) if t.routine.is_some() => {
                        let asked = thread_id.and_then(|th| self.routine_run_rev_of_thread(th));
                        if may_resume(&t, asked.as_deref()) {
                            (true, None)
                        } else if t.routine.as_ref().is_some_and(|r| r.enabled) {
                            (false, Some(ALLOW_CHANGED.into()))
                        } else {
                            (false, Some(ALLOW_OFF.into()))
                        }
                    }""")
# changed fixture: the local row Allow still offers is one whose routine is on and unchanged since its run asked
if mode == "test": rep(T, """    #[test]
    fn held_inbox_marks_prior_rows_without_a_local_routine_as_not_allowable() {
        let s = Store::memory_db().unwrap();
        let mut local = validate(&draft("Juniper"), None, &[]).unwrap();
        local.routine = Some(Routine::default());
        s.put_teammate(&local).unwrap();""", """    // Changed fixture: Allow is offered only when it would start the routine again, so the local row's routine is on,
    // and its question comes from a run that recorded the routine's version.
    #[test]
    fn held_inbox_marks_prior_rows_without_a_local_routine_as_not_allowable() {
        let s = Store::memory_db().unwrap();
        let mut local = validate(&draft("Juniper"), None, &[]).unwrap();
        local.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&local).unwrap();
        let run = s
            .start_routine_run("juniper", "every", routine_rev(&local).as_deref())
            .unwrap();
        let local_thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, local_thread).unwrap();""")
if mode == "test": rep(T, """        let local_id = s
            .put_held(
                "c",
                "r3",
                None,
                "juniper",""", """        let local_id = s
            .put_held(
                "c",
                "r3",
                Some(local_thread),
                "juniper",""")
if mode == "test": rep(T, """    #[test]
    fn a_question_that_asks_for_a_choice_cannot_be_allowed_with_a_yes() {""", """    #[test]
    fn an_old_question_offers_no_allow_once_its_routine_is_off_or_changed() {
        let s = Store::memory_db().unwrap();
        let mut t = validate(&draft("Juniper"), None, &[]).unwrap();
        t.routine = Some(timed(at("08:00", &[])));
        s.put_teammate(&t).unwrap();
        let run = s
            .start_routine_run("juniper", "every", routine_rev(&t).as_deref())
            .unwrap();
        let thread = s.create_thread("Routine", "claude", None).unwrap();
        s.set_routine_thread(run, thread).unwrap();
        s.put_held("a1", "r1", Some(thread), "juniper", "Bash", "npm test", &Value::Null, i64::MAX)
            .unwrap();
        s.orphan_held().unwrap();
        let offer = || {
            let item = s.held_pending_page(None, 10).unwrap().items.remove(0);
            (item.can_allow, item.allow_unavailable_reason)
        };
        assert_eq!(offer(), (true, None), "on and unchanged");
        let mut off = t.clone();
        off.routine.as_mut().unwrap().enabled = false;
        s.put_teammate(&off).unwrap();
        assert_eq!(offer(), (false, Some(ALLOW_OFF.into())));
        let mut changed = t.clone();
        changed.routine.as_mut().unwrap().prompt = "Evening brief".into();
        s.put_teammate(&changed).unwrap();
        assert_eq!(offer(), (false, Some(ALLOW_CHANGED.into())));
    }

    #[test]
    fn a_question_that_asks_for_a_choice_cannot_be_allowed_with_a_yes() {""")

for p, s in files.items():
    open(f"{root}/{p}", "w", encoding="utf-8", newline="").write(s)
print("ok", list(files))
