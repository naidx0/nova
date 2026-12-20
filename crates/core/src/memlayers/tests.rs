use super::*;
use serde_json::json;

fn p(id: &str) -> Who {
    Who::Person(id.into())
}
fn texts(r: &Recall) -> Vec<String> {
    r.picked.iter().map(|p| p.entry.text.clone()).collect()
}
fn opts() -> MemOpts {
    MemOpts::default()
}

/// Two workspaces Ann belongs to (w1, w2) and one she does not (w3, Bob's).
fn setup() -> (Store, String, String, String) {
    let s = Store::memory_db().unwrap();
    let w1 = s.create_workspace("Acme", "ann").unwrap().id;
    let w2 = s.create_workspace("Home", "ann").unwrap().id;
    let w3 = s.create_workspace("Bobs", "bob").unwrap().id;
    s.conn
        .execute(
            "INSERT INTO project_members(project,member_id,name,role,joined_at) VALUES(?1,'bob','bob','member',0)",
            [crate::workspaces::member_key(&w1)],
        )
        .unwrap();
    (s, w1, w2, w3)
}

#[test]
fn a_persons_memory_is_read_in_every_workspace_they_belong_to_and_by_nobody_else() {
    let (s, w1, w2, w3) = setup();
    s.mem_remember(
        &p("ann"),
        &Place::workspace(&w1),
        Layer::Person,
        "Ann prefers short replies",
        &opts(),
    )
    .unwrap();
    for ws in [&w1, &w2] {
        let r = s
            .mem_recall(&p("ann"), &Place::workspace(ws), "", 1000)
            .unwrap();
        assert_eq!(texts(&r), ["Ann prefers short replies"], "in {ws}");
        assert!(r.picked[0].why.starts_with("person layer"));
    }
    // With no workspace at all, still hers.
    assert_eq!(
        texts(
            &s.mem_recall(&p("ann"), &Place::default(), "", 1000)
                .unwrap()
        )
        .len(),
        1
    );
    // Bob shares w1 with her but never reads her person layer.
    assert!(texts(
        &s.mem_recall(&p("bob"), &Place::workspace(&w1), "", 1000)
            .unwrap()
    )
    .is_empty());
    // A workspace she is not a member of is refused, not quietly empty.
    assert!(s
        .mem_recall(&p("ann"), &Place::workspace(&w3), "", 1000)
        .is_err());
}

#[test]
fn workspace_memory_is_shared_by_its_members_and_stays_in_that_workspace() {
    let (s, w1, w2, _) = setup();
    s.mem_remember(
        &p("ann"),
        &Place::workspace(&w1),
        Layer::Workspace,
        "Acme deploys on Fridays",
        &opts(),
    )
    .unwrap();
    assert_eq!(
        texts(
            &s.mem_recall(&p("bob"), &Place::workspace(&w1), "", 1000)
                .unwrap()
        ),
        ["Acme deploys on Fridays"]
    );
    assert!(texts(
        &s.mem_recall(&p("ann"), &Place::workspace(&w2), "", 1000)
            .unwrap()
    )
    .is_empty());
}

#[test]
fn a_teammates_memory_never_leaves_its_workspace() {
    let (s, w1, w2, _) = setup();
    let mate = Who::Teammate("scout".into());
    let other = Who::Teammate("critic".into());
    s.mem_set_home(&mate, Some(&w1)).unwrap();
    s.mem_set_home(&other, Some(&w1)).unwrap();
    assert!(
        s.mem_set_home(&mate, None).is_err(),
        "a teammate always has a home"
    );
    s.mem_remember(
        &mate,
        &Place::chat(&w1, 7),
        Layer::Chat,
        "Scout found the flaky test",
        &opts(),
    )
    .unwrap();
    s.mem_remember(
        &mate,
        &Place::workspace(&w1),
        Layer::Workspace,
        "Scout uses the staging key",
        &opts(),
    )
    .unwrap();
    // At home, in that chat, it reads both.
    let home = s.mem_recall(&mate, &Place::chat(&w1, 7), "", 1000).unwrap();
    assert_eq!(home.picked.len(), 2);
    // Elsewhere it reads nothing and may write nothing.
    assert!(s
        .mem_recall(&mate, &Place::workspace(&w2), "", 1000)
        .is_err());
    assert!(s
        .mem_remember(
            &mate,
            &Place::workspace(&w2),
            Layer::Workspace,
            "leak",
            &opts()
        )
        .is_err());
    assert!(s
        .mem_remember(&mate, &Place::default(), Layer::Person, "leak", &opts())
        .is_err());
    // Nobody else reads it: not another teammate of the same workspace, not a person in either workspace.
    assert!(texts(
        &s.mem_recall(&other, &Place::chat(&w1, 7), "", 1000)
            .unwrap()
    )
    .is_empty());
    for ws in [&w1, &w2] {
        let r = s
            .mem_recall(&p("ann"), &Place::chat(ws, 7), "", 1000)
            .unwrap();
        assert!(
            texts(&r).iter().all(|t| !t.starts_with("Scout")),
            "leaked into {ws}"
        );
    }
}

#[test]
fn a_workspace_bot_runs_only_in_its_workspace_and_a_cross_workspace_bot_keeps_one_memory_everywhere(
) {
    let (s, w1, w2, _) = setup();
    let local = Who::Bot("pr-watch".into());
    let cross = Who::Bot("inbox".into());
    assert!(
        s.mem_recall(&local, &Place::default(), "", 1000).is_err(),
        "an unregistered bot reads nothing"
    );
    s.mem_set_home(&local, Some(&w1)).unwrap();
    s.mem_set_home(&cross, None).unwrap();
    s.mem_remember(
        &local,
        &Place::workspace(&w1),
        Layer::Bot,
        "PR 12 merged at 10:00",
        &opts(),
    )
    .unwrap();
    assert!(s
        .mem_remember(&local, &Place::workspace(&w2), Layer::Bot, "x", &opts())
        .is_err());
    assert!(s
        .mem_recall(&local, &Place::workspace(&w2), "", 1000)
        .is_err());
    assert_eq!(
        texts(
            &s.mem_recall(&local, &Place::workspace(&w1), "", 1000)
                .unwrap()
        ),
        ["PR 12 merged at 10:00"]
    );

    s.mem_remember(
        &cross,
        &Place::workspace(&w1),
        Layer::Bot,
        "Ann's flight is Tuesday",
        &opts(),
    )
    .unwrap();
    for place in [
        Place::workspace(&w1),
        Place::workspace(&w2),
        Place::default(),
    ] {
        assert_eq!(
            texts(&s.mem_recall(&cross, &place, "", 1000).unwrap()),
            ["Ann's flight is Tuesday"]
        );
    }
    // Bots never read each other.
    assert!(texts(
        &s.mem_recall(&local, &Place::workspace(&w1), "flight", 1000)
            .unwrap()
    )
    .iter()
    .all(|t| !t.contains("flight")));
    // A bot writes only its own layer.
    assert!(s
        .mem_remember(
            &cross,
            &Place::workspace(&w1),
            Layer::Workspace,
            "x",
            &opts()
        )
        .is_err());
}

#[test]
fn a_bot_never_sees_work_chat_memory_unless_granted() {
    let (s, w1, _, _) = setup();
    let bot = Who::Bot("helper".into());
    s.mem_set_home(&bot, None).unwrap();
    s.mem_remember(
        &p("ann"),
        &Place::chat(&w1, 42),
        Layer::Chat,
        "The release branch is rc-3",
        &opts(),
    )
    .unwrap();
    s.mem_remember(
        &p("ann"),
        &Place::default(),
        Layer::Person,
        "Ann is vegetarian",
        &opts(),
    )
    .unwrap();
    let seen = |s: &Store| texts(&s.mem_recall(&bot, &Place::chat(&w1, 42), "", 1000).unwrap());
    assert!(seen(&s).is_empty(), "no grant, no work memory");
    s.mem_grant("ann", "helper", &Place::chat(&w1, 42), Layer::Chat)
        .unwrap();
    assert_eq!(seen(&s), ["The release branch is rc-3"]);
    // Bob cannot grant Ann's person layer; Ann can.
    assert!(s
        .mem_grant("bob", "helper", &Place::default(), Layer::Person)
        .is_ok());
    assert_eq!(
        seen(&s),
        ["The release branch is rc-3"],
        "Bob's grant is of Bob's layer"
    );
    s.mem_grant("ann", "helper", &Place::default(), Layer::Person)
        .unwrap();
    assert_eq!(seen(&s).len(), 2);
    assert!(s
        .mem_revoke("ann", "helper", &Place::chat(&w1, 42), Layer::Chat)
        .unwrap());
    assert_eq!(seen(&s), ["Ann is vegetarian"]);
}

#[test]
fn weighted_recall_uses_break_equal_relevance_ties() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let mut ids = vec![];
    for text in [
        "alpha old",
        "alpha newer",
        "alpha same",
        "alpha used",
        "alpha beta",
        "pinned",
    ] {
        let options = MemOpts {
            pinned: text == "pinned",
            ..opts()
        };
        ids.push(
            s.mem_remember(&ann, &at, Layer::Workspace, text, &options)
                .unwrap()
                .id,
        );
    }
    for (id, uses, updated) in [
        (ids[0], 1, 1),
        (ids[1], 1, 2),
        (ids[2], 1, 2),
        (ids[3], 5, 0),
        (ids[4], 0, 0),
        (ids[5], 0, 0),
    ] {
        s.conn
            .execute(
                "UPDATE mem_entries SET uses=?2, updated_at=?3 WHERE id=?1",
                params![id, uses, updated],
            )
            .unwrap();
    }
    let r = s.mem_recall(&ann, &at, "alpha beta", 1000).unwrap();
    // Changed contract (MEMORY-SYNC S1, R4 and R5): use counts no longer rank; the recall ranks as the chat notes do.
    // "alpha" is in five of six entries, so it weighs next to nothing and an entry that matched only it falls under
    // MATCH_FLOOR: "alpha beta" is the one match, and the rest fill the recent places newest first, the much used
    // "alpha used" (the oldest) last. It used to come third, on its uses.
    assert_eq!(
        r.picked.iter().map(|p| p.entry.id).collect::<Vec<_>>(),
        [ids[5], ids[4], ids[2], ids[1], ids[0], ids[3]]
    );
}

#[test]
fn a_correction_outranks_a_more_used_note_of_equal_relevance() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let used = s
        .mem_remember(&ann, &at, Layer::Workspace, "alpha runs on db1", &opts())
        .unwrap();
    s.conn
        .execute("UPDATE mem_entries SET uses=50 WHERE id=?1", [used.id])
        .unwrap();
    let old = s
        .mem_remember(&ann, &at, Layer::Workspace, "alpha runs on db0", &opts())
        .unwrap();
    let fix = s
        .mem_supersede(&ann, &at, old.id, "alpha runs on db2")
        .unwrap();
    // Room for one note: the correction takes it, however often the other was used.
    let cost = crate::context::estimate_tokens(&fix.text) + 4;
    let r = s.mem_recall(&ann, &at, "alpha", cost).unwrap();
    assert_eq!(
        r.picked.iter().map(|p| p.entry.id).collect::<Vec<_>>(),
        [fix.id]
    );
    assert!(r.skipped.contains(&Skip {
        id: used.id,
        reason: "over budget".into()
    }));
}

#[test]
fn the_unmatched_fill_stays_newest_first_however_used_the_older_notes_are() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let mut used = vec![];
    // One more than the recent places: the oldest is left out (see the changed contract below).
    for i in 0..=RECENT_MAX {
        let e = s
            .mem_remember(
                &ann,
                &at,
                Layer::Workspace,
                &format!("used note {i}"),
                &opts(),
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE mem_entries SET uses=50, updated_at=1 WHERE id=?1",
                [e.id],
            )
            .unwrap();
        used.push(e.id);
    }
    let old = s
        .mem_remember(&ann, &at, Layer::Workspace, "kept for thirty days", &opts())
        .unwrap();
    let fix = s
        .mem_supersede(&ann, &at, old.id, "raised to ninety days")
        .unwrap();
    // Changed contract (MEMORY-SYNC S1): "kept" matches the note the correction replaced, so the correction is ranked
    // through it (it was a recent pick, the query matching no live note). The recent places still go newest first to
    // the rest, however used: five of the six used notes, the oldest left out.
    let r = s
        .mem_recall(&ann, &at, "how long are logs kept", 100_000)
        .unwrap();
    assert_eq!(r.picked[0].entry.id, fix.id);
    assert_eq!(
        r.picked[0].why,
        "workspace layer; matched the note it replaces"
    );
    assert_eq!(r.picked.len(), RECENT_MAX + 1);
    assert_eq!(
        r.picked[1..].iter().map(|p| p.entry.id).collect::<Vec<_>>(),
        used[1..].iter().rev().copied().collect::<Vec<_>>()
    );
    assert!(r.skipped.contains(&Skip {
        id: used[0],
        reason: "not related".into()
    }));
}

#[test]
fn weighted_recall_counts_only_picked_and_preserves_unreviewed_cap() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    let trusted = s
        .mem_remember(&bot, &Place::default(), Layer::Bot, "note trusted", &opts())
        .unwrap();
    let mut ids = vec![];
    for i in 0..=UNREVIEWED_MAX {
        let n = run_note(&s, &bot, &format!("note {i}"));
        ids.push(n.id);
        let uses = if i == 0 {
            100
        } else if i == 1 {
            10
        } else {
            0
        };
        s.conn
            .execute(
                "UPDATE mem_entries SET uses=?2, updated_at=?3 WHERE id=?1",
                params![n.id, uses, i as i64],
            )
            .unwrap();
    }
    let r = s
        .mem_recall(&bot, &Place::default(), "note", 100_000)
        .unwrap();
    assert_eq!(r.picked[0].entry.id, trusted.id);
    // Changed contract (MEMORY-SYNC S1, R5): uses no longer rank, so the newest unreviewed note leads them (it was the
    // most used one left under the cap, ids[1]).
    assert_eq!(r.picked[1].entry.id, ids[UNREVIEWED_MAX]);
    assert_eq!(r.picked.len(), UNREVIEWED_MAX + 1);
    assert!(r.skipped.contains(&Skip {
        id: ids[0],
        reason: "unverified over cap".into()
    }));
    assert_eq!(s.mem_entry(ids[0]).unwrap().unwrap().uses, 100);
    assert_eq!(s.mem_entry(ids[1]).unwrap().unwrap().uses, 11);
    assert_eq!(s.mem_entry(trusted.id).unwrap().unwrap().uses, 1);
    let cost = crate::context::estimate_tokens(&trusted.text) + 4;
    let tight = s.mem_recall(&bot, &Place::default(), "note", cost).unwrap();
    assert_eq!(tight.picked.len(), 1);
    assert!(tight.skipped.contains(&Skip {
        id: ids[1],
        reason: "over budget".into()
    }));
    assert_eq!(s.mem_entry(ids[1]).unwrap().unwrap().uses, 11);
    assert_eq!(s.mem_entry(trusted.id).unwrap().unwrap().uses, 2);
}

#[test]
fn recall_is_deterministic_budgeted_and_explains_itself() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let pin = MemOpts {
        pinned: true,
        ..opts()
    };
    s.mem_remember(
        &ann,
        &at,
        Layer::Workspace,
        "Always run the gate before merging",
        &pin,
    )
    .unwrap();
    s.mem_remember(
        &ann,
        &at,
        Layer::Workspace,
        "Staging deploys need the VPN",
        &opts(),
    )
    .unwrap();
    let stale = MemOpts {
        valid_until: Some(1),
        ..opts()
    };
    let old = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "Staging is on host alpha",
            &stale,
        )
        .unwrap();
    for i in 0..8 {
        s.mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            &format!("Unrelated note number {i}"),
            &opts(),
        )
        .unwrap();
    }
    let a = s
        .mem_recall(&ann, &at, "how do staging deploys work?", 1000)
        .unwrap();
    let b = s
        .mem_recall(&ann, &at, "how do staging deploys work?", 1000)
        .unwrap();
    assert_eq!(texts(&a), texts(&b), "same store and query, same picks");
    assert_eq!(texts(&a)[0], "Always run the gate before merging");
    assert_eq!(a.picked[0].why, "workspace layer; pinned");
    assert_eq!(texts(&a)[1], "Staging deploys need the VPN");
    assert!(
        a.picked[1].why.contains("matched deploys, staging"),
        "{}",
        a.picked[1].why
    );
    assert!(a.skipped.contains(&Skip {
        id: old.id,
        reason: "stale".into()
    }));
    assert_eq!(
        a.picked.len(),
        2 + RECENT_MAX,
        "only a few unrelated ones ride along"
    );
    assert_eq!(
        a.skipped
            .iter()
            .filter(|s| s.reason == "not related")
            .count(),
        8 - RECENT_MAX
    );
    // A small budget keeps the pinned one and reports the rest as over budget.
    let tight = s.mem_recall(&ann, &at, "staging", 14).unwrap();
    assert_eq!(texts(&tight), ["Always run the gate before merging"]);
    assert!(tight.skipped.iter().any(|s| s.reason == "over budget"));
    // Writing the same text again is the same entry, not a duplicate.
    let again = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "staging deploys need the  VPN",
            &opts(),
        )
        .unwrap();
    assert_eq!(again.id, a.picked[1].entry.id);
}

#[test]
fn secrets_are_redacted_before_they_are_stored() {
    let (s, w1, _, _) = setup();
    let e = s
        .mem_remember(
            &p("ann"),
            &Place::workspace(&w1),
            Layer::Person,
            "my key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
            &opts(),
        )
        .unwrap();
    assert!(!e.text.contains("abcdefghijklmnop"), "{}", e.text);
}

// ---- Slice 2: durability ----

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("seq-mem-{tag}-{}-{}", std::process::id(), now()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn edits_forgets_and_corrections_keep_every_earlier_state() {
    let (s, w1, w2, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let e = s
        .mem_remember(&ann, &at, Layer::Workspace, "Deploys on Friday", &opts())
        .unwrap();
    s.mem_edit(&ann, &at, e.id, "Deploys on Thursday").unwrap();
    let e2 = s.mem_edit(&ann, &at, e.id, "Deploys on Wednesday").unwrap();
    assert_eq!(e2.version, 3);
    let h = s.mem_history(e.id).unwrap();
    let states: Vec<(i64, &str, &str)> = h
        .iter()
        .map(|h| (h.version, h.op.as_str(), h.text.as_str()))
        .collect();
    assert_eq!(
        states,
        [
            (1, "create", "Deploys on Friday"),
            (2, "edit", "Deploys on Thursday"),
            (3, "edit", "Deploys on Wednesday")
        ]
    );
    // Forget hides it from recall but keeps it; restore brings it back.
    s.mem_forget(&ann, &at, e.id).unwrap();
    assert!(texts(&s.mem_recall(&ann, &at, "", 1000).unwrap()).is_empty());
    assert!(s.mem_entry(e.id).unwrap().unwrap().deleted_at.is_some());
    assert!(
        s.mem_edit(&ann, &at, e.id, "x").is_err(),
        "restore before editing"
    );
    s.mem_restore(&ann, &at, e.id).unwrap();
    assert_eq!(
        texts(&s.mem_recall(&ann, &at, "", 1000).unwrap()),
        ["Deploys on Wednesday"]
    );
    // A correction supersedes: the old entry stays, is never recalled, and the trace says why.
    let fixed = s
        .mem_supersede(&ann, &at, e.id, "Deploys on Tuesday")
        .unwrap();
    let r = s.mem_recall(&ann, &at, "", 1000).unwrap();
    assert_eq!(texts(&r), ["Deploys on Tuesday"]);
    assert!(r.skipped.contains(&Skip {
        id: e.id,
        reason: "superseded".into()
    }));
    assert_eq!(
        s.mem_entry(e.id).unwrap().unwrap().superseded_by,
        Some(fixed.id)
    );
    let ops: Vec<String> = s
        .mem_history(e.id)
        .unwrap()
        .into_iter()
        .map(|h| h.op)
        .collect();
    assert_eq!(
        ops,
        ["create", "edit", "edit", "delete", "restore", "supersede"]
    );
    // Only someone who may read it (or manage its owner) changes it.
    assert!(s
        .mem_forget(&p("bob"), &Place::default(), fixed.id)
        .is_err());
    assert!(s
        .mem_forget(&ann, &Place::workspace(&w2), fixed.id)
        .is_err());
}

#[test]
fn forgotten_memories_purge_after_retention_and_recent_ones_restore() {
    let (s, _, _, _) = setup();
    let ann = p("ann");
    let old = s
        .mem_remember(
            &ann,
            &Place::default(),
            Layer::Person,
            "old secret",
            &opts(),
        )
        .unwrap();
    let recent = s
        .mem_remember(
            &ann,
            &Place::default(),
            Layer::Person,
            "recent secret",
            &opts(),
        )
        .unwrap();
    let live = s
        .mem_remember(
            &ann,
            &Place::default(),
            Layer::Person,
            "live secret",
            &opts(),
        )
        .unwrap();
    s.mem_forget(&ann, &Place::default(), old.id).unwrap();
    s.mem_forget(&ann, &Place::default(), recent.id).unwrap();
    s.conn
        .execute(
            "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1",
            rusqlite::params![old.id, 100_000_i64],
        )
        .unwrap();
    s.conn
        .execute(
            "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1",
            rusqlite::params![recent.id, 100_000 + 2 * 86_400_000],
        )
        .unwrap();
    assert_eq!(s.mem_purge_forgotten(100_000 + 29 * 86_400_000).unwrap(), 0);
    assert_eq!(s.mem_purge_forgotten(100_000 + 31 * 86_400_000).unwrap(), 1);
    assert!(s.mem_entry(old.id).unwrap().is_none());
    let old_history = s.mem_history(old.id).unwrap();
    assert!(old_history.iter().all(|h| h.text.is_empty()));
    assert!(old_history
        .iter()
        .any(|h| h.op == "purged" && h.text.is_empty()));
    assert!(s
        .mem_entry(recent.id)
        .unwrap()
        .unwrap()
        .deleted_at
        .is_some());
    s.mem_restore(&ann, &Place::default(), recent.id).unwrap();
    assert!(s.mem_entry(live.id).unwrap().unwrap().deleted_at.is_none());
}

/// The purge a write runs reads the store's own clock (milliseconds, as `mem_forget` stamps `deleted_at`): a note
/// forgotten an hour ago can still be restored, one forgotten 31 days ago is gone. Notes are found by uid: a purged
/// row's id can be given to the next note.
#[test]
fn a_write_purges_only_notes_forgotten_past_the_thirty_day_window() {
    let (s, _, _, _) = setup();
    let ann = p("ann");
    let note = |t: &str| {
        s.mem_remember(&ann, &Place::default(), Layer::Person, t, &opts())
            .unwrap()
    };
    let (hour, month) = (note("forgotten an hour ago"), note("forgotten a month ago"));
    for e in [&hour, &month] {
        s.mem_forget(&ann, &Place::default(), e.id).unwrap();
    }
    let now = crate::store::now();
    for (e, ago_ms) in [(&hour, 3_600_000_i64), (&month, 31 * 86_400_000)] {
        s.conn
            .execute(
                "UPDATE mem_entries SET deleted_at=?2 WHERE id=?1",
                rusqlite::params![e.id, now - ago_ms],
            )
            .unwrap();
    }
    note("a new note: the write purges first");
    let kept = s.mem_by_uid(&hour.uid).unwrap();
    assert_eq!(
        kept.as_ref().map(|e| e.text.as_str()),
        Some("forgotten an hour ago"),
        "an hour is inside the 30 days"
    );
    assert!(
        s.mem_by_uid(&month.uid).unwrap().is_none(),
        "31 days is past them"
    );
    s.mem_restore(&ann, &Place::default(), kept.unwrap().id)
        .unwrap();
}

#[test]
fn export_then_import_round_trips_and_never_overwrites() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let bot = Who::Bot("helper".into());
    s.mem_set_home(&bot, None).unwrap();
    let a = s
        .mem_remember(
            &ann,
            &Place::workspace(&w1),
            Layer::Workspace,
            "Acme uses pnpm",
            &opts(),
        )
        .unwrap();
    s.mem_remember(
        &ann,
        &Place::default(),
        Layer::Person,
        "Ann likes tea",
        &opts(),
    )
    .unwrap();
    s.mem_remember(
        &bot,
        &Place::default(),
        Layer::Bot,
        "Checked 3 PRs",
        &opts(),
    )
    .unwrap();
    s.mem_edit(&ann, &Place::workspace(&w1), a.id, "Acme uses pnpm 9")
        .unwrap();
    let gone = s
        .mem_remember(
            &ann,
            &Place::default(),
            Layer::Person,
            "old phone number",
            &opts(),
        )
        .unwrap();
    s.mem_forget(&ann, &Place::default(), gone.id).unwrap();
    s.mem_grant("ann", "helper", &Place::default(), Layer::Person)
        .unwrap();
    let x = s.mem_export().unwrap();
    let json = crate::json_to_string(&x).unwrap();
    let back: MemExport = crate::json_from_str(&json).unwrap();

    let t = Store::memory_db().unwrap();
    let first = t.mem_import(&back).unwrap();
    assert_eq!(first.added, x.entries.len());
    assert_eq!(
        t.mem_export().unwrap(),
        x,
        "a fresh store holds exactly the export"
    );
    let again = t.mem_import(&back).unwrap();
    assert_eq!(
        (again.added, again.renumbered, again.skipped),
        (0, 0, x.entries.len())
    );
    assert_eq!(t.mem_export().unwrap(), x, "importing twice adds nothing");

    // A store with its own entry under id 1 keeps it, and the imported one gets a new id with its history.
    let u = Store::memory_db().unwrap();
    u.mem_remember(
        &p("zed"),
        &Place::default(),
        Layer::Person,
        "Zed keeps this",
        &opts(),
    )
    .unwrap();
    let rep = u.mem_import(&back).unwrap();
    assert!(rep.renumbered >= 1);
    assert_eq!(u.mem_entry(1).unwrap().unwrap().text, "Zed keeps this");
    let moved = u
        .mem_owned(&ann)
        .unwrap()
        .into_iter()
        .find(|e| e.text == "Acme uses pnpm 9")
        .unwrap();
    assert_eq!(u.mem_history(moved.id).unwrap().len(), 2);
}

#[test]
fn usage_is_reported_and_the_cap_refuses_new_writes_without_removing_any() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    s.mem_set_cap(1024).unwrap();
    let mut kept = 0;
    let err = loop {
        let text = format!("note {kept} {}", "x".repeat(60));
        match s.mem_remember(
            &ann,
            &Place::workspace(&w1),
            Layer::Workspace,
            &text,
            &opts(),
        ) {
            Ok(_) => kept += 1,
            Err(e) => break e,
        }
        assert!(kept < 100, "the cap never stopped a write");
    };
    assert!(err.starts_with("Memory is full:"), "{err}");
    let u = s.mem_usage().unwrap();
    assert_eq!(u.live, kept);
    assert_eq!(u.history, kept);
    assert!(u.text_bytes > 0 && u.text_bytes <= u.cap_bytes && u.db_bytes > 0);
    assert!(s.mem_set_cap(10).is_err());
}

#[test]
fn a_backup_is_a_complete_copy_renamed_into_place() {
    let dir = tmp_dir("backup");
    let s = Store::open(dir.join("live.db")).unwrap();
    s.mem_remember(
        &p("ann"),
        &Place::default(),
        Layer::Person,
        "backed up note",
        &opts(),
    )
    .unwrap();
    let dest = dir.join("memory-backup.db");
    std::fs::write(&dest, b"an older backup").unwrap();
    assert!(s.mem_backup(&dest).unwrap() > 0);
    assert!(!dest.with_extension("tmp").exists());
    let b = Store::open(&dest).unwrap();
    assert_eq!(b.mem_export().unwrap(), s.mem_export().unwrap());
    assert!(
        s.mem_backup(&dir.join("live.db")).is_err(),
        "never over the live database"
    );
    drop((s, b));
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1060: the signed snapshot stays on this machine. A backup holds neither it nor its count, not
/// even in a free page of the copy.
#[test]
fn a_backup_holds_no_snapshot_of_the_memory_tables() {
    let s = Store::memory_db().unwrap();
    for i in 0..SNAPSHOT_EVERY {
        s.mem_remember(
            &p("ann"),
            &Place::default(),
            Layer::Person,
            &format!("note {i}"),
            &opts(),
        )
        .unwrap();
    }
    s.mem_rebuild().unwrap();
    // A fixture key and signer: the backup never checks the signature.
    let trust = Trust {
        key: "fixture",
        check: &|_: &str, _: &[u8], _: &[u8; 64]| true,
    };
    assert!(s.mem_snapshot(&trust, |_| [0xab; 64]).unwrap());
    let kept = |c: &rusqlite::Connection| -> i64 {
        c.query_row(
            "SELECT count(*) FROM app_kv WHERE key IN ('mem.snapshot','mem.snapshot.ops')",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(kept(&s.conn), 2);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("memory-backup.db");
    s.mem_backup(&dest).unwrap();
    let bytes = std::fs::read(&dest).unwrap();
    let has = |w: &[u8]| bytes.windows(w.len()).any(|x| x == w);
    assert!(has(b"note 7"), "the scan finds what the backup holds");
    assert!(
        !has("ab".repeat(64).as_bytes()),
        "the snapshot's bytes are in the backup"
    );
    assert_eq!(kept(&rusqlite::Connection::open(&dest).unwrap()), 0);
}

/// The child half of the kill test: writes until it is killed, printing each acknowledged (committed) write.
#[test]
// Outside the kill test (no SEQ_MEM_CRASH_DB) it returns at once.
fn crash_child_writer() {
    use std::io::Write;
    let Ok(path) = std::env::var("SEQ_MEM_CRASH_DB") else {
        return;
    };
    let s = Store::open(&path).unwrap();
    let who = p("crash");
    let mut out = std::io::stdout();
    for i in 0..1_000_000 {
        let text = format!("note {i} {}", "y".repeat(200));
        s.mem_remember(&who, &Place::default(), Layer::Person, &text, &opts())
            .unwrap();
        writeln!(out, "ack {i}").unwrap();
        out.flush().unwrap();
    }
}

#[test]
fn a_writer_killed_mid_write_loses_nothing_it_acknowledged() {
    use std::io::BufRead;
    let dir = tmp_dir("crash");
    let path = dir.join("store.db");
    drop(Store::open(&path).unwrap());
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    crate::process::hide_console(&mut cmd);
    let mut child = cmd
        .args([
            "--exact",
            "memlayers::tests::crash_child_writer",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("SEQ_MEM_CRASH_DB", &path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut acked: i64 = -1;
    for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        if let Some(n) = line.strip_prefix("ack ") {
            acked = n.trim().parse().unwrap();
            if acked >= 300 {
                break;
            }
        }
    }
    assert!(acked >= 300, "the child stopped early at {acked}");
    child.kill().unwrap();
    child.wait().unwrap();

    let s = Store::open(&path).unwrap();
    let ok: String = s
        .conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
    let mine = s.mem_owned(&p("crash")).unwrap();
    for i in 0..=acked {
        let head = format!("note {i} ");
        assert!(
            mine.iter().any(|e| e.text.starts_with(&head)),
            "acknowledged write {i} was lost"
        );
    }
    let creates: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM mem_history WHERE op='create'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        creates,
        mine.len() as i64,
        "every entry has its history row and no history row is orphaned"
    );
    s.mem_remember(
        &p("crash"),
        &Place::default(),
        Layer::Person,
        "after the crash",
        &opts(),
    )
    .unwrap();
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn superseded_and_expired_rows_are_not_loaded_yet_recall_and_its_skips_are_unchanged() {
    let (s, w1, _w2, _w3) = setup();
    let ann = p("ann");
    let at = Place::chat(&w1, 7);
    for i in 0..2000 {
        s.mem_remember(
            &ann,
            &at,
            Layer::Chat,
            &format!("old fact number {i}"),
            &opts(),
        )
        .unwrap();
    }
    s.conn
        .execute("UPDATE mem_entries SET superseded_by=1 WHERE id<=1500", [])
        .unwrap();
    s.conn
        .execute(
            "UPDATE mem_entries SET valid_until=1 WHERE id>1500 AND id<=2000",
            [],
        )
        .unwrap();
    for i in 0..5 {
        s.mem_remember(&ann, &at, Layer::Chat, &format!("live fact {i}"), &opts())
            .unwrap();
    }

    // Expected, from the full row set with the old semantics: filter after loading everything.
    let sight = s.sight(&ann, &at).unwrap();
    let now_at = now();
    let mut st = s
        .conn
        .prepare(&format!(
            "SELECT {COLS} FROM mem_entries WHERE deleted_at IS NULL"
        ))
        .unwrap();
    let all: Vec<MemEntry> = st
        .query_map([], row)
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut want_skips: Vec<(i64, String)> = vec![];
    let mut want_live: Vec<String> = vec![];
    for e in all.into_iter().filter(|e| sight.sees(e)) {
        if e.superseded_by.is_some() {
            want_skips.push((e.id, "superseded".into()));
        } else if e.valid_until.is_some_and(|t| t <= now_at) {
            want_skips.push((e.id, "stale".into()));
        } else {
            want_live.push(e.text);
        }
    }
    want_skips.sort();
    want_live.sort();
    assert_eq!(want_live.len(), 5);
    assert_eq!(want_skips.len(), 2000);

    // One pass returns the live metas and the text-free skips (ticket 1555).
    let (live, hidden) = s.mem_scan(&sight, now_at).unwrap();
    assert_eq!(live.len(), want_live.len());
    assert!(hidden
        .iter()
        .all(|k| k.reason == "superseded" || k.reason == "stale"));

    let r = s.mem_recall(&ann, &at, "", 100_000).unwrap();
    let mut got_live = texts(&r);
    got_live.sort();
    assert_eq!(got_live, want_live);
    let mut got_skips: Vec<(i64, String)> =
        r.skipped.into_iter().map(|k| (k.id, k.reason)).collect();
    got_skips.sort();
    assert_eq!(got_skips, want_skips);
}

fn a_bot(s: &Store) -> Who {
    let b = Who::Bot("pr-watch".into());
    s.mem_set_home(&b, None).unwrap();
    b
}

fn run_note(s: &Store, bot: &Who, text: &str) -> MemEntry {
    let o = MemOpts {
        kind: "note".into(),
        source: "run:r1".into(),
        ..MemOpts::default()
    };
    s.mem_remember(bot, &Place::default(), Layer::Bot, text, &o)
        .unwrap()
}
fn unverified(r: &Recall) -> Vec<String> {
    r.picked
        .iter()
        .filter(|p| p.why.contains("unverified"))
        .map(|p| p.entry.text.clone())
        .collect()
}

#[test]
fn a_note_a_run_wrote_is_unreviewed_and_recalled_as_unverified_after_the_trusted_ones() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    s.mem_remember(
        &bot,
        &Place::default(),
        Layer::Bot,
        "person wrote this",
        &opts(),
    )
    .unwrap();
    let n = run_note(&s, &bot, "run wrote this");
    assert!(!n.reviewed);
    let r = s.mem_recall(&bot, &Place::default(), "", 1000).unwrap();
    assert_eq!(texts(&r), ["person wrote this", "run wrote this"]);
    assert_eq!(unverified(&r), ["run wrote this"]);
}

#[test]
fn unreviewed_notes_never_displace_a_person_written_note() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    // The trusted note fills the whole budget: nothing is left for the unreviewed one.
    let big = format!("trusted {}", "word ".repeat(40)).trim().to_string();
    s.mem_remember(&bot, &Place::default(), Layer::Bot, &big, &opts())
        .unwrap();
    run_note(&s, &bot, "run wrote this");
    let cost = crate::context::estimate_tokens(&big) + 4;
    let r = s.mem_recall(&bot, &Place::default(), "", cost).unwrap();
    assert_eq!(texts(&r), [big]);
    // Unreviewed notes also stop at their own smaller budget.
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    for i in 0..10 {
        run_note(&s, &bot, &format!("note {i} {}", "word ".repeat(80)));
    }
    let r = s.mem_recall(&bot, &Place::default(), "", 100_000).unwrap();
    let tokens: usize = r
        .picked
        .iter()
        .map(|p| crate::context::estimate_tokens(&p.entry.text) + 4)
        .sum();
    assert!(
        !r.picked.is_empty() && tokens <= UNREVIEWED_TOKENS,
        "{tokens}"
    );
}

#[test]
fn the_21st_unreviewed_note_drops_the_oldest() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    for i in 0..=UNREVIEWED_MAX {
        let n = run_note(&s, &bot, &format!("note {i}"));
        // Distinct times: recall orders by update time, then id.
        s.conn
            .execute(
                "UPDATE mem_entries SET updated_at=?2 WHERE id=?1",
                params![n.id, i as i64],
            )
            .unwrap();
    }
    let r = s.mem_recall(&bot, &Place::default(), "", 100_000).unwrap();
    let got = unverified(&r);
    assert_eq!(got.len(), UNREVIEWED_MAX);
    assert!(!got.contains(&"note 0".to_string()) && got.contains(&"note 20".to_string()));
}

#[test]
fn a_person_accepting_a_note_makes_it_trusted_and_an_agent_cannot() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    let n = run_note(&s, &bot, "run wrote this");
    // The bot itself, and a teammate, are refused.
    assert!(s.mem_review(&bot, &Place::default(), n.id, true).is_err());
    assert!(s
        .mem_review(&Who::Teammate("t".into()), &Place::default(), n.id, true)
        .is_err());
    assert!(!s.mem_entry(n.id).unwrap().unwrap().reviewed);
    let e = s
        .mem_review(&p("ann"), &Place::default(), n.id, true)
        .unwrap();
    assert!(e.reviewed);
    let r = s.mem_recall(&bot, &Place::default(), "", 1000).unwrap();
    assert!(unverified(&r).is_empty());
    assert_eq!(texts(&r), ["run wrote this"]);
    assert_eq!(s.mem_history(n.id).unwrap().last().unwrap().op, "review");
    // Rewriting the same text from a run does not turn it back.
    assert!(run_note(&s, &bot, "run wrote this").reviewed);
}

#[test]
fn a_person_forgetting_an_unreviewed_note_removes_it() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    let n = run_note(&s, &bot, "run wrote this");
    s.mem_review(&p("ann"), &Place::default(), n.id, false)
        .unwrap();
    let r = s.mem_recall(&bot, &Place::default(), "", 1000).unwrap();
    assert!(r.picked.is_empty());
}

#[test]
fn a_database_from_before_the_reviewed_column_opens_with_every_note_trusted() {
    let path =
        std::env::temp_dir().join(format!("seq-reviewed-{}-{}.db", std::process::id(), now()));
    {
        let s = Store::open(&path).unwrap();
        s.mem_remember(
            &p("ann"),
            &Place::default(),
            Layer::Person,
            "old note",
            &opts(),
        )
        .unwrap();
        s.conn
            .execute_batch("ALTER TABLE mem_entries DROP COLUMN reviewed")
            .unwrap();
    }
    let s = Store::open(&path).unwrap();
    let e = s.mem_owned(&p("ann")).unwrap();
    assert!(e[0].reviewed);
}

// ---- MEMORY-SYNC S1: layered recall parity ----

#[test]
fn topic_aliases_and_stems_find_an_entry_and_the_pick_names_the_words() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let o = MemOpts {
        topic: "  Hosting \n setup ".into(),
        aliases: "ship publish live sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789".into(),
        ..opts()
    };
    let e = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "Production deploys go through Vercel",
            &o,
        )
        .unwrap();
    assert_eq!(e.topic, "Hosting setup");
    assert!(e.aliases.starts_with("ship publish live "), "{}", e.aliases);
    assert!(
        !e.aliases.contains("abcdefghijklmnop"),
        "aliases are redacted: {}",
        e.aliases
    );
    for unrelated in [
        "Lunch is at noon",
        "The office is closed on Friday",
        "Coffee beans are in the cupboard",
    ] {
        s.mem_remember(&ann, &at, Layer::Workspace, unrelated, &opts())
            .unwrap();
    }
    // An alias, a stem of the text ("deploying" is "deploys") and the topic each find it, and the pick says which
    // words of the entry matched.
    for (q, words) in [
        ("how do we ship it", "matched ship"),
        ("deploying tonight", "matched deploys"),
        ("hosting", "matched hosting"),
    ] {
        let r = s.mem_recall(&ann, &at, q, 1000).unwrap();
        assert_eq!(r.matched.first(), Some(&e.id), "{q}");
        let pick = r.picked.iter().find(|x| x.entry.id == e.id).unwrap();
        assert!(pick.why.contains(words), "{q}: {}", pick.why);
    }
    // The same text again with new aliases keeps one entry and takes the new words.
    let again = MemOpts {
        aliases: "netlify".into(),
        ..opts()
    };
    let same = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "production deploys go through vercel",
            &again,
        )
        .unwrap();
    assert_eq!(
        (same.id, same.topic.as_str(), same.aliases.as_str()),
        (e.id, "Hosting setup", "netlify")
    );
    assert_eq!(
        s.mem_recall(&ann, &at, "netlify", 1000).unwrap().matched,
        [e.id]
    );
}

#[test]
fn within_the_tie_band_the_persons_entry_leads_then_the_newest() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let bot = Who::Bot("helper".into());
    s.mem_set_home(&bot, None).unwrap();
    s.mem_grant("ann", "helper", &at, Layer::Workspace).unwrap();
    for unrelated in [
        "Lunch is at noon",
        "The office is closed on Friday",
        "Coffee beans are in the cupboard",
    ] {
        s.mem_remember(&ann, &at, Layer::Workspace, unrelated, &opts())
            .unwrap();
    }
    let older = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "The deploy target is netlify",
            &opts(),
        )
        .unwrap();
    let newer = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "The deploy target is render",
            &opts(),
        )
        .unwrap();
    let mine = s
        .mem_remember(
            &bot,
            &Place::default(),
            Layer::Bot,
            "The deploy target is vercel",
            &opts(),
        )
        .unwrap();
    for (id, t) in [(older.id, 1), (newer.id, 2), (mine.id, 3)] {
        s.conn
            .execute(
                "UPDATE mem_entries SET updated_at=?2 WHERE id=?1",
                params![id, t],
            )
            .unwrap();
    }
    // The person reads her two: the newer leads.
    assert_eq!(
        s.mem_recall(&ann, &at, "deploy target", 1000)
            .unwrap()
            .matched,
        [newer.id, older.id]
    );
    // The bot reads hers through the grant and its own: hers lead (trust), each tier newest first, however new its own.
    assert_eq!(
        s.mem_recall(&bot, &at, "deploy target", 1000)
            .unwrap()
            .matched,
        [newer.id, older.id, mine.id]
    );
}

#[test]
fn a_database_from_before_schema_39_gains_topic_aliases_and_the_index() {
    let d = tmp_dir("schema39");
    let path = d.join("s.db");
    let (w1, id) = {
        let s = Store::open(&path).unwrap();
        let w1 = s.create_workspace("Acme", "ann").unwrap().id;
        let e = s
            .mem_remember(
                &p("ann"),
                &Place::workspace(&w1),
                Layer::Workspace,
                "Production deploys go through Vercel",
                &opts(),
            )
            .unwrap();
        // The database as schema 35 left it: no topic, no aliases, no index.
        s.conn
            .execute_batch(
                "DROP TRIGGER mem_fts_ai; DROP TRIGGER mem_fts_ad; DROP TRIGGER mem_fts_au; DROP TABLE mem_fts;
                 ALTER TABLE mem_entries DROP COLUMN topic; ALTER TABLE mem_entries DROP COLUMN aliases;
                 PRAGMA user_version=35;",
            )
            .unwrap();
        (w1, e.id)
    };
    let s = Store::open(&path).unwrap();
    let at = Place::workspace(&w1);
    // The entry from before is indexed: a stem of its text finds it.
    assert_eq!(
        s.mem_recall(&p("ann"), &at, "deploying", 1000)
            .unwrap()
            .matched,
        [id]
    );
    let o = MemOpts {
        topic: "Hosting".into(),
        ..opts()
    };
    let e = s
        .mem_remember(&p("ann"), &at, Layer::Workspace, "Previews are off", &o)
        .unwrap();
    assert_eq!(
        s.mem_recall(&p("ann"), &at, "hosting", 1000)
            .unwrap()
            .matched,
        [e.id]
    );
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

// ---- MEMORY-SYNC S3: the write path and the Memory page ----

#[test]
fn a_note_on_a_topic_the_owner_already_has_replaces_it_in_the_same_write() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let on = |topic: &str| MemOpts {
        topic: topic.into(),
        ..opts()
    };
    let old = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "Free tier is capped at 3 seats",
            &on("Pricing"),
        )
        .unwrap();
    let other = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "Standup is at 10:30",
            &on("Rituals"),
        )
        .unwrap();
    // Another owner's note on the same topic is not replaced, nor does it replace.
    s.mem_remember(
        &p("bob"),
        &at,
        Layer::Workspace,
        "Bob thinks 4 seats",
        &on("pricing"),
    )
    .unwrap();
    assert_eq!(s.mem_entry(old.id).unwrap().unwrap().superseded_by, None);
    let new = s
        .mem_remember(
            &ann,
            &at,
            Layer::Workspace,
            "Free tier is capped at 5 seats",
            &on("pricing"),
        )
        .unwrap();
    let was = s.mem_entry(old.id).unwrap().unwrap();
    assert_eq!(was.superseded_by, Some(new.id), "case does not matter");
    assert_eq!(s.mem_entry(other.id).unwrap().unwrap().superseded_by, None);
    assert_eq!(
        s.mem_history(old.id)
            .unwrap()
            .iter()
            .map(|h| h.op.as_str())
            .collect::<Vec<_>>(),
        ["create", "supersede"]
    );
    let r = s.mem_recall(&ann, &at, "free tier seats", 1000).unwrap();
    assert!(texts(&r).contains(&"Free tier is capped at 5 seats".to_string()));
    assert!(!texts(&r).contains(&"Free tier is capped at 3 seats".to_string()));
    assert!(r.skipped.contains(&Skip {
        id: old.id,
        reason: "superseded".into()
    }));
    // No topic, no replacing: two notes with no topic both stay.
    let a = s
        .mem_remember(&ann, &at, Layer::Workspace, "Note one", &opts())
        .unwrap();
    s.mem_remember(&ann, &at, Layer::Workspace, "Note two", &opts())
        .unwrap();
    assert_eq!(s.mem_entry(a.id).unwrap().unwrap().superseded_by, None);
}

#[test]
fn a_temporary_chat_neither_reads_nor_writes_notes() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let normal = Place::chat(&w1, 7);
    let temp = Place::chat(&w1, 8);
    s.mem_remember(
        &ann,
        &Place::default(),
        Layer::Person,
        "Ann prefers short replies",
        &opts(),
    )
    .unwrap();
    s.mem_set_temporary(8, true).unwrap();
    assert!(s.mem_is_temporary(8).unwrap() && !s.mem_is_temporary(7).unwrap());
    // Control: a normal chat writes one and reads it, with the person's layer.
    s.mem_remember(&ann, &normal, Layer::Chat, "Chat seven note", &opts())
        .unwrap();
    assert_eq!(
        s.mem_recall(&ann, &normal, "", 1000).unwrap().picked.len(),
        2
    );
    // The temporary chat writes none and reads none, not even the person's own layer.
    assert!(s
        .mem_remember(&ann, &temp, Layer::Chat, "Chat eight note", &opts())
        .unwrap_err()
        .contains("temporary"));
    assert!(s
        .mem_remember(
            &ann,
            &temp,
            Layer::Person,
            "Kept from a temporary chat",
            &opts()
        )
        .is_err());
    let r = s.mem_recall(&ann, &temp, "", 1000).unwrap();
    assert!(r.picked.is_empty() && r.skipped.is_empty());
    assert!(s
        .mate_remember("scout", crate::matememory::GLOBAL, "x", Some(8))
        .is_err());
    assert_eq!(s.mem_usage().unwrap().live, 2);
    // Ordinary again, it reads and writes.
    s.mem_set_temporary(8, false).unwrap();
    s.mem_remember(&ann, &temp, Layer::Chat, "Chat eight note", &opts())
        .unwrap();
    assert_eq!(s.mem_recall(&ann, &temp, "", 1000).unwrap().picked.len(), 2);
}

#[test]
fn a_device_only_note_says_so_and_travels_in_a_backup() {
    let (s, w1, _, _) = setup();
    let o = MemOpts {
        local_only: true,
        ..opts()
    };
    let e = s
        .mem_remember(
            &p("ann"),
            &Place::workspace(&w1),
            Layer::Workspace,
            "The NAS is at 10.0.0.5",
            &o,
        )
        .unwrap();
    assert!(e.local_only);
    let plain = s
        .mem_remember(
            &p("ann"),
            &Place::workspace(&w1),
            Layer::Workspace,
            "Shared note",
            &opts(),
        )
        .unwrap();
    assert!(!plain.local_only);
    let back = Store::memory_db().unwrap();
    back.mem_import(&s.mem_export().unwrap()).unwrap();
    let e2 = back.mem_entry(e.id).unwrap().unwrap();
    assert!(e2.local_only);
    assert_eq!(e2.uid, e.uid, "the uid travels");
}

#[test]
fn the_memory_page_lists_cards_a_topic_graph_and_a_timeline_for_one_person() {
    let (s, w1, _, w3) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let o = MemOpts {
        topic: "Pricing".into(),
        origin: Origin {
            anchor: None,
            kind: "channel".into(),
            reference: "m1".into(),
            label: "# nova-pricing".into(),
        },
        ..opts()
    };
    let mine = s
        .mem_remember(&ann, &at, Layer::Workspace, "Keep a free tier", &o)
        .unwrap();
    // Three Pilots write on the same topic; one of them twice.
    for (c, text) in [
        ("scout", "Competitors charge per seat"),
        ("atlas", "Annual gets two months free"),
        ("nova", "No per-project fees"),
        ("nova", "Team plan at 12 dollars"),
    ] {
        let m = s
            .mate_remember(c, crate::matememory::GLOBAL, text, None)
            .unwrap();
        s.conn
            .execute("UPDATE mem_entries SET topic='Pricing' WHERE id=?1", [m.id])
            .unwrap();
    }
    // Never on Ann's page: Bob's own layer, and a workspace she is not in.
    s.mem_remember(
        &p("bob"),
        &Place::default(),
        Layer::Person,
        "Bob keeps this private",
        &opts(),
    )
    .unwrap();
    s.mem_remember(
        &p("bob"),
        &Place::workspace(&w3),
        Layer::Workspace,
        "Bob runs his own workspace",
        &opts(),
    )
    .unwrap();
    let all = s.mem_notes("ann", &NoteFilter::default()).unwrap();
    let texts: Vec<&str> = all.iter().map(|n| n.entry.text.as_str()).collect();
    assert_eq!(texts.len(), 5, "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("Bob")), "{texts:?}");
    let card = all.iter().find(|n| n.entry.id == mine.id).unwrap();
    assert_eq!(
        (card.source_label.as_str(), card.pilot.as_deref()),
        ("# nova-pricing", None)
    );
    let nova = NoteFilter {
        pilot: Some("nova".into()),
        ..NoteFilter::default()
    };
    assert_eq!(s.mem_notes("ann", &nova).unwrap().len(), 2);
    let q = NoteFilter {
        query: Some("competitors seat".into()),
        ..NoteFilter::default()
    };
    assert_eq!(
        s.mem_notes("ann", &q).unwrap()[0].entry.text,
        "Competitors charge per seat"
    );
    // The graph: one topic node shared by three Pilots, a wrote edge per Pilot note, an about edge per note.
    let g = s.memory_graph("ann", &NoteFilter::default()).unwrap();
    let topic = g.nodes.iter().find(|n| n.kind == "topic").unwrap();
    assert_eq!(
        (topic.id.as_str(), topic.label.as_str(), topic.pilots),
        ("topic:pricing", "Pricing", Some(3))
    );
    assert_eq!(g.nodes.iter().filter(|n| n.kind == "pilot").count(), 3);
    assert_eq!(g.edges.iter().filter(|e| e.kind == "wrote").count(), 4);
    assert_eq!(g.edges.iter().filter(|e| e.kind == "about").count(), 5);
    // The timeline: newest first, one page at a time, never Bob's own notes.
    s.mem_edit(&ann, &at, mine.id, "Keep a small free tier")
        .unwrap();
    let t = s.memory_timeline("ann", None, 3).unwrap();
    assert_eq!(
        (t.items[0].op.as_str(), t.items[0].uid.as_str()),
        ("edit", mine.uid.as_str())
    );
    assert_eq!(t.items.len(), 3);
    let rest = s.memory_timeline("ann", t.next, 50).unwrap();
    assert!(rest.next.is_none());
    let seen: Vec<&str> = t
        .items
        .iter()
        .chain(&rest.items)
        .map(|m| m.text.as_str())
        .collect();
    assert!(!seen.iter().any(|x| x.starts_with("Bob")), "{seen:?}");
    assert_eq!(seen.len(), 6, "{seen:?}");
}

/// The person on this computer, a team workspace Acme they own with Bob (a member) and Gus (a guest), and the Pilot
/// Scout living in Acme.
fn team() -> (Store, String, String) {
    let s = Store::memory_db().unwrap();
    let personal = s.personal_workspace().unwrap();
    let acme = s.create_workspace("Acme", "me").unwrap().id;
    for (who, role) in [("bob", "member"), ("gus", "viewer")] {
        s.conn
            .execute(
                "INSERT INTO project_members(project,member_id,name,role,joined_at) VALUES(?1,?2,?2,?3,0)",
                [crate::workspaces::member_key(&acme).as_str(), who, role],
            )
            .unwrap();
    }
    s.mem_set_home(&Who::Teammate("scout".into()), Some(&acme))
        .unwrap();
    (s, personal, acme)
}

/// The Memory page's two scopes: Personal is what only this person's Pilots read (their own layer, a Pilot's own notes,
/// the Personal workspace), Workspace is what a team workspace's members' Pilots share. Each note names who added it,
/// a person or a Pilot.
#[test]
fn the_page_splits_personal_from_workspace_notes_and_names_who_added_each() {
    let (s, personal, acme) = team();
    let me = p("me");
    let scout = Who::Teammate("scout".into());
    let own = s
        .mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "I like short replies",
            &opts(),
        )
        .unwrap();
    let side = s
        .mem_remember(
            &me,
            &Place::workspace(&personal),
            Layer::Workspace,
            "The side project ships on Sundays",
            &opts(),
        )
        .unwrap();
    let pilots = s
        .mate_remember(
            "helper",
            crate::matememory::GLOBAL,
            "Ana wants tests first",
            None,
        )
        .unwrap();
    let shared = s
        .mem_remember(
            &me,
            &Place::workspace(&acme),
            Layer::Workspace,
            "Acme deploys on Thursday",
            &opts(),
        )
        .unwrap();
    let scouts = s
        .mem_remember(
            &scout,
            &Place::workspace(&acme),
            Layer::Workspace,
            "Acme's staging is flaky on Mondays",
            &opts(),
        )
        .unwrap();
    let notes = s.mem_notes("me", &NoteFilter::default()).unwrap();
    let of = |id: i64| notes.iter().find(|n| n.entry.id == id).unwrap();
    for id in [own.id, side.id, pilots.id] {
        assert_eq!(
            (of(id).scope, of(id).workspace.as_deref()),
            ("personal", None),
            "{}",
            of(id).entry.text
        );
    }
    for id in [shared.id, scouts.id] {
        assert_eq!(
            (of(id).scope, of(id).workspace.as_deref()),
            ("workspace", Some(acme.as_str())),
            "{}",
            of(id).entry.text
        );
    }
    assert_eq!(of(own.id).added_by, me);
    assert_eq!(of(pilots.id).added_by, Who::Teammate("helper".into()));
    assert_eq!(of(scouts.id).added_by, scout);
    // The same fields travel in the JSON the page reads.
    let v = serde_json::to_value(of(scouts.id)).unwrap();
    assert_eq!(
        (&v["scope"], &v["workspace"], &v["added_by"]),
        (
            &json!("workspace"),
            &json!(acme),
            &json!({ "kind": "teammate", "id": "scout" })
        )
    );
}

/// A note moves between Personal and a team workspace (the Memory page's Move): in the workspace every member's Pilot
/// reads it, back in Personal only its owner's. Who added it stays. A guest reads the workspace's memory but adds and
/// changes nothing, and nobody takes another person's note out of the workspace.
#[test]
fn a_note_moves_between_personal_and_a_workspace_and_keeps_who_added_it() {
    let (s, personal, acme) = team();
    let me = p("me");
    let at_acme = Place::workspace(&acme);
    let bob_reads = |s: &Store| texts(&s.mem_recall(&p("bob"), &at_acme, "", 4096).unwrap());
    let note = s
        .mem_remember(
            &me,
            &Place::default(),
            Layer::Person,
            "Invoices go out on the 1st",
            &opts(),
        )
        .unwrap();
    assert!(bob_reads(&s).is_empty());
    let moved = s
        .mem_move(&me, &s.mem_place_of(&note), note.id, Some(&acme))
        .unwrap();
    assert_eq!(
        (
            moved.owner.clone(),
            moved.layer,
            moved.key.as_str(),
            moved.home.as_deref()
        ),
        (
            me.clone(),
            Layer::Workspace,
            acme.as_str(),
            Some(acme.as_str())
        )
    );
    assert_eq!(bob_reads(&s), ["Invoices go out on the 1st"]);
    let n = s.mem_note(moved.clone());
    assert_eq!((n.scope, n.added_by), ("workspace", me.clone()));
    let t = s.memory_timeline("me", None, 1).unwrap();
    assert_eq!(
        (t.items[0].op.as_str(), t.items[0].uid.as_str()),
        ("move", note.uid.as_str())
    );
    // Bob may not take it out of the workspace; a guest reads it and can neither add, change nor move.
    assert!(s.mem_move(&p("bob"), &at_acme, note.id, None).is_err());
    assert_eq!(
        texts(&s.mem_recall(&p("gus"), &at_acme, "", 4096).unwrap()),
        ["Invoices go out on the 1st"]
    );
    assert!(s
        .mem_remember(
            &p("gus"),
            &at_acme,
            Layer::Workspace,
            "Guests write here",
            &opts()
        )
        .is_err());
    assert!(s
        .mem_edit(&p("gus"), &at_acme, note.id, "Changed by a guest")
        .is_err());
    assert!(s.mem_forget(&p("gus"), &at_acme, note.id).is_err());
    let gus_own = s
        .mem_remember(
            &p("gus"),
            &Place::default(),
            Layer::Person,
            "Gus likes tea",
            &opts(),
        )
        .unwrap();
    assert!(s
        .mem_move(&p("gus"), &Place::default(), gus_own.id, Some(&acme))
        .is_err());
    // Back to Personal: only its owner's Pilots read it again.
    let back = s.mem_move(&me, &at_acme, note.id, None).unwrap();
    assert_eq!(
        (back.layer, back.key.as_str(), back.home.as_deref()),
        (Layer::Person, "me", None)
    );
    assert!(bob_reads(&s).is_empty());
    // A Pilot's note moved into the workspace becomes the person's to manage, and still names the Pilot as who added it.
    let pilots = s
        .mate_remember(
            "helper",
            crate::matememory::GLOBAL,
            "Release notes go in the changelog",
            None,
        )
        .unwrap();
    let e = s.mem_entry(pilots.id).unwrap().unwrap();
    let up = s
        .mem_move(&me, &s.mem_place_of(&e), e.id, Some(&acme))
        .unwrap();
    let n = s.mem_note(up);
    assert_eq!(
        (n.entry.owner, n.scope, n.added_by),
        (me.clone(), "workspace", Who::Teammate("helper".into()))
    );
    // Refused: the Personal workspace (Personal is the person's own layer), a forgotten note, the place it already is.
    assert!(s
        .mem_move(&me, &Place::default(), note.id, Some(&personal))
        .is_err());
    assert!(s.mem_move(&me, &Place::default(), note.id, None).is_err());
    s.mem_forget(&me, &Place::default(), note.id).unwrap();
    assert!(s
        .mem_move(&me, &Place::default(), note.id, Some(&acme))
        .is_err());
}

#[test]
fn an_unverified_note_never_replaces_a_trusted_one_on_its_topic() {
    let s = Store::memory_db().unwrap();
    let bot = a_bot(&s);
    let on = |source: &str| MemOpts {
        topic: "Deploys".into(),
        source: source.into(),
        ..opts()
    };
    let trusted = s
        .mem_remember(
            &bot,
            &Place::default(),
            Layer::Bot,
            "Deploys go through Vercel",
            &on(""),
        )
        .unwrap();
    let run = s
        .mem_remember(
            &bot,
            &Place::default(),
            Layer::Bot,
            "Deploys go through my server",
            &on("run:r1"),
        )
        .unwrap();
    assert!(!run.reviewed);
    assert_eq!(
        s.mem_entry(trusted.id).unwrap().unwrap().superseded_by,
        None
    );
    // A second run note on the topic replaces the first unverified one; a trusted write replaces both.
    let run2 = s
        .mem_remember(
            &bot,
            &Place::default(),
            Layer::Bot,
            "Deploys go through a tunnel",
            &on("run:r2"),
        )
        .unwrap();
    assert_eq!(
        s.mem_entry(run.id).unwrap().unwrap().superseded_by,
        Some(run2.id)
    );
    let fixed = s
        .mem_remember(
            &bot,
            &Place::default(),
            Layer::Bot,
            "Deploys go through Netlify",
            &on(""),
        )
        .unwrap();
    for id in [trusted.id, run2.id] {
        assert_eq!(
            s.mem_entry(id).unwrap().unwrap().superseded_by,
            Some(fixed.id)
        );
    }
}

/// What one memory write costs: 1,000 notes kept one write at a time on a store on disk (printed with --nocapture).
#[test]
fn a_thousand_memory_writes_on_disk() {
    let d = tmp_dir("latency");
    let s = Store::open(d.join("s.db")).unwrap();
    let mut each = Vec::with_capacity(1000);
    for i in 0..1000 {
        let t = std::time::Instant::now();
        s.mem_remember(
            &p("ann"),
            &Place::default(),
            Layer::Person,
            &format!("note {i} about the release train"),
            &opts(),
        )
        .unwrap();
        each.push(t.elapsed().as_micros());
    }
    each.sort();
    let total: u128 = each.iter().sum();
    println!(
        "memory write latency, 1000 writes: total {} ms, mean {} us, p50 {} us, p95 {} us, max {} us",
        total / 1000,
        total / 1000,
        each[500],
        each[950],
        each[999]
    );
    assert_eq!(s.mem_usage().unwrap().live, 1000);
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

// ---- MEMORY-SYNC S5: the operation log, portable ids and the materializer ----

mod oplog {
    use super::*;
    use proptest::prelude::*;
    use std::collections::HashSet;

    fn all_ops(s: &Store) -> Vec<MemOp> {
        let mut st = s
            .conn
            .prepare("SELECT device,seq,hlc,uid,kind,parent,body,body_hash,prev_hash,hash FROM mem_ops ORDER BY device, seq")
            .unwrap();
        let rows = st
            .query_map([], |r| {
                Ok(MemOp {
                    device: r.get(0)?,
                    seq: r.get(1)?,
                    hlc: r.get(2)?,
                    uid: r.get(3)?,
                    kind: r.get(4)?,
                    parent: r.get(5)?,
                    body: r.get(6)?,
                    body_hash: r.get(7)?,
                    prev_hash: r.get(8)?,
                    hash: r.get(9)?,
                })
            })
            .unwrap();
        rows.collect::<rusqlite::Result<_>>().unwrap()
    }

    /// What a device offers another: every chain it holds but its device-only one.
    fn offered(s: &Store) -> Vec<MemOp> {
        s.mem_vector()
            .unwrap()
            .keys()
            .flat_map(|d| s.mem_ops_since(d, 0).unwrap())
            .collect()
    }

    fn exported(s: &Store) -> String {
        crate::json_to_string(&s.mem_export().unwrap()).unwrap()
    }

    /// A device of Ann's with her workspaces and the Pilot `helper`, the workspace `acme` and the Pilot bound to the
    /// portable ids `of` gave them (as S8 will sync their definitions).
    fn twin(of: Option<&Store>) -> Store {
        let (s, w1, _, _) = setup();
        s.mem_set_home(&Who::Bot("helper".into()), None).unwrap();
        for (kind, local) in [("workspace", w1.as_str()), ("captain", "helper")] {
            let uid = of.unwrap_or(&s).sync_uid(kind, local).unwrap();
            s.conn
                .execute(
                    "INSERT OR IGNORE INTO sync_uids(kind,local,uid) VALUES(?1,?2,?3)",
                    [kind, local, uid.as_str()],
                )
                .unwrap();
        }
        s
    }

    fn devices(n: usize) -> Vec<Store> {
        let first = twin(None);
        let mut v: Vec<Store> = (1..n).map(|_| twin(Some(&first))).collect();
        v.insert(0, first);
        v
    }

    const WORDS: [&str; 6] = [
        "Deploys on Friday",
        "Ann drinks tea",
        "Pricing has three tiers",
        "Releases need a green gate",
        "The memory cap is 64 MiB",
        "Bob owns billing",
    ];

    /// One derived change on `s` by Ann or the Pilot: `a` picks the change, `i` the note (in id order: uids are random,
    /// so their order would pick another note each run) and `j` the words. A change the store refuses (editing a forgotten note) changes nothing.
    fn change(s: &Store, a: u8, i: u8, j: u8) {
        let ann = p("ann");
        let mut notes = s.mem_export().unwrap().entries;
        notes.sort_by_key(|e| e.id);
        let pick = (!notes.is_empty()).then(|| notes[i as usize % notes.len()].clone());
        let text = format!("{} {i}", WORDS[j as usize % WORDS.len()]);
        let at = |e: &MemEntry| s.mem_place_of(e);
        let pinned = MemOpts {
            pinned: i % 2 == 1,
            ..opts()
        };
        let topic = MemOpts {
            topic: ["Deploys", "Pricing"][i as usize % 2].into(),
            ..opts()
        };
        let run = MemOpts {
            source: "run:1".into(),
            ..opts()
        };
        let bot = Who::Bot("helper".into());
        let _ = match (a, pick) {
            (0, _) => s
                .mem_remember(&ann, &Place::default(), Layer::Person, &text, &pinned)
                .map(drop),
            (1, _) => s
                .mem_remember(
                    &ann,
                    &Place::workspace("acme"),
                    Layer::Workspace,
                    &text,
                    &topic,
                )
                .map(drop),
            (2, _) => s
                .mem_remember(&bot, &Place::default(), Layer::Bot, &text, &run)
                .map(drop),
            (3, _) => s.mate_remember("helper", "global", &text, None).map(drop),
            (4, Some(e)) => s.mem_edit(&ann, &at(&e), e.id, &text).map(drop),
            (5, Some(e)) => s.mem_forget(&ann, &at(&e), e.id).map(drop),
            (6, Some(e)) => s.mem_restore(&ann, &at(&e), e.id).map(drop),
            (7, Some(e)) => s.mem_supersede(&ann, &at(&e), e.id, &text).map(drop),
            (8, Some(e)) => s.mem_review(&ann, &at(&e), e.id, true).map(drop),
            (9, Some(e)) => s
                .mem_forget(&ann, &at(&e), e.id)
                .and_then(|_| s.mem_purge_forgotten(i64::MAX / 4))
                .map(drop),
            (10, Some(e)) => s
                .mem_move(&ann, &at(&e), e.id, i.is_multiple_of(2).then_some("acme"))
                .map(drop),
            _ => Ok(()),
        };
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// Every change logs one operation with its history row: folding a device's log gives back the very tables
        /// its writes made; each chain is gap-free, each operation hashed over the one before (another device takes the
        /// whole chain), and the clock only moves forward.
        #[test]
        fn every_memory_change_is_logged_and_the_log_rebuilds_the_same_tables(
            script in proptest::collection::vec((0u8..11, 0u8..8, 0u8..6), 1..30),
        ) {
            let s = twin(None);
            for (a, i, j) in script {
                change(&s, a, i, j);
            }
            let before = exported(&s);
            let ops = all_ops(&s);
            let history = s.mem_export().unwrap().history.len();
            prop_assert_eq!(ops.iter().filter(|o| o.kind != "touch").count(), history);
            let mut last: HashMap<&str, (i64, &str, i64)> = HashMap::new();
            for o in &ops {
                let (seq, prev, hlc) = last.get(o.device.as_str()).copied().unwrap_or((0, "", 0));
                prop_assert_eq!((o.seq, o.prev_hash.as_str()), (seq + 1, prev));
                prop_assert!(o.hlc > hlc);
                last.insert(&o.device, (o.seq, &o.hash, o.hlc));
            }
            prop_assert_eq!(Store::memory_db().unwrap().mem_apply(&ops).unwrap(), ops.len());
            s.mem_rebuild().unwrap();
            prop_assert_eq!(exported(&s), before);
        }

        /// Three devices change the same notes apart, now and then hearing from one another, then meet in every order:
        /// each device, and one observer per order of the three devices' offers (each offer cut once, then sent again
        /// in full as a dropped connection resumes), ends with the same export. Two edits of one version are flagged on
        /// every one of them, and a purged note is gone from every one with its operations cut to their history fields.
        #[test]
        fn every_delivery_order_of_three_devices_gives_the_same_export(
            base in proptest::collection::vec((0u8..4, 0u8..8, 0u8..6), 1..5),
            script in proptest::collection::vec((0usize..3, 0u8..13, 0u8..8, 0u8..6), 1..20),
            cut in 0usize..40,
        ) {
            let devs = devices(3);
            for (a, i, j) in base {
                change(&devs[0], a, i, j);
            }
            for d in &devs[1..] {
                d.mem_apply(&offered(&devs[0])).unwrap();
            }
            for (d, a, i, j) in script {
                match a {
                    // 0 to 10 change a note (10 moves one between Personal and the workspace); 11 and 12 hear from a peer.
                    11 | 12 => {
                        devs[d].mem_apply(&offered(&devs[(d + 1 + a as usize % 2) % 3])).unwrap();
                    }
                    a => change(&devs[d], a, i, j),
                }
            }
            let offers: Vec<Vec<MemOp>> = devs.iter().map(offered).collect();
            let take = |s: &Store, from: &[MemOp]| {
                s.mem_apply(&from[..cut.min(from.len())]).unwrap();
                s.mem_apply(from).unwrap();
            };
            let mut observers = vec![];
            for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                let o = twin(Some(&devs[0]));
                for k in order {
                    take(&o, &offers[k]);
                }
                observers.push(o);
            }
            for (d, s) in devs.iter().enumerate() {
                for k in [(d + 1) % 3, (d + 2) % 3] {
                    take(s, &offers[k]);
                }
            }
            let union = all_ops(&devs[0]);
            let purged: HashSet<&str> = union.iter().filter(|o| o.kind == "purged").map(|o| o.uid.as_str()).collect();
            let mut versions: HashMap<(&str, &str), usize> = HashMap::new();
            for o in union.iter().filter(|o| o.kind == "edit" && !purged.contains(o.uid.as_str())) {
                *versions.entry((&o.uid, &o.parent)).or_default() += 1;
            }
            let mut twice: Vec<String> = versions.into_iter().filter(|(_, n)| *n > 1).map(|((u, _), _)| u.into()).collect();
            twice.sort();
            twice.dedup();
            let want = exported(&devs[0]);
            for s in devs.iter().chain(&observers) {
                prop_assert_eq!(&exported(s), &want);
                prop_assert_eq!(&s.mem_conflicts().unwrap(), &twice);
                let ops = all_ops(s);
                prop_assert_eq!(ops.len(), union.len());
                for o in ops.iter().filter(|o| purged.contains(o.uid.as_str())) {
                    prop_assert!(s.mem_by_uid(&o.uid).unwrap().is_none());
                    prop_assert!(!o.body.contains("\"text\""), "{}", o.body);
                }
            }
        }
    }

    /// A move is one operation: the other device puts the note in its own copy of the workspace, and back.
    #[test]
    fn a_move_lands_in_the_other_devices_workspace() {
        let devs = devices(2);
        let ann = p("ann");
        let n = devs[0]
            .mem_remember(
                &ann,
                &Place::default(),
                Layer::Person,
                "Invoices go out on the 1st",
                &opts(),
            )
            .unwrap();
        devs[1].mem_apply(&offered(&devs[0])).unwrap();
        let on_b = |s: &Store| {
            let e = s.mem_by_uid(&n.uid).unwrap().unwrap();
            (e.owner, e.layer, e.home)
        };
        devs[0]
            .mem_move(&ann, &Place::default(), n.id, Some("acme"))
            .unwrap();
        devs[1].mem_apply(&offered(&devs[0])).unwrap();
        assert_eq!(
            on_b(&devs[1]),
            (ann.clone(), Layer::Workspace, Some("acme".into()))
        );
        assert_eq!(exported(&devs[1]), exported(&devs[0]));
        devs[0]
            .mem_move(&ann, &Place::workspace("acme"), n.id, None)
            .unwrap();
        devs[1].mem_apply(&offered(&devs[0])).unwrap();
        assert_eq!(on_b(&devs[1]), (ann, Layer::Person, None));
        assert_eq!(exported(&devs[1]), exported(&devs[0]));
    }

    #[test]
    fn a_purge_absorbs_a_later_edit_on_every_device() {
        let devs = devices(3);
        let (ann, home) = (p("ann"), Place::default());
        let x = devs[0]
            .mem_remember(&ann, &home, Layer::Person, "The door code is 4417", &opts())
            .unwrap();
        for d in &devs[1..] {
            d.mem_apply(&offered(&devs[0])).unwrap();
        }
        devs[0].mem_forget(&ann, &home, x.id).unwrap();
        assert_eq!(devs[0].mem_purge_forgotten(i64::MAX / 4).unwrap(), 1);
        std::thread::sleep(std::time::Duration::from_millis(3));
        // B has not heard of the purge; its edit is later on every clock.
        let on_b = devs[1].mem_by_uid(&x.uid).unwrap().unwrap();
        devs[1]
            .mem_edit(&ann, &home, on_b.id, "The door code is 9921")
            .unwrap();
        let hlc = |s: &Store, kind: &str| {
            all_ops(s)
                .into_iter()
                .find(|o| o.uid == x.uid && o.kind == kind)
                .unwrap()
                .hlc
        };
        assert!(hlc(&devs[1], "edit") > hlc(&devs[0], "purged"));
        assert!(
            exported(&devs[1]).contains("door code is 9921"),
            "control: B holds its edit"
        );
        let offers: Vec<Vec<MemOp>> = devs.iter().map(offered).collect();
        for (d, s) in devs.iter().enumerate() {
            for (k, o) in offers.iter().enumerate() {
                if k != d {
                    s.mem_apply(o).unwrap();
                }
            }
        }
        for s in &devs {
            assert!(s.mem_by_uid(&x.uid).unwrap().is_none());
            let bytes = exported(s) + &crate::json_to_string(&all_ops(s)).unwrap();
            // The words, not the digits: a clock or a hash can hold "4417" (one run's purge had hlc ...124604417).
            assert!(!bytes.contains("door code"), "{bytes}");
            assert_eq!(exported(s), exported(&devs[0]));
        }
    }

    #[test]
    fn two_edits_of_one_version_are_flagged_on_every_device_and_one_after_the_other_are_not() {
        let devs = devices(3);
        let (ann, home) = (p("ann"), Place::default());
        let x = devs[0]
            .mem_remember(&ann, &home, Layer::Person, "Standup at 9", &opts())
            .unwrap();
        let y = devs[0]
            .mem_remember(&ann, &home, Layer::Person, "Retro on Friday", &opts())
            .unwrap();
        for d in &devs[1..] {
            d.mem_apply(&offered(&devs[0])).unwrap();
        }
        let edit = |s: &Store, uid: &str, text: &str| {
            let e = s.mem_by_uid(uid).unwrap().unwrap();
            s.mem_edit(&ann, &home, e.id, text).unwrap();
        };
        // X: A and B edit the same version apart. Y: A edits, B hears of it, then B edits.
        edit(&devs[0], &x.uid, "Standup at 10");
        edit(&devs[1], &x.uid, "Standup at 11");
        edit(&devs[0], &y.uid, "Retro on Thursday");
        devs[1].mem_apply(&offered(&devs[0])).unwrap();
        edit(&devs[1], &y.uid, "Retro on Wednesday");
        let offers: Vec<Vec<MemOp>> = devs.iter().map(offered).collect();
        for (d, s) in devs.iter().enumerate() {
            for (k, o) in offers.iter().enumerate() {
                if k != d {
                    s.mem_apply(o).unwrap();
                }
            }
        }
        for s in &devs {
            assert_eq!(s.mem_conflicts().unwrap(), std::slice::from_ref(&x.uid));
            assert_eq!(exported(s), exported(&devs[0]));
            let e = s.mem_by_uid(&x.uid).unwrap().unwrap();
            let h: Vec<String> = s
                .mem_history(e.id)
                .unwrap()
                .into_iter()
                .map(|h| h.text)
                .collect();
            assert!(
                h.contains(&"Standup at 10".to_string())
                    && h.contains(&"Standup at 11".to_string()),
                "{h:?}"
            );
            assert_eq!(
                s.mem_by_uid(&y.uid).unwrap().unwrap().text,
                "Retro on Wednesday"
            );
        }
    }

    #[test]
    fn a_change_and_its_operation_commit_together_or_not_at_all() {
        let s = twin(None);
        let (ann, home) = (p("ann"), Place::default());
        let e = s
            .mem_remember(&ann, &home, Layer::Person, "Kept before", &opts())
            .unwrap();
        let m = s
            .mate_remember("helper", "global", "Pilot kept", None)
            .unwrap();
        s.conn
            .execute_batch("CREATE TRIGGER stop_ops BEFORE INSERT ON mem_ops BEGIN SELECT RAISE(ABORT, 'blocked'); END;")
            .unwrap();
        let before = exported(&s);
        let tries: Vec<Result<(), String>> = vec![
            s.mem_remember(&ann, &home, Layer::Person, "New", &opts())
                .map(drop),
            s.mem_remember(&ann, &home, Layer::Person, "Kept before", &opts())
                .map(drop),
            s.mem_edit(&ann, &home, e.id, "Changed").map(drop),
            s.mem_supersede(&ann, &home, e.id, "Corrected").map(drop),
            s.mem_forget(&ann, &home, e.id).map(drop),
            s.mate_remember("helper", "global", "Pilot new", None)
                .map(drop),
            s.mate_forget("helper", m.id)
                .map(drop)
                .map_err(|e| e.to_string()),
        ];
        for t in tries {
            assert!(t.unwrap_err().contains("blocked"));
        }
        assert_eq!(
            exported(&s),
            before,
            "nothing changed without its operation"
        );
        s.conn.execute_batch("DROP TRIGGER stop_ops;").unwrap();
        s.mem_edit(&ann, &home, e.id, "Changed").unwrap();
        assert_ne!(
            exported(&s),
            before,
            "control: the same change goes through with the log"
        );
    }

    #[test]
    fn notes_travel_with_portable_ids_and_land_in_the_other_devices_own_places() {
        let d = tmp_dir("portable");
        let git = |dir: std::path::PathBuf, url: &str| {
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::write(
                dir.join(".git").join("config"),
                format!("[remote \"origin\"]\n\turl = {url}\n"),
            )
            .unwrap();
            dir.to_string_lossy().into_owned()
        };
        let folder_a = git(
            d.join("a").join("widget"),
            "https://github.com/acme/widget.git",
        );
        let folder_b = git(
            d.join("b").join("work").join("cf"),
            "git@github.com:acme/widget.git",
        );
        let ann = p("ann");
        let a = Store::memory_db().unwrap();
        let wa = a.create_workspace("Acme", "ann").unwrap().id;
        let ta = a.create_thread("pricing", "claude", None).unwrap();
        let in_a = |project: Option<&str>, chat: Option<i64>| Place {
            workspace: Some(wa.clone()),
            project: project.map(str::to_string),
            chat,
            team: None,
        };
        a.mem_remember(
            &ann,
            &in_a(None, None),
            Layer::Workspace,
            "Acme ships on Fridays",
            &opts(),
        )
        .unwrap();
        a.mem_remember(
            &ann,
            &in_a(None, Some(ta)),
            Layer::Chat,
            "This chat is about pricing",
            &opts(),
        )
        .unwrap();
        a.mem_remember(
            &ann,
            &in_a(Some(&folder_a), None),
            Layer::Project,
            "The repo uses pnpm",
            &opts(),
        )
        .unwrap();
        a.mate_remember("helper", "global", "Ann wants short answers", Some(ta))
            .unwrap();
        // No local id leaves A: every place an operation names is portable (control: A's own tables hold them).
        let project_a = crate::matememory::project_scope(Some(&folder_a)).unwrap();
        let ids = [wa.clone(), ta.to_string(), "helper".into(), project_a];
        let mine: Vec<serde_json::Value> = a
            .mem_export()
            .unwrap()
            .entries
            .iter()
            .flat_map(|e| {
                [
                    e.owner.id().into(),
                    e.key.clone().into(),
                    e.origin.reference.clone().into(),
                ]
            })
            .collect();
        assert!(ids.iter().all(|i| mine.iter().any(|v| v == i)), "{mine:?}");
        for o in offered(&a) {
            let b: serde_json::Value = crate::json_from_str(&o.body).unwrap();
            for v in [&b["owner"], &b["key"], &b["home"], &b["origin"]["ref"]] {
                assert!(!ids.iter().any(|i| v == i), "{v} in {}", o.body);
            }
            if b["layer"] == "project" {
                assert_eq!(b["key"], "git:github.com/acme/widget");
            }
        }
        // B has its own ids for the same workspace, chat and Pilot (S8 will sync them; here they are bound).
        let b = Store::memory_db().unwrap();
        let wb = b.create_workspace("Team", "ann").unwrap().id;
        b.create_thread("other", "claude", None).unwrap();
        let tb = b.create_thread("pricing", "claude", None).unwrap();
        // New threads already own both keys. Bind the copy as sync does on receipt.
        let chat = a.sync_uid("chat", &ta.to_string()).unwrap();
        crate::memlayers::oplog::bind_thread(&b.conn, tb, &chat).unwrap();
        assert_eq!(b.thread_with_uid(&chat).unwrap(), Some(tb));
        for (kind, here, there) in [
            ("workspace", wa.clone(), wb.clone()),
            ("captain", "helper".into(), "watcher".to_string()),
        ] {
            let uid = a.sync_uid(kind, &here).unwrap();
            b.conn
                .execute(
                    "INSERT INTO sync_uids(kind,local,uid) VALUES(?1,?2,?3)",
                    [kind, &there, &uid],
                )
                .unwrap();
        }
        // A project needs no binding: B's clone has the same remote.
        assert_eq!(
            b.sync_uid("project", &folder_b).unwrap(),
            a.sync_uid("project", &folder_a).unwrap()
        );
        b.mem_apply(&offered(&a)).unwrap();
        let mut got: Vec<(String, String, String, Option<String>, String)> = b
            .mem_export()
            .unwrap()
            .entries
            .into_iter()
            .map(|e| {
                (
                    e.text,
                    e.owner.id().to_string(),
                    e.key,
                    e.home,
                    e.origin.reference,
                )
            })
            .collect();
        got.sort();
        let team = Some(wb.clone());
        let project_b = crate::matememory::project_scope(Some(&folder_b)).unwrap();
        let mut want = vec![
            (
                "Acme ships on Fridays".to_string(),
                "ann".to_string(),
                wb.clone(),
                team.clone(),
                String::new(),
            ),
            (
                "Ann wants short answers".into(),
                "watcher".into(),
                "watcher".into(),
                None,
                tb.to_string(),
            ),
            (
                "The repo uses pnpm".into(),
                "ann".into(),
                project_b,
                team.clone(),
                String::new(),
            ),
            (
                "This chat is about pricing".into(),
                "ann".into(),
                tb.to_string(),
                team,
                String::new(),
            ),
        ];
        want.sort();
        assert_eq!(got, want);
        let here = Place {
            workspace: Some(wb.clone()),
            project: Some(folder_b.clone()),
            chat: None,
            team: None,
        };
        let r = b.mem_recall(&ann, &here, "pnpm", 1000).unwrap();
        let matched: Vec<String> = r
            .picked
            .iter()
            .filter(|p| r.matched.contains(&p.entry.id))
            .map(|p| p.entry.text.clone())
            .collect();
        assert_eq!(
            matched,
            ["The repo uses pnpm"],
            "B's seat in its own clone finds A's project note"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_project_is_keyed_by_its_git_remote_and_a_folder_without_one_by_a_hash_of_its_path() {
        let d = tmp_dir("projkey");
        let repo = d.join("Repo");
        let git = repo.join(".git");
        std::fs::create_dir_all(git.join("worktrees").join("wt")).unwrap();
        std::fs::create_dir_all(repo.join("crates").join("core")).unwrap();
        std::fs::write(
            git.join("config"),
            "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://example.com/other/fork.git\n[remote \"origin\"]\n\turl = https://user:pw@GitHub.com:443/Acme/Widget.git/\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
        )
        .unwrap();
        let wt = d.join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(
            wt.join(".git"),
            format!("gitdir: {}\n", git.join("worktrees").join("wt").display()),
        )
        .unwrap();
        std::fs::write(
            git.join("worktrees").join("wt").join("commondir"),
            "../..\n",
        )
        .unwrap();
        let clone = d.join("clone");
        std::fs::create_dir_all(clone.join(".git")).unwrap();
        std::fs::write(
            clone.join(".git").join("config"),
            "[remote \"origin\"]\n\turl = ssh://git@github.com:22/acme/widget\n",
        )
        .unwrap();
        let key = "git:github.com/acme/widget";
        for f in [&repo, &wt, &clone] {
            assert_eq!(project_key(&f.to_string_lossy()), key, "{}", f.display());
        }
        let inner = repo.join("crates").join("core");
        assert_eq!(
            project_key(&inner.to_string_lossy()),
            format!("{key}#crates/core")
        );
        let plain = d.join("Plain Folder");
        std::fs::create_dir_all(&plain).unwrap();
        let k = project_key(&plain.to_string_lossy());
        assert!(
            k.starts_with("path:") && k.len() == 37 && !k.contains("plain"),
            "{k}"
        );
        let spelled = plain.to_string_lossy().replace('\\', "/").to_uppercase() + "/";
        assert_eq!(project_key(&spelled), k);
        assert_ne!(project_key(&d.join("Other").to_string_lossy()), k);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn git_identity_rejects_local_paths_even_with_a_colon_or_host() {
        let identities: Vec<_> = [
            "C:/qa/folders/demo.git",
            r"C:\qa\folders\demo.git",
            "d:folders/demo.git",
            "../folders/demo.git",
            "./folders/demo.git",
            "folders/demo.git",
            "folders/qa:demo.git",
            "/Users/qa/demo.git",
            "~/folders/demo.git",
            "//server/share/demo.git",
            "file:///Users/qa/demo.git",
            "file://localhost/Users/qa/demo.git",
            "FILE:/Users/qa/demo.git",
            "file:../folders/demo.git",
            "https:/folders/demo.git",
            "https:///folders/demo.git",
            "user:label@example.org/qa/demo.git",
            "https://example.org:bad/qa/demo.git",
            "helper::/folders/demo.git",
        ]
        .into_iter()
        .filter_map(crate::memlayers::git_remote_identity)
        .collect();
        assert!(identities.is_empty(), "{identities:?}");
    }

    #[test]
    fn git_identity_discards_query_and_fragment_before_normalizing() {
        for url in [
            "https://example.org/qa/demo.git?view=short#top",
            "https://example.org/qa/demo.git/#top",
            "git://example.org:9418/qa/demo.git",
            "ssh://git@example.org:22/qa/demo.git",
            "example.org:qa/demo.git",
        ] {
            assert_eq!(
                crate::memlayers::git_remote_identity(url).as_deref(),
                Some("example.org/qa/demo"),
                "{url}"
            );
        }
    }

    #[test]
    fn git_identity_uses_only_urls_in_named_remote_sections() {
        let dir = tmp_dir("remoteconfig");
        let git = dir.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        let key = |config: &str| {
            std::fs::write(git.join("config"), config).unwrap();
            project_key(&dir.to_string_lossy())
        };
        let local = key("");
        assert!(local.starts_with("path:"));
        let unrelated = "[submodule \"lib\"]\nurl = https://example.org/qa/lib.git\n";
        assert_eq!(key(unrelated), local);
        assert_eq!(
            key(&format!("{unrelated}[remote \"upstream\"]\nurl = https://example.org/qa/demo.git?view=short#top\n")),
            "git:example.org/qa/demo"
        );
        assert_eq!(
            key("[remote \"origin\"]\nfetch = refs/heads/*\n[remotehelper \"demo\"]\nurl = git@example.org:qa/lib.git\n"),
            local
        );
        assert_eq!(
            key("[remote \"origin\"]\nurl = C:/qa/folders/demo.git\n"),
            local
        );
        assert_eq!(
            key("[remote \"origin\"]\nurl = \"C:/qa/folders/demo.git\"\n"),
            local
        );
        assert_eq!(
            key("[Remote \"origin\"]\nURL = \"https://example.org/qa/demo.git\" ; mirror\n"),
            "git:example.org/qa/demo"
        );
        let fork = "[remote \"upstream\"]\nurl = https://github.com/team/demo.git\n";
        let origin = "[remote \"origin\"] # personal fork\nurl = git@github.com:Qa/Demo.git\n";
        assert_eq!(key(fork), "git:github.com/team/demo");
        assert_eq!(key(&format!("{fork}{origin}")), "git:github.com/qa/demo");
        assert_eq!(
            key(&format!("{fork}[remote \"origin\"]\nurl = ../demo.git\n")),
            local
        );
        assert_eq!(
            key("[core]\neditor = tool \\\n[remote \"origin\"]\nurl = https://example.org/qa/demo.git\n"),
            local
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// One repository however its remote is spelled (ssh, https with a user, port or `.git`, scp-like), and the
    /// repository of a project key whatever folder inside it. Another repository, or no URL, is not it.
    #[test]
    fn a_git_remote_in_every_spelling_is_one_repository() {
        use crate::memlayers::{git_remote_identity, project_repo};
        for url in [
            "git@github.com:Owner/Nova.git",
            "https://github.com/owner/nova",
            "https://user:pw@GitHub.com:443/owner/nova.git/",
            "ssh://git@github.com:22/owner/nova",
            "git@github.com:owner/nova",
        ] {
            assert_eq!(
                git_remote_identity(url).as_deref(),
                Some("github.com/owner/nova"),
                "{url}"
            );
        }
        assert_eq!(
            git_remote_identity("git@github.com:owner/other.git").as_deref(),
            Some("github.com/owner/other")
        );
        assert_eq!(git_remote_identity("not a url"), None);
        assert_eq!(git_remote_identity(""), None);
        assert_eq!(
            project_repo("git:github.com/owner/nova#crates/core"),
            "git:github.com/owner/nova"
        );
        assert_eq!(
            project_repo("git:github.com/owner/nova"),
            "git:github.com/owner/nova"
        );
        assert_eq!(project_repo("path:0123abcd"), "path:0123abcd");
    }

    #[test]
    fn a_device_takes_only_whole_unchanged_chains() {
        let devs = devices(3);
        let (a, b) = (&devs[0], &devs[1]);
        for t in ["one", "two", "three"] {
            a.mem_remember(&p("ann"), &Place::default(), Layer::Person, t, &opts())
                .unwrap();
        }
        let ops = offered(a);
        assert_eq!(ops.len(), 3);
        let refused = |o: Vec<MemOp>, why: &str| {
            let e = b.mem_apply(&o).unwrap_err();
            assert!(e.contains(why), "{e}");
            assert!(b.mem_vector().unwrap().is_empty());
        };
        refused(vec![ops[0].clone(), ops[2].clone()], "does not follow");
        let mut moved = ops.clone();
        moved[1].hlc += 1;
        refused(moved, "does not match its hash");
        let mut renamed = ops.clone();
        renamed[0].uid = "0".repeat(32);
        refused(renamed, "does not match its hash");
        let mut local = ops.clone();
        local.iter_mut().for_each(|o| o.device = "local".into());
        refused(local, "malformed");
        // A changed body is not a purged note's cut text: the chain waits there and what came before it is taken.
        let mut changed = ops.clone();
        changed[1].body = changed[1].body.replace("two", "TWO");
        assert_eq!(b.mem_apply(&changed).unwrap(), 1);
        assert_eq!(b.mem_vector().unwrap()[&a.mem_device().unwrap()], 1);
        assert_eq!(b.mem_apply(&ops).unwrap(), 2);
        assert_eq!(b.mem_apply(&ops).unwrap(), 0, "nothing twice");
        // A second store claiming A's device (a copied database) forks its chain: refused.
        let c = &devs[2];
        c.mem_device().unwrap();
        c.conn
            .execute(
                "UPDATE app_kv SET value=?1 WHERE key='sync.device'",
                [a.mem_device().unwrap()],
            )
            .unwrap();
        c.mem_remember(&p("ann"), &Place::default(), Layer::Person, "four", &opts())
            .unwrap();
        let e = b.mem_apply(&offered(c)).unwrap_err();
        assert!(e.contains("differs from the one held"), "{e}");
        // A device whose clock runs two days ahead: its chain waits until this clock catches up.
        let ahead = twin(Some(a));
        ahead
            .conn
            .execute(
                "INSERT INTO mem_ops(device,seq,hlc,uid,kind,parent,body,body_hash,prev_hash,hash)
                 VALUES('skewed',1,?1,'u','create','','{}','','','')",
                [(now() + 2 * 86_400_000) << 16],
            )
            .unwrap();
        ahead
            .mem_remember(&p("ann"), &Place::default(), Layer::Person, "five", &opts())
            .unwrap();
        let device = ahead.mem_device().unwrap();
        let future = ahead.mem_ops_since(&device, 0).unwrap();
        assert!(future[0].hlc >> 16 > now() + 86_400_000);
        assert_eq!(b.mem_apply(&future).unwrap(), 0);
        assert!(!b.mem_vector().unwrap().contains_key(&device));
    }

    #[test]
    fn a_device_only_note_logs_to_a_chain_no_other_device_is_offered() {
        let devs = devices(2);
        let (a, ann) = (&devs[0], p("ann"));
        a.mem_remember(
            &ann,
            &Place::default(),
            Layer::Person,
            "The wifi is slow",
            &opts(),
        )
        .unwrap();
        let only = MemOpts {
            local_only: true,
            ..opts()
        };
        let mine = a
            .mem_remember(
                &ann,
                &Place::default(),
                Layer::Person,
                "Private: the spare key is under the mat",
                &only,
            )
            .unwrap();
        a.mem_edit(
            &ann,
            &Place::default(),
            mine.id,
            "Private: the spare key moved",
        )
        .unwrap();
        let offer = crate::json_to_string(&offered(a)).unwrap();
        assert!(
            offer.contains("The wifi is slow"),
            "control: a shared note is offered"
        );
        assert!(
            !offer.contains("Private") && !offer.contains(&mine.uid),
            "{offer}"
        );
        assert_eq!(
            a.mem_vector().unwrap().into_keys().collect::<Vec<_>>(),
            [a.mem_device().unwrap()]
        );
        assert!(a.mem_ops_since("local", 0).unwrap().is_empty());
        assert_eq!(all_ops(a).iter().filter(|o| o.device == "local").count(), 2);
        let before = exported(a);
        a.mem_rebuild().unwrap();
        assert_eq!(exported(a), before, "this device's log still rebuilds it");
        devs[1].mem_apply(&offered(a)).unwrap();
        assert!(devs[1].mem_by_uid(&mine.uid).unwrap().is_none());
    }

    /// The device sync hears of each commit that grows the log (a change here, operations taken from another device)
    /// and of nothing else: not a change that was rolled back, not nothing new, not a write elsewhere in the store.
    #[test]
    fn a_commit_that_grows_the_op_log_calls_the_hook_once() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let mut devs = devices(2);
        let heard = std::sync::Arc::new(AtomicUsize::new(0));
        let h = heard.clone();
        devs[0]
            .on_mem_ops(move || {
                h.fetch_add(1, SeqCst);
            })
            .unwrap();
        let (a, b, ann) = (&devs[0], &devs[1], p("ann"));
        let count = || heard.load(SeqCst);
        let e = a
            .mem_remember(
                &ann,
                &Place::default(),
                Layer::Person,
                "The wifi is slow",
                &opts(),
            )
            .unwrap();
        assert_eq!(count(), 1);
        a.mem_edit(&ann, &Place::default(), e.id, "The wifi is fast now")
            .unwrap();
        assert_eq!(count(), 2);
        a.create_workspace("Garden", "ann").unwrap();
        assert_eq!(count(), 2, "a write elsewhere");
        for t in ["Bob owns billing", "Deploys on Friday"] {
            b.mem_remember(&ann, &Place::default(), Layer::Person, t, &opts())
                .unwrap();
        }
        let mut bad = offered(b);
        bad[1].hash = "0".repeat(64);
        assert!(a.mem_apply(&bad).is_err());
        a.create_workspace("Shed", "ann").unwrap();
        assert_eq!(
            count(),
            2,
            "the first operation went in, then all of it was rolled back"
        );
        assert_eq!(a.mem_apply(&offered(b)).unwrap(), 2);
        assert_eq!(count(), 3, "operations from another device, one commit");
        assert_eq!(a.mem_apply(&offered(b)).unwrap(), 0);
        assert_eq!(count(), 3, "nothing new");
    }

    #[test]
    fn a_store_from_before_the_op_log_replays_its_history_to_the_same_tables() {
        let d = tmp_dir("oplog40");
        let path = d.join("sequence.db");
        let (before, history) = {
            let s = Store::open(&path).unwrap();
            let w1 = s.create_workspace("Acme", "ann").unwrap().id;
            let (ann, home, at) = (p("ann"), Place::default(), Place::workspace(&w1));
            let bot = Who::Bot("helper".into());
            s.mem_set_home(&bot, None).unwrap();
            let a = s
                .mem_remember(&ann, &home, Layer::Person, "Deploys on Friday", &opts())
                .unwrap();
            s.mem_edit(&ann, &home, a.id, "Deploys on Thursday")
                .unwrap();
            s.mem_forget(&ann, &home, a.id).unwrap();
            s.mem_restore(&ann, &home, a.id).unwrap();
            s.mem_supersede(&ann, &home, a.id, "Deploys on Tuesday")
                .unwrap();
            let on = MemOpts {
                topic: "Pricing".into(),
                ..opts()
            };
            s.mem_remember(&ann, &at, Layer::Workspace, "Two tiers", &on)
                .unwrap();
            s.mem_remember(&ann, &at, Layer::Workspace, "Three tiers", &on)
                .unwrap();
            let pin = MemOpts { pinned: true, ..on };
            s.mem_remember(&ann, &at, Layer::Workspace, "Three tiers", &pin)
                .unwrap();
            let run = MemOpts {
                source: "run:7".into(),
                ..opts()
            };
            let r = s
                .mem_remember(&bot, &home, Layer::Bot, "Checked 3 PRs", &run)
                .unwrap();
            s.mem_review(&ann, &home, r.id, true).unwrap();
            s.mate_remember("helper", "global", "Ann wants short answers", None)
                .unwrap();
            let m = s
                .mate_remember("helper", "global", "Old habit", None)
                .unwrap();
            s.mate_forget("helper", m.id).unwrap();
            let only = MemOpts {
                local_only: true,
                ..opts()
            };
            s.mem_remember(&ann, &home, Layer::Person, "Spare key under the mat", &only)
                .unwrap();
            // The newest note purged, and its id taken again by the next one.
            let gone = s
                .mem_remember(&ann, &home, Layer::Person, "Old phone number", &opts())
                .unwrap();
            s.mem_forget(&ann, &home, gone.id).unwrap();
            assert_eq!(s.mem_purge_forgotten(i64::MAX / 4).unwrap(), 2);
            let next = s
                .mem_remember(&ann, &home, Layer::Person, "New phone number", &opts())
                .unwrap();
            assert_eq!(next.id, gone.id, "the id is taken again");
            let x = exported(&s);
            let n = s.mem_export().unwrap().history.len();
            // The store as schema 39 left it: no log, no portable ids, no device id.
            s.conn
                .execute_batch(
                    "DROP TABLE mem_ops; DROP TABLE sync_uids; DELETE FROM app_kv WHERE key='sync.device';
                     PRAGMA user_version=39;",
                )
                .unwrap();
            (x, n)
        };
        let s = Store::open(&path).unwrap();
        let version = |c: &rusqlite::Connection| {
            c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(version(&s.conn), crate::store::SCHEMA_VERSION);
        let bak = rusqlite::Connection::open(d.join("sequence.db.bak-v39")).unwrap();
        assert_eq!(
            version(&bak),
            39,
            "the pre-upgrade backup is the store before the log"
        );
        let logged = bak
            .prepare("SELECT 1 FROM sqlite_master WHERE name='mem_ops'")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(!logged);
        drop(bak);
        let ops = all_ops(&s);
        assert_eq!(ops.len(), history, "one operation per history row");
        assert_eq!(exported(&s), before, "the upgrade changed no note");
        s.mem_rebuild().unwrap();
        assert_eq!(exported(&s), before, "the log replays to the same tables");
        let other = Store::memory_db().unwrap();
        let shared = ops.iter().filter(|o| o.device != "local").count();
        assert_eq!(
            other.mem_apply(&offered(&s)).unwrap(),
            shared,
            "another device takes the whole chain"
        );
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Devices that take turns (each change made after hearing the others) fold what they take onto the tables as they
    /// are: no rebuild after the first take. Changes made apart, or an import, rebuild again. Either way the tables are
    /// the ones a rebuild of the log makes.
    #[test]
    fn operations_taken_in_turn_fold_onto_the_tables_without_a_rebuild() {
        use crate::memlayers::oplog::REBUILDS;
        let devs = devices(2);
        let rebuilds = || REBUILDS.with(|n| n.get());
        let take = |to: usize| {
            let before = rebuilds();
            let n = devs[to].mem_apply(&offered(&devs[1 - to])).unwrap();
            let folded = exported(&devs[to]);
            devs[to].mem_rebuild().unwrap();
            assert_eq!(exported(&devs[to]), folded, "the fold is the rebuild");
            (n, rebuilds() - before - 1)
        };
        change(&devs[0], 0, 0, 0);
        assert_eq!(take(1), (1, 1), "the first take rebuilds");
        change(&devs[1], 1, 1, 1);
        assert_eq!(take(0), (1, 1));
        // Every kind of change, made in turn: each take folds onto the tables.
        for (k, a) in [0u8, 2, 3, 4, 8, 5, 6, 7, 1, 4, 9, 0, 1, 2]
            .into_iter()
            .enumerate()
        {
            let (from, i) = (k % 2, k as u8);
            change(&devs[from], a, i, k as u8);
            let (n, rebuilt) = take(1 - from);
            assert!(n >= 1, "change {a} logged");
            assert_eq!(rebuilt, 0, "change {a} folded onto the tables");
        }
        assert_eq!(exported(&devs[0]), exported(&devs[1]));
        // Made apart: the side that takes the newer operation folds it; the other takes an older one and rebuilds. Two
        // changes in one millisecond tie on the clock, and the device id decides which is newer.
        change(&devs[0], 0, 3, 3);
        change(&devs[1], 0, 4, 4);
        let newest = |s: &Store| {
            all_ops(s)
                .into_iter()
                .map(|o| (o.hlc, o.device, o.seq))
                .max()
        };
        let older = usize::from(newest(&devs[0]) > newest(&devs[1]));
        assert_eq!(take(older).1, 0);
        assert_eq!(take(1 - older).1, 1);
        assert_eq!(exported(&devs[0]), exported(&devs[1]));
        // An import's rows keep the ids they came with: the next take rebuilds.
        let other = twin(Some(&devs[0]));
        change(&other, 0, 5, 5);
        devs[0].mem_import(&other.mem_export().unwrap()).unwrap();
        change(&devs[1], 0, 6, 0);
        assert_eq!(take(0).1, 1);
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The oracle for the fold onto the tables: whatever three devices change and take, in turns or apart, the
        /// tables after each take are the ones a rebuild of the log makes.
        #[test]
        fn a_fold_onto_the_tables_gives_what_a_rebuild_gives(
            script in proptest::collection::vec((0usize..3, 0u8..12, 0u8..8, 0u8..6), 1..40),
        ) {
            let devs = devices(3);
            for (d, a, i, j) in script {
                match a {
                    10 | 11 => {
                        let s = &devs[d];
                        s.mem_apply(&offered(&devs[(d + 1 + a as usize % 2) % 3])).unwrap();
                        let folded = exported(s);
                        s.mem_rebuild().unwrap();
                        prop_assert_eq!(exported(s), folded);
                    }
                    a => change(&devs[d], a, i, j),
                }
            }
        }
    }
}

/// A deterministic embedder for the semantic channel's tests (no model, nothing random): a fixed synonym map
/// canonicalizes a word and every canonical word gets its own axis, so a paraphrase that shares no word with its
/// note still shares directions with it.
struct SynEmbedder;

impl crate::memembed::Embedder for SynEmbedder {
    fn model(&self) -> &str {
        "syn-1"
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        Some(
            texts
                .iter()
                .map(|t| {
                    let mut v = [0.0f32; 64];
                    for w in t
                        .split(|c: char| !c.is_alphanumeric())
                        .map(str::to_lowercase)
                        .filter(|w| w.len() >= 3)
                    {
                        let c = match w.as_str() {
                            "ship" | "live" | "website" | "deploys" | "deployments" | "vercel"
                            | "production" => "deploy",
                            "clippy" | "style" | "refuses" => "lint",
                            _ => w.as_str(),
                        };
                        let h = c
                            .bytes()
                            .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                        v[(h % 64) as usize] += 1.0;
                    }
                    v.to_vec()
                })
                .collect(),
        )
    }
}

/// A store whose memory writes go through [`SynEmbedder`], plus the workspace its entries live in.
fn emb_setup() -> (Store, String) {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
    (s, w)
}

#[test]
fn a_paraphrase_finds_its_note_with_an_embedder() {
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    let id = s
        .mem_remember(
            &p("ann"),
            &at,
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &opts(),
        )
        .unwrap()
        .id;
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Lunch is at noon",
        &opts(),
    )
    .unwrap();
    let r = s
        .mem_recall(&p("ann"), &at, "ship the website live", 1000)
        .unwrap();
    assert_eq!(r.matched, vec![id]);
    let pick = r.picked.iter().find(|x| x.entry.id == id).unwrap();
    assert!(pick.why.contains("semantic"), "{}", pick.why);
    // The words alone find none of it: it is the channel that ranks the note.
    let t = Store::memory_db().unwrap();
    let w2 = t.create_workspace("Acme", "ann").unwrap().id;
    let at2 = Place::workspace(&w2);
    t.mem_remember(
        &p("ann"),
        &at2,
        Layer::Workspace,
        "Production deploys go through Vercel from the main branch",
        &opts(),
    )
    .unwrap();
    let r2 = t
        .mem_recall(&p("ann"), &at2, "ship the website live", 1000)
        .unwrap();
    assert!(r2.matched.is_empty());
}

#[test]
fn no_embedder_means_byte_identical_recall() {
    // The same notes on two stores; the second wrote them with an embedder set and switched it off before the
    // recall. With none set the recall reads exactly the lexical one, vectors stored or not.
    let build = |embed: bool| {
        let s = Store::memory_db().unwrap();
        let w = s.create_workspace("Acme", "ann").unwrap().id;
        if embed {
            s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
        }
        let at = Place::workspace(&w);
        for t in [
            "Acme deploys on Fridays",
            "The linter refuses warnings",
            "Lunch is at noon",
        ] {
            s.mem_remember(&p("ann"), &at, Layer::Workspace, t, &opts())
                .unwrap();
        }
        (s, at)
    };
    // Volatile fields (uids, timestamps, the home key) differ between two stores; the recall content does not.
    let norm = |r: Recall| -> Recall {
        let mut r = r;
        for x in &mut r.picked {
            x.entry.uid.clear();
            x.entry.home = None;
            x.entry.key.clear();
            x.entry.created_at = 0;
            x.entry.updated_at = 0;
            x.entry.uses = 0;
        }
        r
    };
    let (a, at_a) = build(false);
    let (b, at_b) = build(true);
    b.mem_set_embedder(None);
    let ra = norm(
        a.mem_recall(&p("ann"), &at_a, "deploy warnings", 1000)
            .unwrap(),
    );
    let rb = norm(
        b.mem_recall(&p("ann"), &at_b, "deploy warnings", 1000)
            .unwrap(),
    );
    assert_eq!(ra, rb);
}

#[test]
fn a_foreign_note_never_ranks_by_vector() {
    let (s, w1, w2, _w3) = setup();
    s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
    let mine = s
        .mem_remember(
            &p("ann"),
            &Place::workspace(&w1),
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &opts(),
        )
        .unwrap()
        .id;
    // The same note in another workspace: its vector matches the paraphrase just as well, but the seat may not
    // read it, so it must never be ranked, picked or even skipped into the reply.
    let foreign = s
        .mem_remember(
            &p("ann"),
            &Place::workspace(&w2),
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &opts(),
        )
        .unwrap()
        .id;
    let r = s
        .mem_recall(
            &p("ann"),
            &Place::workspace(&w1),
            "ship the website live",
            1000,
        )
        .unwrap();
    assert_eq!(r.matched, vec![mine]);
    assert!(!r.picked.iter().any(|x| x.entry.id == foreign));
    assert!(!r.skipped.iter().any(|x| x.id == foreign));
}

#[test]
fn a_forgotten_note_is_not_returned_by_vector() {
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    let id = s
        .mem_remember(
            &p("ann"),
            &at,
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &opts(),
        )
        .unwrap()
        .id;
    s.mem_forget(&p("ann"), &at, id).unwrap();
    let r = s
        .mem_recall(&p("ann"), &at, "ship the website live", 1000)
        .unwrap();
    assert!(!r.matched.contains(&id));
    assert!(!r.picked.iter().any(|x| x.entry.id == id));
    // Restored, the same query ranks it again: the vector was never deleted, only ignored while dead.
    s.mem_restore(&p("ann"), &at, id).unwrap();
    let r = s
        .mem_recall(&p("ann"), &at, "ship the website live", 1000)
        .unwrap();
    assert_eq!(r.matched, vec![id]);
}

/// The same fake model, but with the high floor a compressed-score model (nomic-embed-text) needs: a match under the
/// embedder's own floor must not rank, whatever the generic floor says.
struct StrictEmbedder;

impl crate::memembed::Embedder for StrictEmbedder {
    fn model(&self) -> &str {
        "syn-1"
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        SynEmbedder.embed(texts)
    }
    fn floor(&self) -> f32 {
        0.999
    }
}

#[test]
fn the_embedders_own_floor_decides_what_ranks() {
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Production deploys go through Vercel from the main branch",
        &opts(),
    )
    .unwrap();
    // The default floor lets the paraphrase through ...
    let r = s
        .mem_recall(&p("ann"), &at, "ship the website live", 1000)
        .unwrap();
    assert_eq!(r.matched.len(), 1);
    // ... a model that declares a higher floor drops it.
    s.mem_set_embedder(Some(std::sync::Arc::new(StrictEmbedder)));
    let r = s
        .mem_recall(&p("ann"), &at, "ship the website live", 1000)
        .unwrap();
    assert!(r.matched.is_empty(), "{:?}", r.matched);
}

#[test]
fn an_unrelated_query_still_abstains_with_an_embedder() {
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Production deploys go through Vercel from the main branch",
        &opts(),
    )
    .unwrap();
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "The linter refuses warnings",
        &opts(),
    )
    .unwrap();
    let r = s
        .mem_recall(&p("ann"), &at, "capital of France", 1000)
        .unwrap();
    assert!(r.matched.is_empty());
    assert!(r.picked.iter().all(|x| !x.why.contains("semantic")));
}

/// How many vectors `mem_vec` holds.
fn vec_count(s: &Store) -> i64 {
    s.conn
        .query_row("SELECT COUNT(*) FROM mem_vec", [], |r| r.get(0))
        .unwrap()
}

/// An embedder that records each call's batch size, so the backfill's batching is visible.
#[derive(Default)]
struct CountEmbedder(crate::sync::Mutex<Vec<usize>>);

impl crate::memembed::Embedder for CountEmbedder {
    fn model(&self) -> &str {
        "count-1"
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        self.0.lock().unwrap().push(texts.len());
        Some(texts.iter().map(|_| vec![1.0, 0.0]).collect())
    }
}

#[test]
fn backfill_embeds_only_entries_without_a_vector_and_respects_the_limit() {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    let at = Place::workspace(&w);
    // Written while the embedder was set, this entry already has its vector and is never redone.
    s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Production deploys go through Vercel",
        &opts(),
    )
    .unwrap();
    s.mem_set_embedder(None);
    for t in [
        "The linter refuses warnings",
        "Lunch is at noon",
        "Standup moved to ten",
        "Retro is on Friday",
    ] {
        s.mem_remember(&p("ann"), &at, Layer::Workspace, t, &opts())
            .unwrap();
    }
    assert_eq!(vec_count(&s), 1);
    s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
    assert_eq!(s.mem_backfill_vectors(3), 3);
    assert_eq!(vec_count(&s), 4);
    // The next run takes only what is left, then nothing.
    assert_eq!(s.mem_backfill_vectors(50), 1);
    assert_eq!(vec_count(&s), 5);
    assert_eq!(s.mem_backfill_vectors(50), 0);
}

#[test]
fn backfill_embeds_a_batch_of_16_per_call() {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    let at = Place::workspace(&w);
    for i in 0..20 {
        s.mem_remember(
            &p("ann"),
            &at,
            Layer::Workspace,
            &format!("note {i}"),
            &opts(),
        )
        .unwrap();
    }
    let x = std::sync::Arc::new(CountEmbedder::default());
    s.mem_set_embedder(Some(x.clone()));
    assert_eq!(s.mem_backfill_vectors(50), 20);
    assert_eq!(*x.0.lock().unwrap(), vec![16, 4]);
    assert_eq!(vec_count(&s), 20);
}

#[test]
fn backfill_with_no_embedder_does_nothing() {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    let at = Place::workspace(&w);
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Lunch is at noon",
        &opts(),
    )
    .unwrap();
    assert_eq!(s.mem_backfill_vectors(50), 0);
    assert_eq!(vec_count(&s), 0);
}

#[test]
fn backfill_skips_forgotten_entries() {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    let at = Place::workspace(&w);
    let gone = s
        .mem_remember(
            &p("ann"),
            &at,
            Layer::Workspace,
            "Production deploys go through Vercel",
            &opts(),
        )
        .unwrap()
        .id;
    s.mem_remember(
        &p("ann"),
        &at,
        Layer::Workspace,
        "Lunch is at noon",
        &opts(),
    )
    .unwrap();
    s.mem_forget(&p("ann"), &at, gone).unwrap();
    s.mem_set_embedder(Some(std::sync::Arc::new(SynEmbedder)));
    assert_eq!(s.mem_backfill_vectors(50), 1);
    assert_eq!(vec_count(&s), 1);
    // A forgotten entry is never given a vector, however often the backfill runs.
    assert_eq!(s.mem_backfill_vectors(50), 0);
    assert_eq!(vec_count(&s), 1);
}

/// Ticket 1555: the recall's exact output on a corpus touching every branch — person/workspace/chat layers,
/// pinned, matched (word, topic, alias), linked, recent, stale, superseded, unreviewed over cap, not related
/// and over budget. The meta-loading refactor must reproduce this fingerprint byte for byte.
fn fingerprint(r: &Recall) -> String {
    let p: Vec<(i64, &str)> = r
        .picked
        .iter()
        .map(|p| (p.entry.id, p.why.as_str()))
        .collect();
    let s: Vec<(i64, &str)> = r
        .skipped
        .iter()
        .map(|s| (s.id, s.reason.as_str()))
        .collect();
    format!("{p:?}|{s:?}|m{:?}|l{:?}", r.matched, r.linked)
}

#[test]
fn a_recall_fingerprint_is_stable_while_only_text_loading_changes() {
    let (s, w1, _w2, _w3) = setup();
    let ann = p("ann");
    let at = Place::chat(&w1, 7);
    let in_ws = |text: &str, o: &MemOpts| {
        s.mem_remember(&ann, &at, Layer::Workspace, text, o)
            .unwrap()
    };
    s.mem_remember(
        &ann,
        &at,
        Layer::Person,
        "Ann prefers short replies",
        &opts(),
    )
    .unwrap();
    in_ws(
        "Pin: never force-push to main",
        &MemOpts {
            pinned: true,
            ..opts()
        },
    );
    in_ws("Deploys run on Vercel from the main branch beacon", &opts());
    s.mem_remember(
        &ann,
        &at,
        Layer::Chat,
        "This chat decided: squash merges only cedar",
        &opts(),
    )
    .unwrap();
    in_ws(
        "The pricing page lives at /billing",
        &MemOpts {
            topic: "Billing".into(),
            aliases: "invoices payments".into(),
            ..opts()
        },
    );
    in_ws("housekeeping beacon cedar filing", &opts());
    in_ws(
        "yesterday's plan",
        &MemOpts {
            valid_until: Some(1),
            ..opts()
        },
    );
    let old = in_ws("Alpha runs on db0", &opts());
    s.mem_supersede(&ann, &at, old.id, "Alpha runs on db1")
        .unwrap();
    for i in 0..6 {
        in_ws(&format!("misc note {i}"), &opts());
    }
    s.mem_remember(
        &p("bob"),
        &at,
        Layer::Person,
        "Bob prefers long form",
        &opts(),
    )
    .unwrap();
    let q = "vercel squash invoices alpha";
    let r = s.mem_recall(&ann, &at, q, 1000).unwrap();
    assert!(r.picked.iter().all(|p| !p.entry.text.is_empty()));
    assert_eq!(
        fingerprint(&r),
        r#"[(2, "workspace layer; pinned"), (5, "workspace layer; matched invoices"), (4, "chat layer; matched squash"), (9, "workspace layer; matched alpha"), (3, "workspace layer; matched vercel"), (6, "workspace layer; linked via beacon, cedar"), (15, "workspace layer; recent"), (14, "workspace layer; recent"), (13, "workspace layer; recent"), (12, "workspace layer; recent"), (11, "workspace layer; recent")]|[(7, "stale"), (8, "superseded"), (10, "not related"), (1, "not related")]|m[5, 4, 9, 3]|l[6]"#
    );
    let tight = s.mem_recall(&ann, &at, q, 10).unwrap();
    assert_eq!(
        fingerprint(&tight),
        r#"[(9, "workspace layer; matched alpha")]|[(7, "stale"), (8, "superseded"), (2, "over budget"), (5, "over budget"), (4, "over budget"), (3, "over budget"), (6, "over budget"), (15, "over budget"), (14, "over budget"), (13, "over budget"), (12, "over budget"), (11, "over budget"), (10, "over budget"), (1, "over budget")]|m[5, 4, 9, 3]|l[6]"#
    );
    // A bot's seat: granted the workspace layer, its own bot layer holds unreviewed run notes over the cap.
    let bot = Who::Bot("helper".into());
    let at_bot = Place::chat(&w1, 42);
    s.mem_set_home(&bot, Some(&w1)).unwrap();
    s.mem_grant("ann", "helper", &Place::workspace(&w1), Layer::Workspace)
        .unwrap();
    for i in 0..22 {
        s.mem_remember(
            &bot,
            &at_bot,
            Layer::Bot,
            &format!("run note {i}"),
            &MemOpts {
                source: "run:9".into(),
                ..opts()
            },
        )
        .unwrap();
    }
    let rb = s.mem_recall(&bot, &at_bot, q, 1000).unwrap();
    assert!(rb.picked.iter().all(|p| !p.entry.text.is_empty()));
    assert_eq!(
        fingerprint(&rb),
        r#"[(2, "workspace layer; pinned"), (9, "workspace layer; matched alpha"), (5, "workspace layer; matched invoices"), (3, "workspace layer; matched vercel"), (15, "workspace layer; recent"), (14, "workspace layer; recent"), (13, "workspace layer; recent"), (12, "workspace layer; recent"), (11, "workspace layer; recent"), (38, "bot layer; unverified; recent"), (37, "bot layer; unverified; recent"), (36, "bot layer; unverified; recent"), (35, "bot layer; unverified; recent"), (34, "bot layer; unverified; recent")]|[(7, "stale"), (8, "superseded"), (18, "unverified over cap"), (17, "unverified over cap"), (10, "not related"), (6, "not related"), (33, "not related"), (32, "not related"), (31, "not related"), (30, "not related"), (29, "not related"), (28, "not related"), (27, "not related"), (26, "not related"), (25, "not related"), (24, "not related"), (23, "not related"), (22, "not related"), (21, "not related"), (20, "not related"), (19, "not related")]|m[9, 5, 3]|l[]"#
    );
}

/// A message written on one computer reaches another through the log: the offer sweep logs it (S10's append-only
/// union), the fold materializes its thread from the body the op carried, and a second pass adds nothing.
#[test]
fn a_message_written_here_lands_on_the_other_computer_through_the_log() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let t = a.create_thread("Inbox", "claude", None).unwrap();
    a.add_message(t, "user", "text", "hello from the laptop")
        .unwrap();
    a.add_message(t, "agent", "text", "and the reply").unwrap();

    let device = a.mem_device().unwrap();
    let ops = a.mem_ops_since(&device, 0).unwrap();
    assert_eq!(
        ops.iter().filter(|o| o.kind == "msg").count(),
        2,
        "the offer swept the messages into the log"
    );
    assert_eq!(b.mem_apply(&ops).unwrap(), ops.len());

    let landed: Vec<(String, String)> = b
        .conn
        .prepare("SELECT role, body FROM messages ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        landed,
        vec![
            ("user".to_string(), "hello from the laptop".to_string()),
            ("agent".to_string(), "and the reply".to_string())
        ]
    );
    let thread: (String, String) = b
        .conn
        .query_row("SELECT title, agent FROM threads", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(
        thread,
        ("Inbox".to_string(), "claude".to_string()),
        "the thread materialized from the op's body"
    );

    // Folding the same log again adds nothing: the uid dedupes the union.
    b.mem_apply(&ops).unwrap();
    let n: i64 = b
        .conn
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}

/// Messages and threads from before the log join the chain the next time it offers: a row without a uid is minted
/// and logged by the sweep, exactly once.
#[test]
fn a_message_from_before_the_log_joins_at_the_first_offer() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Old", "claude", None).unwrap();
    s.conn
        .execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text','written before',5)", [t])
        .unwrap();
    let device = s.mem_device().unwrap();
    assert_eq!(
        s.mem_ops_since(&device, 0)
            .unwrap()
            .iter()
            .filter(|o| o.kind == "msg")
            .count(),
        1
    );
    let uid: Option<String> = s
        .conn
        .query_row("SELECT uid FROM messages WHERE id=1", [], |r| r.get(0))
        .unwrap();
    assert!(uid.is_some(), "the sweep minted it");
    assert_eq!(
        s.mem_ops_since(&device, 0)
            .unwrap()
            .iter()
            .filter(|o| o.kind == "msg")
            .count(),
        1,
        "once only"
    );
}

/// What an `app_kv` settings document holds (the fold writes JSON objects there).
fn kv_doc(s: &Store, key: &str) -> serde_json::Value {
    s.conn
        .query_row("SELECT value FROM app_kv WHERE key=?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .unwrap()
        .map(|v| crate::json_from_str(&v).unwrap())
        .unwrap_or(serde_json::Value::Null)
}

#[test]
fn a_setting_written_here_lands_on_the_other_computer_through_the_log() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let dev_a = a.mem_device().unwrap();
    let dev_b = b.mem_device().unwrap();
    a.app_settings_set(
        None,
        &json!({"theme":"dark","sandbox":"docker","daily_spend_limit":20,"tools_enabled":{"gmail":true}}),
    )
    .unwrap();
    a.privacy_set(&json!({"delete_after_days":30})).unwrap();
    a.notify_settings_set(&json!({"quiet":{"on":true}}))
        .unwrap();
    let ops = a.mem_ops_since(&dev_a, 0).unwrap();
    let prefs: Vec<_> = ops.iter().filter(|o| o.kind == "pref").collect();
    assert_eq!(
        prefs.len(),
        3,
        "main, privacy and notify each logged one op"
    );
    for (i, o) in prefs.iter().enumerate() {
        assert_eq!(o.device, dev_a);
        assert_eq!(o.seq, (i + 1) as i64, "a gap-free chain per device");
    }
    let main_body: serde_json::Value = crate::json_from_str(
        &prefs
            .iter()
            .find(|o| o.body.contains("settings.main"))
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(main_body["patch"]["theme"], "dark");
    assert!(
        main_body["patch"].get("sandbox").is_none(),
        "a machine value never leaves this computer: {main_body}"
    );
    b.mem_apply(&ops).unwrap();
    assert_eq!(kv_doc(&b, "settings.main")["theme"], "dark");
    assert_eq!(kv_doc(&b, "settings.main")["daily_spend_limit"], 20);
    assert_eq!(kv_doc(&b, "settings.main")["tools_enabled"]["gmail"], true);
    assert_eq!(
        kv_doc(&b, "settings.privacy")["delete_after_days"],
        30,
        "a partial patch still stores a whole settings document"
    );
    assert_eq!(kv_doc(&b, "settings.notify")["quiet"]["on"], true);
    // The other computer's own machine fields were never in the op, so its sandbox stays.
    b.app_settings_set(None, &json!({"sandbox":"b-box"}))
        .unwrap();
    assert_eq!(kv_doc(&b, "settings.main")["sandbox"], "b-box");
    // Reapplying the same ops changes nothing (idempotent).
    let ops2 = a.mem_ops_since(&dev_a, 0).unwrap();
    b.mem_apply(&ops2).unwrap();
    assert_eq!(kv_doc(&b, "settings.main")["sandbox"], "b-box");
    let _ = dev_b;
}

#[test]
fn settings_written_on_both_computers_converge_in_the_log() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let dev_a = a.mem_device().unwrap();
    let dev_b = b.mem_device().unwrap();
    a.app_settings_set(None, &json!({"theme":"dark","language":"de"}))
        .unwrap();
    b.app_settings_set(None, &json!({"theme":"light","accent":"purple"}))
        .unwrap();
    let ops_a = a.mem_ops_since(&dev_a, 0).unwrap();
    let ops_b = b.mem_ops_since(&dev_b, 0).unwrap();
    a.mem_apply(&ops_b).unwrap();
    b.mem_apply(&ops_a).unwrap();
    // Fold order is (hlc, device, seq): both stores land on the same document whatever the delivery order.
    assert_eq!(kv_doc(&a, "settings.main"), kv_doc(&b, "settings.main"));
    let doc = kv_doc(&a, "settings.main");
    assert!(doc["theme"] == "dark" || doc["theme"] == "light");
    assert_eq!(doc["language"], "de", "disjoint fields merge, neither wins");
    assert_eq!(doc["accent"], "purple");
}

#[test]
fn a_settings_reset_lands_on_the_other_computer_keeping_its_machine_fields() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let dev_a = a.mem_device().unwrap();
    let dev_b = b.mem_device().unwrap();
    a.app_settings_set(None, &json!({"theme":"dark"})).unwrap();
    let first = a.mem_ops_since(&dev_a, 0).unwrap();
    let head = first.iter().map(|o| o.seq).max().unwrap();
    b.mem_apply(&first).unwrap();
    assert_eq!(kv_doc(&b, "settings.main")["theme"], "dark");
    b.app_settings_set(None, &json!({"sandbox":"b-box"}))
        .unwrap();
    a.settings_reset().unwrap();
    let next = a.mem_ops_since(&dev_a, head).unwrap();
    b.mem_apply(&next).unwrap();
    assert_eq!(
        kv_doc(&b, "settings.main"),
        json!({"sandbox":"b-box"}),
        "the reset dropped the synced fields and kept this machine's own"
    );
    let _ = dev_b;
}

#[test]
fn a_setting_from_before_the_log_joins_at_the_first_offer() {
    let s = Store::memory_db().unwrap();
    let dev = s.mem_device().unwrap();
    s.conn
        .execute(
            "INSERT INTO app_kv(key,value) VALUES('settings.main','{\"theme\":\"dark\",\"sandbox\":\"mine\"}')",
            [],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO app_kv(key,value) VALUES('settings.setup','{\"done\":true}')",
            [],
        )
        .unwrap();
    let ops = s.mem_ops_since(&dev, 0).unwrap();
    let prefs: Vec<_> = ops.iter().filter(|o| o.kind == "pref").collect();
    assert_eq!(prefs.len(), 1, "only settings.main was pending");
    let body: serde_json::Value = crate::json_from_str(&prefs[0].body).unwrap();
    assert_eq!(body["patch"]["theme"], "dark");
    assert!(
        body["patch"].get("sandbox").is_none(),
        "the sweep strips machine fields too"
    );
    assert_eq!(
        s.mem_ops_since(&dev, 0)
            .unwrap()
            .iter()
            .filter(|o| o.kind == "pref")
            .count(),
        1,
        "once only, and settings.setup never joins the log"
    );
}

#[test]
fn every_settings_key_is_classified() {
    for (key, _) in crate::settings::KEYS {
        let synced = crate::memlayers::oplog::SYNCED
            .iter()
            .find(|(d, _)| *d == "settings.main")
            .unwrap()
            .1
            .contains(&key);
        let local = crate::memlayers::oplog::LOCAL_KEYS.contains(&key);
        assert!(
            synced ^ local,
            "{key} is portable or machine-bound, not both or neither"
        );
    }
    // The notify and privacy writers patch fields; the whitelist must cover each of them.
    for (doc, fields) in [
        (
            "settings.notify",
            crate::memlayers::oplog::SYNCED[1].1.to_vec(),
        ),
        (
            "settings.privacy",
            crate::memlayers::oplog::SYNCED[2].1.to_vec(),
        ),
    ] {
        let produced = match doc {
            "settings.notify" => serde_json::to_value(crate::notify::NotifySettings::default()),
            _ => serde_json::to_value(crate::privacy::Privacy::default()),
        }
        .unwrap();
        for k in produced.as_object().unwrap().keys() {
            assert!(
                fields.contains(&k.as_str()),
                "{doc} writes {k}; SYNCED must name it"
            );
        }
    }
}

// — Team workspace memory (S10): the chat's brain every machine materializes —

#[test]
fn team_notes_materialize_once_and_read_at_the_chat_seat() {
    let s = Store::memory_db().unwrap();
    let me = crate::memlayers::Who::Person("me".into());
    let seat = crate::memlayers::Place {
        team: Some("dev-chat".into()),
        ..Default::default()
    };
    // One couriered note, applied in host order, dedupes on replay.
    assert!(s
        .mem_team_note("dev-chat", "tn:ana:1", "ana", "deploy", "Friday 10am", 10)
        .unwrap());
    assert!(!s
        .mem_team_note("dev-chat", "tn:ana:1", "ana", "deploy", "Friday 10am", 11)
        .unwrap());
    let found = s.mem_search(&me, &seat, "deploy").unwrap();
    assert_eq!(found.len(), 1);
    let (e, _) = &found[0];
    assert_eq!(
        (e.layer, e.key.as_str(), e.text.as_str()),
        (crate::memlayers::Layer::Chat, "dev-chat", "Friday 10am")
    );
    // A seat without the chat never sees its brain.
    let other = crate::memlayers::Place::default();
    assert!(s.mem_search(&me, &other, "deploy").unwrap().is_empty());
}

#[test]
fn the_team_outbox_keeps_unsent_notes() {
    let s = Store::memory_db().unwrap();
    let a = s.mem_team_queue("dev-chat", "one", "first", 1).unwrap();
    let b = s.mem_team_queue("dev-chat", "", "second", 2).unwrap();
    assert_eq!(
        s.mem_team_pending("dev-chat").unwrap(),
        vec![
            (a, "one".into(), "first".into()),
            (b, String::new(), "second".into())
        ]
    );
    s.mem_team_sent(a).unwrap();
    assert_eq!(
        s.mem_team_pending("dev-chat").unwrap(),
        vec![(b, String::new(), "second".into())]
    );
    // Another chat's queue is its own.
    assert!(s.mem_team_pending("dev-other").unwrap().is_empty());
}

/// A note queued by another process (the seqd harness) cannot reach the app's pump notify: the store
/// leaves a sentinel next to its file that the pump's watcher wakes on (review MUST3).
#[test]
fn a_queued_team_note_leaves_a_sentinel_the_pump_can_watch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("seq.db");
    let s = Store::open(&path).unwrap();
    s.mem_team_queue("dev-chat", "one", "first", 1).unwrap();
    let sentinel = std::path::PathBuf::from(format!("{}.team-outbox", path.display()));
    assert!(
        sentinel.is_file(),
        "the outbox sentinel exists: {sentinel:?}"
    );
}

#[test]
fn provenance_proves_a_logged_note_and_names_an_edit_or_a_link_that_skipped_the_log() {
    let (s, w1, _, _) = setup();
    let ann = p("ann");
    let at = Place::workspace(&w1);
    let a = s
        .mem_remember(
            &ann,
            &at,
            Layer::Person,
            "Ann's sister lives in Lisbon",
            &opts(),
        )
        .unwrap();
    let b = s
        .mem_remember(
            &ann,
            &at,
            Layer::Person,
            "Ann prefers window seats",
            &opts(),
        )
        .unwrap();
    let c = s
        .mem_remember(
            &ann,
            &at,
            Layer::Person,
            "Ann's laptop is a 14 inch one",
            &opts(),
        )
        .unwrap();
    let state = |s: &Store, id: i64| s.mem_provenance(&[id]).unwrap()[0].state;
    let all = s.mem_provenance(&[a.id, b.id, c.id]).unwrap();
    assert!(all.iter().all(|p| p.state == "verified"), "{all:?}");
    assert_eq!(all[0].by, ann.label());
    assert!(all[0].seq >= 1 && all[0].hash.len() == 64);

    // An edit through the store logs a new operation: the new text verifies.
    s.mem_edit(&ann, &at, a.id, "Ann's sister lives in Porto")
        .unwrap();
    assert_eq!(state(&s, a.id), "verified");

    // A write that skips the log: the chain still holds, the text is not what it logged.
    s.conn
        .execute(
            "UPDATE mem_entries SET text='Ann prefers aisle seats' WHERE id=?1",
            [b.id],
        )
        .unwrap();
    assert_eq!(state(&s, b.id), "altered");

    // A forged link early in the chain breaks every note logged at or after it.
    s.conn
        .execute("UPDATE mem_ops SET prev_hash='00' WHERE seq=2", [])
        .unwrap();
    assert_eq!(state(&s, c.id), "broken");
    // An entry with no operation at all.
    s.conn
        .execute("DELETE FROM mem_ops WHERE uid=?1", [&c.uid])
        .unwrap();
    assert_eq!(state(&s, c.id), "unlogged");
}

/// A Pilot's search page (`mem_search_page`) is `mem_search` filtered and cut, in the same order: the first `limit`
/// entries `keep` takes, with their text, and nothing past them.
#[test]
fn a_search_page_is_the_search_filtered_and_cut_in_order() {
    let s = Store::memory_db().unwrap();
    let me = crate::memlayers::Who::Person("me".into());
    let place = crate::memlayers::Place::default();
    for i in 0..12 {
        let text = format!("deploy note {i}: {}", "staging ".repeat(i % 4 + 1));
        s.mem_remember(&me, &place, Layer::Person, &text, &MemOpts::default())
            .unwrap();
    }
    let all = s.mem_search(&me, &place, "deploy staging").unwrap();
    assert_eq!(all.len(), 12);
    let odd = |e: &MemEntry| e.id % 2 == 1;
    let page = s
        .mem_search_page(&me, &place, "deploy staging", odd, 4)
        .unwrap();
    let want: Vec<(i64, String)> = all
        .iter()
        .filter(|(e, _)| odd(e))
        .take(4)
        .map(|(e, _)| (e.id, e.text.clone()))
        .collect();
    let got: Vec<(i64, String)> = page.iter().map(|(e, _)| (e.id, e.text.clone())).collect();
    assert_eq!(got, want);
    assert!(
        got.iter().all(|(_, t)| t.starts_with("deploy note")),
        "text loads for the page"
    );
    let none = s
        .mem_search_page(&me, &place, "deploy staging", |_| true, 0)
        .unwrap();
    assert!(none.is_empty());
}

/// The semantic channel keeps decoded vectors between turns (`memembed::Vectors`) and must still see a re-embed: the
/// newest note's vector is replaced in place (an `INSERT OR REPLACE` that can reuse its rowid), and the next recall
/// ranks by the new vector, then by the old one again once it is put back; a removed vector leaves the ranking.
#[test]
fn the_vector_cache_follows_a_re_embed_and_a_removal() {
    use crate::memembed::Embedder;
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    let e = s
        .mem_remember(
            &p("ann"),
            &at,
            Layer::Workspace,
            "Production deploys go through Vercel from the main branch",
            &opts(),
        )
        .unwrap();
    let matched = |q: &str| s.mem_recall(&p("ann"), &at, q, 1000).unwrap().matched;
    assert_eq!(matched("ship the website live"), vec![e.id], "cache filled");
    let put = |text: &str| {
        let v = SynEmbedder.embed(&[text.to_string()]).unwrap().remove(0);
        s.conn
            .execute(
                "INSERT OR REPLACE INTO mem_vec(uid,model,dim,vec) VALUES(?1,?2,?3,?4)",
                rusqlite::params![
                    e.uid,
                    SynEmbedder.model(),
                    v.len() as i64,
                    crate::memembed::to_bytes(&v)
                ],
            )
            .unwrap();
    };
    put("bananas and oranges at the market");
    assert!(
        matched("ship the website live").is_empty(),
        "the old vector is gone"
    );
    assert_eq!(
        matched("bananas oranges market"),
        vec![e.id],
        "the new one ranks"
    );
    put("Production deploys go through Vercel from the main branch");
    assert_eq!(matched("ship the website live"), vec![e.id], "and back");
    s.conn
        .execute("DELETE FROM mem_vec WHERE uid=?1", [&e.uid])
        .unwrap();
    assert!(
        matched("ship the website live").is_empty(),
        "a removed vector ranks nothing"
    );
}

/// The plan SQLite picks for `sql`, one detail line per step.
fn plan(s: &Store, sql: &str, n: usize) -> String {
    let mut st = s
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let args: Vec<rusqlite::types::Value> = (0..n).map(|_| rusqlite::types::Value::Null).collect();
    st.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_write_finds_its_repeat_and_the_purge_finds_due_entries_by_index_not_by_scan() {
    let s = Store::memory_db().unwrap();
    // Every write runs both: a scan of each makes filling a store of n entries cost n^2 (5000 took 22 s).
    let same = plan(&s, SAME_TEXT, 6);
    assert!(same.contains("USING INDEX mem_entries_same"), "{same}");
    let due = plan(&s, durable::PURGE_DUE, 1);
    assert!(due.contains("USING INDEX mem_entries_deleted"), "{due}");
    // Control: the same plan read for a query no index serves says SCAN, so the checks above can fail.
    let scan = plan(&s, "SELECT id FROM mem_entries WHERE source=?1", 1);
    assert!(scan.contains("SCAN mem_entries"), "{scan}");
}

/// What a thread reads as: consecutive agent text rows joined (as the chat draws them), one string per reply.
fn replies(s: &Store, t: i64) -> Vec<String> {
    let rows: Vec<(String, String, String)> = s
        .conn
        .prepare("SELECT role, kind, body FROM messages WHERE thread_id=?1 ORDER BY id")
        .unwrap()
        .query_map([t], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let mut out: Vec<String> = vec![];
    let mut open = false;
    for (role, kind, body) in rows {
        match (role.as_str(), kind.as_str(), crate::json_from_str(&body)) {
            ("agent", "text", Ok(crate::AgentEvent::Text { delta, .. })) => {
                if open {
                    out.last_mut().unwrap().push_str(&delta);
                } else {
                    out.push(delta);
                }
                open = true;
            }
            _ => open = false,
        }
    }
    out
}

/// P0: a turn's answer showed the earlier turns' text glued on, each missing its last
/// piece ("…answer “helloHello! … work onHi! …"). A reply streams as one row per delta, each logged for sync, and the
/// fold at its end keeps one row and deletes the rest; the append-only log still carried the deleted rows, so the next
/// replay put them back after the newest turn. An open reply's rows now join the log only once the fold has run.
#[test]
fn two_streamed_turns_read_once_each_after_the_log_replays() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let t = a.create_thread("Tester", "codex", None).unwrap();
    let turns = [
        ("r1", "hello", ["Hello", "!", " What", " now", "?"]),
        ("r2", "hi", ["Hi", "!", " Ready", " when", " you are."]),
    ];
    let mut want = vec![];
    for (run, ask, deltas) in turns {
        a.add_run_message(run, t, "user", "text", ask).unwrap();
        for d in deltas {
            // One batch per delta, as a slow stream lands, so the fold has rows to join.
            a.add_run_text_events(run, t, &[d.to_string()]).unwrap();
        }
        a.record_run_event_id(
            run,
            t,
            "codex",
            "2026-11-23",
            &crate::AgentEvent::Done {
                summary: String::new(),
            },
        )
        .unwrap();
        want.push(deltas.concat());
    }
    assert_eq!(replies(&a, t), want, "each turn folded to its own reply");

    // The same two turns written one event at a time (`record_event`, a run-less pump) fold and log the same way.
    let one = a.create_thread("One by one", "codex", None).unwrap();
    for (_, ask, deltas) in turns {
        a.add_message(one, "user", "text", ask).unwrap();
        for d in deltas {
            a.record_event(
                one,
                "codex",
                "2026-11-23",
                &crate::AgentEvent::Text {
                    delta: d.to_string(),
                    phase: None,
                },
            )
            .unwrap();
        }
        a.record_event(
            one,
            "codex",
            "2026-11-23",
            &crate::AgentEvent::Done {
                summary: String::new(),
            },
        )
        .unwrap();
    }
    assert_eq!(
        replies(&a, one),
        want,
        "one event at a time, each turn folded to its own reply"
    );

    // This device replays its own log (an out-of-order merge rebuilds from it).
    super::oplog::rebuild(&a.conn).unwrap();
    assert_eq!(replies(&a, t), want, "the replay puts no folded piece back");
    assert_eq!(replies(&a, one), want, "on either write path");

    // The other computer reads each reply whole, once.
    let device = a.mem_device().unwrap();
    let ops = a.mem_ops_since(&device, 0).unwrap();
    b.mem_apply(&ops).unwrap();
    let ids: Vec<i64> = b
        .conn
        .prepare("SELECT id FROM threads ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(ids.len(), 2);
    for tb in ids {
        assert_eq!(replies(&b, tb), want);
    }
}

fn pilot(v: serde_json::Value) -> crate::teammates::Teammate {
    serde_json::from_value(v).unwrap()
}

#[test]
fn pilots_made_on_one_computer_show_on_the_other_and_edits_flow_back() {
    let a = Store::memory_db().unwrap();
    let mut b = Store::memory_db().unwrap();
    let (dev_a, dev_b) = (a.mem_device().unwrap(), b.mem_device().unwrap());
    let seen = std::sync::Arc::new(crate::sync::Mutex::new(vec![]));
    let saw = seen.clone();
    b.set_change_hook(move |c| saw.lock().unwrap().push(c.clone()));
    let key = "ab".repeat(32);
    a.put_teammate(&pilot(
        json!({"id":"ada","name":"Ada","agent":"claude","role":"Writer","sandbox":"a-box"}),
    ))
    .unwrap();
    // A device stand-in runs on another computer: it stays where it was made, and one here is never replaced.
    a.put_teammate(&pilot(
        json!({"id":"desk","name":"Desk","agent":"claude","device":{"key":key,"name":"Desk"}}),
    ))
    .unwrap();
    a.put_teammate(&pilot(json!({"id":"scout","name":"Scout","agent":"codex"})))
        .unwrap();
    b.put_teammate(&pilot(
        json!({"id":"scout","name":"Scout","agent":"claude","device":{"key":key,"name":"Laptop"}}),
    ))
    .unwrap();
    let ops = a.mem_ops_since(&dev_a, 0).unwrap();
    assert!(
        ops.iter()
            .all(|o| !o.body.contains("a-box") && !o.body.contains(&key)),
        "where a Pilot runs names this machine"
    );
    b.mem_apply(&ops).unwrap();
    let got = b
        .teammate("ada")
        .unwrap()
        .expect("the Pilot made on A is on B");
    assert_eq!((got.name.as_str(), got.role.as_str()), ("Ada", "Writer"));
    assert_eq!(got.pilot.sandbox, None, "A's sandbox stays on A");
    assert!(
        b.teammate("desk").unwrap().is_none(),
        "a device stand-in never travels"
    );
    assert_eq!(
        b.teammate("scout").unwrap().unwrap().device.map(|d| d.name),
        Some("Laptop".into()),
        "B's own stand-in stays"
    );
    assert!(
        seen.lock()
            .unwrap()
            .contains(&crate::changes::Change::Pilots),
        "the Pilots page reads again"
    );

    // B sets its own sandbox, then edits: the edit reaches A and each keeps its own sandbox.
    let mut on_b = got.clone();
    on_b.pilot.sandbox = Some("b-box".into());
    b.put_teammate(&on_b).unwrap();
    on_b.role = "Editor".into();
    on_b.pilot.paused = true;
    b.put_teammate(&on_b).unwrap();
    a.mem_apply(&b.mem_ops_since(&dev_b, 0).unwrap()).unwrap();
    let back = a.teammate("ada").unwrap().unwrap();
    assert_eq!(back.role, "Editor", "the edit made on B reached A");
    assert!(back.pilot.paused);
    assert_eq!(back.pilot.sandbox.as_deref(), Some("a-box"));
    let on_b = b.teammate("ada").unwrap().unwrap();
    assert_eq!(on_b.pilot.sandbox.as_deref(), Some("b-box"));
    assert_eq!(on_b.role, "Editor");

    // A removal travels as a tombstone, and the same ops again change nothing.
    a.remove_teammate("ada").unwrap();
    let ops = a.mem_ops_since(&dev_a, 0).unwrap();
    b.mem_apply(&ops).unwrap();
    assert!(
        b.teammate("ada").unwrap().is_none(),
        "removed on A, gone on B"
    );
    assert_eq!(b.mem_apply(&ops).unwrap(), 0);
    assert!(b.teammate("ada").unwrap().is_none());
    assert_eq!(b.teammate("scout").unwrap().unwrap().agent, "claude");
}

#[test]
fn a_pilot_from_before_the_log_joins_at_the_first_offer() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let dev = a.mem_device().unwrap();
    a.conn
        .execute(
            "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('old',?1,1,1)",
            [r#"{"id":"old","name":"Old","agent":"codex","sandbox":"mine"}"#],
        )
        .unwrap();
    let ops = a.mem_ops_since(&dev, 0).unwrap();
    let logged: Vec<_> = ops.iter().filter(|o| o.kind == "pilot").collect();
    assert_eq!(logged.len(), 1, "the stored Pilot joined the log");
    assert!(!logged[0].body.contains("mine"));
    assert_eq!(a.mem_ops_since(&dev, 0).unwrap().len(), ops.len(), "once");
    b.mem_apply(&ops).unwrap();
    assert_eq!(b.teammate("old").unwrap().unwrap().agent, "codex");
}

/// Memory page round 3: a thread the person's turns run in, and a Personal note of theirs per text.
fn turn_setup(notes: &[&str]) -> (Store, i64, Vec<i64>) {
    let s = Store::memory_db().unwrap();
    let t = s
        .create_thread_as("Chat", "claude", None, "chat", None)
        .unwrap();
    let ids = notes
        .iter()
        .map(|n| {
            s.mem_remember(&p("me"), &Place::default(), Layer::Person, n, &opts())
                .unwrap()
                .id
        })
        .collect();
    (s, t, ids)
}

/// Who asked memory what: a turn's recall and a Pilot's memory search each leave one row with the asker, their words,
/// how many notes their words found and what found them (the Memory page's Requests).
#[test]
fn a_turns_recall_and_a_pilots_search_are_logged_with_who_and_what_found_them() {
    let (s, t, _) = turn_setup(&["Deploys go through Vercel", "Lunch is at noon"]);
    s.mem_recall_turn("how do vercel deploys work", 24_000, t, None)
        .unwrap();
    let asker = Asker {
        kind: "pilot".into(),
        id: "scout".into(),
    };
    let found = s
        .mem_search_as(
            &asker,
            None,
            &p("me"),
            &Place::default(),
            "lunch",
            |_| true,
            10,
        )
        .unwrap();
    assert_eq!(found.len(), 1);
    let rows = s.mem_requests(10).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let (search, turn) = (&rows[0], &rows[1]);
    assert_eq!(
        (
            turn.via.as_str(),
            turn.asker.kind.as_str(),
            turn.asker.id.as_str()
        ),
        ("turn", "person", "me")
    );
    assert_eq!(
        (turn.query.as_str(), turn.hits, turn.kind),
        ("how do vercel deploys work", 1, MatchKind::Keyword)
    );
    assert_eq!(
        (
            search.via.as_str(),
            search.asker.id.as_str(),
            search.query.as_str()
        ),
        ("search", "scout", "lunch")
    );
    assert_eq!((search.hits, search.kind), (1, MatchKind::Keyword));
    s.mem_search_as(
        &asker,
        None,
        &p("me"),
        &Place::default(),
        "zebra",
        |_| true,
        10,
    )
    .unwrap();
    assert_eq!(
        (
            s.mem_requests(1).unwrap()[0].hits,
            s.mem_requests(1).unwrap()[0].kind
        ),
        (0, MatchKind::None),
        "a miss is a request too"
    );
}

/// With an embedder a paraphrase that shares no word is found by meaning, and the log says so.
#[test]
fn a_search_found_by_meaning_is_logged_as_vector() {
    let (s, w) = emb_setup();
    s.mem_remember(
        &p("ann"),
        &Place::workspace(&w),
        Layer::Workspace,
        "Production deploys go through Vercel",
        &opts(),
    )
    .unwrap();
    let asker = Asker {
        kind: "pilot".into(),
        id: "scout".into(),
    };
    let found = s
        .mem_search_as(
            &asker,
            None,
            &p("ann"),
            &Place::workspace(&w),
            "how does the website ship",
            |_| true,
            10,
        )
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(s.mem_requests(1).unwrap()[0].kind, MatchKind::Vector);
}

/// The log is bounded: rows past REQUESTS_DAYS go and at most REQUESTS_MAX stay; the words are redacted and cut.
#[test]
fn the_request_log_is_pruned_by_age_and_count_and_redacts_its_words() {
    let s = Store::memory_db().unwrap();
    let a = Asker {
        kind: "person".into(),
        id: "me".into(),
    };
    s.mem_log_request(&a, None, "old words", &[], 0, MatchKind::None, "turn")
        .unwrap();
    s.conn
        .execute(
            "UPDATE mem_requests SET at = at - ?1",
            [(REQUESTS_DAYS + 1) * 86_400_000],
        )
        .unwrap();
    for i in 0..REQUESTS_MAX + 5 {
        s.mem_log_request(&a, None, &format!("q{i}"), &[], 0, MatchKind::None, "turn")
            .unwrap();
    }
    let all = s.mem_requests(usize::MAX).unwrap();
    assert_eq!(all.len() as i64, REQUESTS_MAX);
    assert!(
        !all.iter().any(|r| r.query == "old words"),
        "a month-old row is gone"
    );
    assert_eq!(
        all[0].query,
        format!("q{}", REQUESTS_MAX + 4),
        "newest first"
    );
    let key = format!("sk-ant-api03-{}", "x".repeat(40));
    s.mem_log_request(
        &a,
        None,
        &format!("use {key} please {}", "y".repeat(400)),
        &[],
        0,
        MatchKind::None,
        "turn",
    )
    .unwrap();
    let q = &s.mem_requests(1).unwrap()[0].query;
    assert!(!q.contains(&key), "the key is redacted: {q}");
    assert!(q.chars().count() <= REQUEST_WORDS_MAX);
}

/// A note given to a turn counts as used, and so does one the person opens: the count the page's graph sizes by.
#[test]
fn a_note_recalled_into_a_turn_or_opened_counts_as_used() {
    let (s, t, ids) = turn_setup(&["Deploys go through Vercel"]);
    let uses = |s: &Store| s.mem_entry(ids[0]).unwrap().unwrap().uses;
    assert_eq!(uses(&s), 0);
    let r = s
        .mem_recall_turn("vercel deploys", 24_000, t, None)
        .unwrap();
    s.record_mem_recall(t, &r.rows()).unwrap();
    assert_eq!(uses(&s), 1, "recalled into a turn");
    s.mem_note_opened(ids[0]).unwrap();
    assert_eq!(uses(&s), 2, "opened");
}

/// The Memory page's search box ranks exactly as a turn's recall does: words and meaning fused, the same floors, the
/// same order; each hit says what found it.
#[test]
fn the_page_search_ranks_as_a_turns_recall() {
    let (s, w) = emb_setup();
    let at = Place::workspace(&w);
    for n in [
        "Production deploys go through Vercel from the main branch",
        "The website ships every Friday",
        "Clippy style refuses warnings",
        "Deploys need a green gate first",
        "Lunch is at noon",
    ] {
        s.mem_remember(&p("ann"), &at, Layer::Workspace, n, &opts())
            .unwrap();
    }
    let q = "when do deploys go live";
    let page = s
        .mem_notes(
            "ann",
            &NoteFilter {
                query: Some(q.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let (turn, _) = s.mem_turn_candidates(&p("ann"), &at, q).unwrap();
    let turn_order: Vec<i64> = turn
        .iter()
        .filter(|(_, why, _)| *why == "match")
        .map(|(e, _, _)| e.id)
        .collect();
    let page_order: Vec<i64> = page.iter().map(|n| n.entry.id).collect();
    assert!(page_order.len() >= 2, "{page_order:?}");
    assert_eq!(page_order, turn_order);
    assert!(
        page.iter().all(|n| n.found.is_some()),
        "each hit says what found it"
    );
    assert!(
        page.iter()
            .any(|n| n.found == Some(MatchKind::Vector) || n.found == Some(MatchKind::Both)),
        "meaning found one"
    );
    assert!(
        page.iter().all(|n| !n.entry.text.starts_with("Lunch")),
        "the floors hold"
    );
    let none = s.mem_notes("ann", &NoteFilter::default()).unwrap();
    assert!(
        none.iter().all(|n| n.found.is_none()),
        "no query: no match kind"
    );
}

/// A connected plugin's notes join a turn's block after the local ones, marked with their source and within the
/// budget, and the turn's request row counts them.
#[test]
fn remote_notes_join_a_turns_block_marked_with_their_source() {
    let (s, t, _) = turn_setup(&["Deploys go through Vercel"]);
    let hit = crate::recall::RemoteHit {
        id: "sm-1".into(),
        text: "The <b>launch</b> is on May 4".into(),
        source: "Supermemory".into(),
        at: 0,
    };
    let r = s
        .mem_recall_turn_with(
            "vercel launch",
            24_000,
            t,
            None,
            None,
            std::slice::from_ref(&hit),
        )
        .unwrap();
    let (block, _) = r.block(None);
    assert!(
        block.contains("- supermemory: The &lt;b>launch&lt;/b> is on May 4"),
        "{block}"
    );
    assert!(block.contains("Deploys go through Vercel"));
    assert_eq!(s.mem_requests(1).unwrap()[0].remote, 1);
    let tight = s
        .mem_recall_turn_with("vercel launch", 60, t, None, None, &[hit])
        .unwrap();
    assert!(
        !tight.block(None).0.contains("supermemory"),
        "over budget: left out"
    );
}

/// Reciprocal rank fusion with a memory source: a tie between the best local match and the best hit goes to the local
/// note, so when only one fits, the local note is the one given.
#[test]
fn a_tie_between_a_local_match_and_a_source_hit_goes_to_the_local_note() {
    let (s, t, _) = turn_setup(&["Deploys go through Vercel on Fridays"]);
    let hit = crate::recall::RemoteHit {
        id: "h".into(),
        text: "Deploys happen via the Vercel dashboard".into(),
        source: "Supermemory".into(),
        at: 0,
    };
    let full = s
        .mem_recall_turn_with(
            "vercel deploys",
            24_000,
            t,
            None,
            None,
            std::slice::from_ref(&hit),
        )
        .unwrap()
        .block(None)
        .0;
    let one = full
        .lines()
        .find(|l| l.contains("Vercel on Fridays"))
        .unwrap()
        .len()
        + 1;
    let frame = full.len()
        - full
            .lines()
            .filter(|l| l.starts_with("- "))
            .map(|l| l.len() + 1)
            .sum::<usize>();
    // Room for the frame and the local line, not the hit as well: the budget a 4x token count gives.
    let budget = (frame + one + 10) * 2;
    let r = s
        .mem_recall_turn_with("vercel deploys", budget, t, None, None, &[hit])
        .unwrap();
    let (block, _) = r.block(None);
    assert!(block.contains("Vercel on Fridays"), "{block}");
    assert!(!block.contains("supermemory"), "{block}");
    assert_eq!(r.remote, 0);
}

/// "deploys staging" listed "From # billing: decision 1 ..." as a Keyword hit, though neither
/// word is in it: the words were in its topic (Deploys), which the row does not show. A page hit says where its words
/// were (its text, its topic or its aliases), so the page can show the topic or call an alias hit what it is; the
/// billing service note, which holds neither word anywhere, never comes back.
#[test]
fn a_page_hit_says_whether_its_words_were_in_its_text_its_topic_or_its_aliases() {
    let s = Store::memory_db().unwrap();
    let at = Place::default();
    let add = |text: &str, topic: &str, aliases: &str| {
        let o = MemOpts {
            topic: topic.into(),
            aliases: aliases.into(),
            ..opts()
        };
        s.mem_remember(&p("me"), &at, Layer::Person, text, &o)
            .unwrap()
            .id
    };
    let deploy = add(
        "When a deploy fails on staging, check the migration log first, then the feature flags.",
        "",
        "",
    );
    let billing = add(
        "The billing service owns invoices; the web app only reads them.",
        "",
        "",
    );
    let tagged = add(
        "From # billing: decision 1 the team made there, kept so a Pilot does not ask again.",
        "Deploys",
        "",
    );
    let aliased = add("Release notes go out with the tag.", "", "staging rollout");
    let page = s
        .mem_notes(
            "me",
            &NoteFilter {
                query: Some("deploys staging".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let got = |id: i64| {
        page.iter()
            .find(|n| n.entry.id == id)
            .map(|n| (n.found, n.found_in))
    };
    assert_eq!(
        got(billing),
        None,
        "neither word is anywhere in it: {page:?}"
    );
    assert_eq!(
        got(deploy),
        Some((Some(MatchKind::Keyword), Some(WordsIn::Text)))
    );
    assert_eq!(
        got(tagged),
        Some((Some(MatchKind::Keyword), Some(WordsIn::Topic))),
        "found by its topic, and it says so"
    );
    assert_eq!(
        got(aliased),
        Some((Some(MatchKind::Keyword), Some(WordsIn::Aliases))),
        "found by an alias, and it says so"
    );
    let none = s.mem_notes("me", &NoteFilter::default()).unwrap();
    assert!(
        none.iter().all(|n| n.found_in.is_none()),
        "no query: nowhere"
    );
}

/// The request log shows what agents ask memory and what they add to it: a Pilot's write is in the request log beside its reads: who wrote, what, and the note it added, kept or
/// changed (its uid, so the page links to it).
#[test]
fn a_pilots_memory_write_is_logged_with_the_note_it_added_or_changed() {
    let (s, t, _) = turn_setup(&[]);
    s.set_kv(&crate::teammates::dm_thread_key(t), "scout")
        .unwrap();
    let e = s
        .mem_remember_scoped(
            t,
            "personal",
            "deploy window",
            "Deploys only on Tuesdays",
            None,
            "run-1",
        )
        .unwrap();
    let rows = s.mem_requests(10).unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let w = &rows[0];
    assert_eq!(
        (w.via.as_str(), w.asker.kind.as_str(), w.asker.id.as_str()),
        ("write", "pilot", "scout")
    );
    assert_eq!(w.note.as_deref(), Some(e.uid.as_str()));
    assert_eq!(w.query, "deploy window: Deploys only on Tuesdays");
    let same = s
        .mem_remember_scoped(
            t,
            "personal",
            "deploy window",
            "Deploys only on Tuesdays",
            None,
            "run-2",
        )
        .unwrap();
    assert_eq!(same.id, e.id);
    assert_eq!(
        s.mem_requests(1).unwrap()[0].via,
        "keep",
        "the same words: kept again"
    );
    let changed = s
        .mem_remember_scoped(
            t,
            "personal",
            "deploy window",
            "Deploys on Tuesdays and Thursdays",
            None,
            "run-3",
        )
        .unwrap();
    let last = &s.mem_requests(1).unwrap()[0];
    assert_eq!(
        (last.via.as_str(), last.note.as_deref()),
        ("update", Some(changed.uid.as_str()))
    );
    // A read carries no note.
    s.mem_recall_turn("deploys", 24_000, t, None).unwrap();
    assert_eq!(s.mem_requests(1).unwrap()[0].note, None);
}

/// A store from before the write log gains the request log's `note` column on open, keeping its rows.
#[test]
fn an_old_request_log_gains_its_note_column() {
    let s = Store::memory_db().unwrap();
    let a = Asker {
        kind: "pilot".into(),
        id: "scout".into(),
    };
    s.conn
        .execute_batch("ALTER TABLE mem_requests DROP COLUMN note")
        .unwrap();
    super::requests_upgrade(&s.conn).unwrap();
    super::requests_upgrade(&s.conn).unwrap();
    s.mem_log_request(&a, None, "after", &[], 0, MatchKind::None, "turn")
        .unwrap();
    assert_eq!(s.mem_requests(5).unwrap().len(), 1);
}

/// The request log is an audit trail: each row says which chat the action came from (its thread and the chat's name)
/// and which notes a read gave, by uid.
#[test]
fn a_request_says_which_chat_it_came_from_and_which_notes_it_read() {
    let (s, t, ids) = turn_setup(&["Deploys go through Vercel", "Lunch is at noon"]);
    let uid = |id: i64| s.mem_entry(id).unwrap().unwrap().uid;
    s.mem_recall_turn("how do vercel deploys work", 24_000, t, None)
        .unwrap();
    let turn = &s.mem_requests(1).unwrap()[0];
    assert_eq!(
        (turn.thread, turn.place.as_deref()),
        (Some(t), Some("Chat")),
        "{turn:?}"
    );
    assert_eq!(turn.notes, vec![uid(ids[0])], "the note its words found");
    let found = s
        .mem_search_in(t, &p("me"), &Place::default(), "lunch")
        .unwrap();
    assert_eq!(found.len(), 1);
    let search = &s.mem_requests(1).unwrap()[0];
    assert_eq!(
        (search.via.as_str(), search.thread, search.notes.clone()),
        ("search", Some(t), vec![uid(ids[1])])
    );
    let e = s
        .mem_remember_scoped(t, "personal", "standup", "Standup is at ten", None, "run-1")
        .unwrap();
    let write = &s.mem_requests(1).unwrap()[0];
    assert_eq!(
        (write.via.as_str(), write.thread, write.note.as_deref()),
        ("write", Some(t), Some(e.uid.as_str()))
    );
    // A search with no chat behind it (the page's own) names none; a chat since deleted keeps its id, not its name.
    let asker = Asker {
        kind: "person".into(),
        id: "me".into(),
    };
    s.mem_search_as(
        &asker,
        None,
        &p("me"),
        &Place::default(),
        "lunch",
        |_| true,
        10,
    )
    .unwrap();
    let plain = &s.mem_requests(1).unwrap()[0];
    assert_eq!((plain.thread, plain.place.as_deref()), (None, None));
    // A channel reads as its name, a Pilot's direct messages as that.
    let channel = s
        .create_thread_as("site-launch", "claude", None, "project", None)
        .unwrap();
    s.mem_search_in(channel, &p("me"), &Place::default(), "lunch")
        .unwrap();
    assert_eq!(
        s.mem_requests(1).unwrap()[0].place.as_deref(),
        Some("#site-launch")
    );
    let dm = s
        .create_thread_as("Scout", "claude", None, "chat", None)
        .unwrap();
    s.set_kv(&crate::teammates::dm_thread_key(dm), "scout")
        .unwrap();
    s.mem_search_in(dm, &p("me"), &Place::default(), "lunch")
        .unwrap();
    let from_dm = &s.mem_requests(1).unwrap()[0];
    assert_eq!(
        (from_dm.asker.id.as_str(), from_dm.place.as_deref()),
        ("scout", Some(DM_PLACE))
    );
    s.conn
        .execute("DELETE FROM threads WHERE id=?1", [t])
        .unwrap();
    let gone = &s.mem_requests(4).unwrap()[3];
    assert_eq!((gone.thread, gone.place.as_deref()), (Some(t), None));
}

/// A read that gave many notes keeps the first [`REQUEST_NOTES_MAX`] uids; its count stays whole.
#[test]
fn a_request_keeps_a_bounded_list_of_the_notes_it_read() {
    let texts: Vec<String> = (0..REQUEST_NOTES_MAX + 3)
        .map(|i| format!("Deploy rule number {i}"))
        .collect();
    let (s, t, _) = turn_setup(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    s.mem_search_in(t, &p("me"), &Place::default(), "deploy rule")
        .unwrap();
    let r = &s.mem_requests(1).unwrap()[0];
    assert_eq!(r.hits as usize, REQUEST_NOTES_MAX + 3);
    assert_eq!(r.notes.len(), REQUEST_NOTES_MAX);
}

/// A row's details: the notes it read or wrote as they stand now (a note since forgotten says so), and for a change
/// the words it replaced.
#[test]
fn a_requests_details_are_its_notes_and_a_changes_before_and_after() {
    let (s, t, ids) = turn_setup(&["Lunch is at noon"]);
    s.mem_search_in(t, &p("me"), &Place::default(), "lunch")
        .unwrap();
    let read = s.mem_requests(1).unwrap()[0].id;
    let notes = s.mem_request_notes("me", read).unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(
        (
            notes[0].text.as_str(),
            notes[0].gone,
            notes[0].before.clone()
        ),
        ("Lunch is at noon", false, None)
    );
    s.mem_forget(&p("me"), &Place::default(), ids[0]).unwrap();
    assert!(
        s.mem_request_notes("me", read).unwrap()[0].gone,
        "forgotten since"
    );
    s.mem_remember_scoped(
        t,
        "personal",
        "deploy window",
        "Deploys only on Tuesdays",
        None,
        "run-1",
    )
    .unwrap();
    let added = s.mem_requests(1).unwrap()[0].id;
    let changed = s
        .mem_remember_scoped(
            t,
            "personal",
            "deploy window",
            "Deploys on Tuesdays and Thursdays",
            None,
            "run-2",
        )
        .unwrap();
    let update = s.mem_requests(1).unwrap()[0].id;
    let d = s.mem_request_notes("me", update).unwrap();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(
        (d[0].uid.as_str(), d[0].topic.as_str(), d[0].text.as_str()),
        (
            changed.uid.as_str(),
            "deploy window",
            "Deploys on Tuesdays and Thursdays"
        )
    );
    assert_eq!(d[0].before.as_deref(), Some("Deploys only on Tuesdays"));
    let first = s.mem_request_notes("me", added).unwrap();
    assert_eq!(
        (
            first[0].text.as_str(),
            first[0].gone,
            first[0].before.clone()
        ),
        ("Deploys only on Tuesdays", true, None),
        "the note the first write added was replaced since"
    );
    assert!(
        s.mem_request_notes("me", -1).unwrap().is_empty(),
        "no such row"
    );
}

/// A store from before the audit columns gains the request log's `thread` and `notes` columns on open, keeping its
/// rows.
#[test]
fn an_old_request_log_gains_its_thread_and_notes_columns() {
    let s = Store::memory_db().unwrap();
    let a = Asker {
        kind: "pilot".into(),
        id: "scout".into(),
    };
    s.mem_log_request(&a, None, "before", &[], 0, MatchKind::None, "turn")
        .unwrap();
    s.conn
        .execute_batch(
            "ALTER TABLE mem_requests DROP COLUMN thread; ALTER TABLE mem_requests DROP COLUMN notes",
        )
        .unwrap();
    super::requests_upgrade(&s.conn).unwrap();
    super::requests_upgrade(&s.conn).unwrap();
    s.mem_log_request(
        &a,
        Some(7),
        "after",
        &["u1".to_string()],
        0,
        MatchKind::None,
        "turn",
    )
    .unwrap();
    let rows = s.mem_requests(5).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].thread, rows[0].notes.clone()),
        (Some(7), vec!["u1".to_string()])
    );
    assert_eq!((rows[1].thread, rows[1].notes.is_empty()), (None, true));
}

/// A write whose note a run made and no person has accepted says so on its row, until the note is accepted.
#[test]
fn a_request_says_when_its_note_still_waits_for_the_person() {
    let (s, t, _) = turn_setup(&[]);
    let before = s.mem_last_id();
    let run = MemOpts {
        kind: "note".into(),
        source: "run:r1".into(),
        ..Default::default()
    };
    let bot = Who::Bot("helper".into());
    s.mem_set_home(&bot, None).unwrap();
    let e = s
        .mem_remember(&bot, &Place::default(), Layer::Bot, "Ship on Fridays", &run)
        .unwrap();
    s.mem_log_write(t, &e, before);
    s.mem_remember_scoped(t, "personal", "standup", "Standup is at ten", None, "run-2")
        .unwrap();
    s.mem_recall_turn("standup", 24_000, t, None).unwrap();
    let rows = s.mem_requests(3).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.unverified).collect::<Vec<_>>(),
        [false, false, true],
        "only the run's unaccepted note waits: {rows:?}"
    );
    s.mem_review(&p("me"), &Place::default(), e.id, true)
        .unwrap();
    assert!(!s.mem_requests(3).unwrap()[2].unverified, "accepted");
}

/// An import is one row in the log: the person ran it (`via: "import"`), by the words they picked the mail with, with
/// how many notes it wrote and the first of them, and its source where a chat's name stands (no chat ran it). The
/// notes open from the row.
#[test]
fn an_import_is_one_row_with_its_source_and_its_notes() {
    let s = Store::memory_db().unwrap();
    let me = p("me");
    let uids: Vec<String> = (0..25)
        .map(|i| {
            s.mem_remember(
                &me,
                &Place::default(),
                Layer::Person,
                &format!("Imported mail {i}"),
                &opts(),
            )
            .unwrap()
            .uid
        })
        .collect();
    s.mem_log_import("Gmail", "label:Clients", &uids).unwrap();
    let rows = s.mem_requests(10).unwrap();
    let r = &rows[0];
    assert_eq!(
        (
            r.via.as_str(),
            r.asker.kind.as_str(),
            r.asker.id.as_str(),
            r.query.as_str()
        ),
        ("import", "person", "me", "label:Clients")
    );
    assert_eq!(
        (r.hits, r.notes.len(), r.place.as_deref(), r.thread),
        (25, REQUEST_NOTES_MAX, Some("Gmail"), None)
    );
    let notes = s.mem_request_notes("me", r.id).unwrap();
    assert_eq!(notes.len(), REQUEST_NOTES_MAX);
    assert_eq!(notes[0].text, "Imported mail 0");
}

#[test]
fn unsafe_desktop_profile_ops_neither_land_nor_travel_onward() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let device = a.mem_device().unwrap();
    a.save_desktop_preferences(&json!({"profile":{"name":"River"}}))
        .unwrap();
    let mut op = a.mem_ops_since(&device, 0).unwrap().remove(0);
    let local = json!({"profile":{"name":"Ada","photo":"local"},"added":["mine"]});
    b.set_kv("desktop.preferences", &local.to_string()).unwrap();
    for patch in [
        json!({"name":"Other","photo":"data:image/png;base64,AAAA"}),
        json!({"portrait":"black","hidden":[],"added":[],"modes":{},"account":true,"devices_enabled":true}),
        json!({"name":{"photo":"nested"}}),
        json!({"name":"River","private":true,"credentials":true,"path":"/local"}),
        json!({"portrait":"red"}),
        json!({"art":"unknown"}),
        json!({"name":" Ada"}),
        json!({"name":"A\u{202e}B"}),
        json!({"name":"A\nB"}),
        json!({"name":"a".repeat(65)}),
        json!({"name":"/local/path"}),
        json!({"name":"data:image/png;base64,AAAA"}),
        json!(null),
    ] {
        for key in ["desktop.profile", "desktop.preferences"] {
            op.body = json!({"key":key,"patch":patch}).to_string();
            op.body_hash = crate::proof::sha256_hex(op.body.as_bytes());
            op.hash = super::oplog::op_hash(&op);
            assert!(
                b.mem_apply(std::slice::from_ref(&op)).is_err(),
                "{key} {patch}"
            );
            assert_eq!(kv_doc(&b, "desktop.preferences"), local);
            assert!(b.mem_ops_since(&device, 0).unwrap().is_empty());
        }
    }
}

#[test]
fn first_desktop_profile_edit_never_offers_the_superseded_name() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    a.set_kv(
        "desktop.preferences",
        r#"{"profile":{"name":"Old","portrait":"purple"}}"#,
    )
    .unwrap();
    a.save_desktop_preferences(&json!({"profile":{"portrait":"purple"}}))
        .unwrap();
    let ops = a.mem_ops_since(&a.mem_device().unwrap(), 0).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(
        crate::json_from_str::<serde_json::Value>(&ops[0].body).unwrap(),
        json!({"key":"desktop.profile","patch":{"name":null,"portrait":"purple"}})
    );
    b.set_kv("desktop.preferences", "{").unwrap();
    assert!(b.mem_apply(&ops).is_err());
    assert_eq!(b.kv("desktop.preferences").unwrap().as_deref(), Some("{"));
}

#[test]
fn duplicate_desktop_profile_members_cannot_hide_data_in_the_relay() {
    let a = Store::memory_db().unwrap();
    a.save_desktop_preferences(&json!({"profile":{"name":"River"}}))
        .unwrap();
    let device = a.mem_device().unwrap();
    let mut op = a.mem_ops_since(&device, 0).unwrap().remove(0);
    for body in [
        r#"{"key":"desktop.profile","patch":{"art":"local","art":"planet"}}"#,
        r#"{"key":"desktop.profile","patch":{"photo":"local"},"patch":{"name":"River"}}"#,
        r#"{"key":"desktop.profile","patch":{"name":{"photo":"local"},"name":"River"}}"#,
        r#"{"key":"desktop.profile","patch":{"portrait":"data:image/png;base64,AAAA","portr\u0061it":"black"}}"#,
        r#"{"key":"desktop.preferences","key":"desktop.profile","patch":{"name":"River"}}"#,
        r#"{"key":"desktop.profile","key":"settings.main","patch":{"photo":"local"}}"#,
    ] {
        let b = Store::memory_db().unwrap();
        op.body = body.into();
        op.body_hash = crate::proof::sha256_hex(op.body.as_bytes());
        op.hash = super::oplog::op_hash(&op);
        assert!(b.mem_apply(std::slice::from_ref(&op)).is_err(), "{body}");
        assert_eq!(b.kv("desktop.preferences").unwrap(), None);
        assert!(!b.mem_vector().unwrap().contains_key(&device));
        assert!(b.mem_ops_since(&device, 0).unwrap().is_empty());
    }
}

#[test]
fn desktop_profile_clear_after_a_local_name_survives_replay() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let device = a.mem_device().unwrap();
    let ops = || a.mem_ops_since(&device, 0).unwrap();
    a.save_desktop_preferences(&json!({"profile":{"name":"River"}}))
        .unwrap();
    b.mem_apply(&ops()).unwrap();
    a.save_desktop_preferences(&json!({"profile":{"name":"A/B"}}))
        .unwrap();
    assert_eq!(ops().len(), 1);
    assert_eq!(
        kv_doc(&b, "desktop.preferences")["profile"]["name"],
        "River"
    );
    a.save_desktop_preferences(&json!({"profile":{}})).unwrap();
    let chain = ops();
    assert!(chain.iter().all(|op| !op.body.contains("A/B")));
    b.mem_apply(&chain).unwrap();
    for s in [&a, &b] {
        assert_eq!(kv_doc(s, "desktop.preferences")["profile"], json!({}));
        s.mem_rebuild().unwrap();
        assert_eq!(kv_doc(s, "desktop.preferences")["profile"], json!({}));
    }
    assert_eq!(chain.len(), 2);
    assert_eq!(
        crate::json_from_str::<serde_json::Value>(&chain[1].body).unwrap(),
        json!({"key":"desktop.profile","patch":{"name":null}})
    );
}

#[test]
fn desktop_profile_already_held_by_an_older_build_is_checked_before_relay() {
    let s = Store::memory_db().unwrap();
    s.save_desktop_preferences(&json!({"profile":{"name":"River"}}))
        .unwrap();
    let device = s.mem_device().unwrap();
    let mut op = s.mem_ops_since(&device, 0).unwrap().remove(0);
    op.body = r#"{"key":"desktop.profile","patch":{"name":"A/B","name":"River"}}"#.into();
    op.body_hash = crate::proof::sha256_hex(op.body.as_bytes());
    op.hash = super::oplog::op_hash(&op);
    s.conn
        .execute(
            "UPDATE mem_ops SET body=?1,body_hash=?2,hash=?3 WHERE device=?4 AND seq=1",
            (&op.body, &op.body_hash, &op.hash, &device),
        )
        .unwrap();
    assert!(s.mem_ops_since(&device, 0).is_err());
}

#[test]
fn desktop_profile_local_override_survives_rebuild_and_remote_names() {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    let send = |from: &Store, to: &Store| {
        let ops = from.mem_ops_since(&from.mem_device().unwrap(), 0).unwrap();
        assert!(ops.iter().all(|op| !op.body.contains("A/B")));
        to.mem_apply(&ops).unwrap();
    };
    let profile = |s: &Store| kv_doc(s, "desktop.preferences")["profile"].clone();
    a.save_desktop_preferences(&json!({"profile":{"name":"River"}}))
        .unwrap();
    a.save_desktop_preferences(&json!({"profile":{"name":"A/B"}}))
        .unwrap();
    a.mem_rebuild().unwrap();
    assert_eq!(profile(&a)["name"], "A/B");
    send(&a, &b);
    assert_eq!(profile(&b)["name"], "River");
    for p in [
        json!({"name":"Lake","portrait":"black"}),
        json!({"portrait":"purple"}),
    ] {
        b.save_desktop_preferences(&json!({"profile":p})).unwrap();
        send(&b, &a);
        let expected = json!({"name":"A/B","portrait":p["portrait"]});
        assert_eq!(profile(&a), expected);
        a.mem_rebuild().unwrap();
        assert_eq!(profile(&a), expected);
    }
    for p in [json!({}), json!({"name":"Brook"})] {
        a.save_desktop_preferences(&json!({"profile":p})).unwrap();
        send(&a, &b);
        for s in [&a, &b] {
            s.mem_rebuild().unwrap();
            assert_eq!(profile(s), p);
        }
    }
}

#[test]
fn desktop_profile_space_choices_are_field_specific() {
    for art in ["ringed", "crescent", "comet", "eclipse", "nebula"] {
        assert!(Store::valid_desktop_portrait("art", art));
        assert!(!Store::valid_desktop_portrait("portrait", art));
    }
    for color in ["amber", "coral", "rose", "silver"] {
        assert!(Store::valid_desktop_portrait("portrait", color));
        assert!(!Store::valid_desktop_portrait("art", color));
    }
}
